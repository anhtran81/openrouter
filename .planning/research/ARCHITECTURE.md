# Architecture Research

**Domain:** BGP Security & Path Diversity integration for existing Rust BGP router (v2.3)
**Researched:** 2026-03-23
**Confidence:** HIGH — based on direct source code analysis of the existing codebase (21,200 LOC, 561 tests) plus RFC analysis for RPKI/RTR (RFC 8210/6811), Add-Path (RFC 7911), BGP Roles/OTC (RFC 9234), GTSM (RFC 5082), and Shutdown Communication (RFC 8203)

---

## Existing System Overview (v2.2 Baseline)

```
┌─────────────────────────────────────────────────────────────────────────┐
│                          Management Layer                                │
│  ┌────────────────────┐   ┌──────────────────────────────────────────┐  │
│  │  gRPC Server       │   │  CLI (reedline REPL)                     │  │
│  │  (tonic, [::]:50051│──►│  Tab completion, show cmds, config mode  │  │
│  └────────────────────┘   └──────────────────────────────────────────┘  │
│     ManagementCommand channel → Router event loop                        │
├─────────────────────────────────────────────────────────────────────────┤
│                        Router Event Loop (router.rs)                     │
│  Router::run() — tokio::select! across peer events, BFD events,         │
│  management commands. Owns RouterConfig, relays to RibManager/PeerMgr.  │
├────────────────────────────────────┬────────────────────────────────────┤
│           Actor Layer              │                                     │
│  ┌─────────────────────────────┐   │  ┌─────────────────────────────┐   │
│  │  PeerManager (peer_manager) │   │  │  RibManager (rib/manager)   │   │
│  │  - TCP listeners (v4+v6)    │   │  │  - AdjRibIn/LocRib/AdjRibOut│   │
│  │  - Spawns per-peer Session  │   │  │  - AdjRibIn/LocRib/AdjRibOut│   │
│  │    actors (session.rs)      │──►│  │    V6 parallel structs      │   │
│  │  - Collision resolution     │   │  │  - Decision process         │   │
│  │  - TCP-MD5 socket setup     │   │  │  - Policy engine            │   │
│  └─────────────────────────────┘   │  │  - MRAI timer enforcement   │   │
│  ┌─────────────────────────────┐   │  │  - GR state machine         │   │
│  │  BfdManager (bfd/manager)   │   │  └─────────────────────────────┘   │
│  │  - Single UDP socket :3784  │   │  ┌─────────────────────────────┐   │
│  │  - Per-peer BfdSession      │   │  │  FIB actors (fib/)          │   │
│  │  - BfdEvent → Router        │   │  │  - FibSyncTask (IPv4)       │   │
│  └─────────────────────────────┘   │  │  - FibSyncTaskV6 (IPv6)     │   │
│                                    │  │  - Netlink sync             │   │
│                                    │  └─────────────────────────────┘   │
├────────────────────────────────────┴────────────────────────────────────┤
│                       BGP Wire Layer (bgp/)                              │
│  codec.rs (framing) │ messages.rs (OPEN/UPDATE/NOTIFICATION) │           │
│  capabilities.rs (OPEN negotiation) │ update.rs (NLRI parsing) │         │
│  attributes.rs (PathAttribute enum) │ fsm.rs (pure state machine)       │
├─────────────────────────────────────────────────────────────────────────┤
│                       Config Layer (config/)                             │
│  RouterConfig / PeerConfig (serde TOML) │ persistence.rs (atomic writes)│
└─────────────────────────────────────────────────────────────────────────┘
```

### Existing Component Responsibilities

| Component | File | Responsibility |
|-----------|------|----------------|
| Router | router.rs | Top-level coordinator: spawns all actors, owns RouterConfig, routes events |
| PeerManager | peer_manager.rs | TCP listener/connector, spawns session tasks, collision resolution |
| Session task | session.rs | Per-peer async task: drives FSM, reads/writes TCP stream |
| Fsm | bgp/fsm.rs | Pure state machine: Event → Vec<Action>, no I/O |
| RibManager | rib/manager.rs | Owns all RIB tables, decision process, policy, FIB dispatch |
| BfdManager | bfd/manager.rs | Owns all BFD sessions over single UDP socket |
| FibSyncTask | fib/task.rs | Applies Loc-RIB snapshots to kernel via Netlink |
| PolicyDb | policy/ | Prefix list and route map evaluation |
| Config | config/ | RouterConfig/PeerConfig serde, persistence |

---

## v2.3 Feature Integration Analysis

### Feature 1: GTSM / TTL Security (RFC 5082)

**Scope:** Narrowest change in v2.3. Sets IP_TTL=255 on outgoing TCP connections and verifies TTL≥254 (single-hop) on incoming TCP segments via IP_MINTTL socket option.

**Integration point:** `src/tcp_md5.rs` and `peer_manager.rs`

The existing `connect_with_md5()` and `build_listener_with_md5()` in `tcp_md5.rs` already use raw `socket2::Socket` for TCP setup. GTSM requires two kernel socket options:
- `IP_TTL = 255` on the outgoing socket (before `connect()`)
- `IP_MINTTL = 254` on the accepted socket (forces kernel to drop packets with TTL < 254)

**New vs modified:**
- MODIFIED: `src/tcp_md5.rs` — add `set_gtsm()` helper function using `setsockopt(IP_TTL)` and `setsockopt(IP_MINTTL)`. The Linux kernel `IP_MINTTL` constant is 21 (from `linux/in.h`), not in the libc crate as of 2024 — needs manual constant definition.
- MODIFIED: `src/peer_manager.rs` — call `set_gtsm()` in outgoing connect path and on accepted sockets, gated on `PeerConfig::gtsm: bool`.
- MODIFIED: `src/config/types.rs` — add `gtsm: bool` field to `PeerConfig` (default false, serde default).

**Data flow:** No message-level changes. GTSM is purely at the TCP socket layer. The session task, FSM, and RibManager are completely unaffected.

**Config schema addition:**
```toml
[[peers]]
address = "10.0.0.2"
remote_as = 65001
gtsm = true
```

---

### Feature 2: Shutdown Communication (RFC 8203)

**Scope:** Adds an optional human-readable UTF-8 string to NOTIFICATION Cease messages. The string rides as data in the existing `NotificationMessage.data` field.

**Integration point:** `src/bgp/messages.rs` and `src/session.rs` and `PeerCommand` channel

Current `NotificationMessage` struct:
```rust
pub struct NotificationMessage {
    pub error_code: u8,
    pub error_subcode: u8,
    pub data: Vec<u8>,  // already exists
}
```

RFC 8203 §3: the shutdown reason is encoded as a 1-byte length followed by up to 128 bytes of UTF-8 in the `data` field of a Cease (code 6) NOTIFICATION.

**New vs modified:**
- MODIFIED: `src/bgp/messages.rs` — add `NotificationMessage::cease_with_reason(subcode: u8, reason: &str)` constructor that encodes the reason per RFC 8203 §3 (1-byte length + UTF-8, max 128 bytes, truncated silently).
- MODIFIED: `src/session.rs` — `PeerCommand::Shutdown` already exists. Add `PeerCommand::ShutdownWithReason { reason: String }` variant (or extend the existing Shutdown variant to carry `Option<String>`).
- MODIFIED: `src/config/types.rs` — add `shutdown_reason: Option<String>` to `PeerConfig`. When `admin_down = true` and this is set, the Cease carries the reason.
- MODIFIED: `src/bgp/fsm.rs` — no structural change needed; the NOTIFICATION is constructed in the session task's action executor before being sent.

**Inbound:** When receiving a NOTIFICATION, parse `data` for the shutdown reason and log it. This is purely observational — no routing behavior change.

**Data flow:**
```
PeerConfig::shutdown_reason
    → PeerCommand::ShutdownWithReason
    → session.rs execute_actions()
    → NotificationMessage::cease_with_reason()
    → TCP wire
```

---

### Feature 3: BGP Roles / OTC Attribute (RFC 9234)

**Scope:** Three interacting pieces — capability negotiation in OPEN, OTC path attribute in UPDATE, and validation logic in AdjRibIn.

**Integration points:** `bgp/capabilities.rs`, `bgp/attributes.rs`, `rib/manager.rs`, `config/types.rs`

**RFC 9234 summary:**
- Role Capability (code 9): advertised in OPEN, 1-byte value (Provider=0, RS=1, RS-Client=2, Customer=3, Lateral Peer=4)
- OTC Attribute (type 35, optional-transitive): set when a route crosses from a non-Customer to Customer session. Its presence prevents re-advertising toward non-Customers.
- A peer sending OTC on a Provider/RS path MUST send NOTIFICATION (code 2 = UPDATE error, subcode 11 = ROLE mismatch).

**New vs modified:**

- MODIFIED: `src/bgp/capabilities.rs` — add `Capability::BgpRole(u8)` variant (code 9). Parse and encode. One byte value.
- MODIFIED: `src/bgp/attributes.rs` — add `attr_type::OTC = 35` constant and `PathAttribute::Otc(u32)` variant (value is the AS number where the OTC was set). Parsing is straightforward: 4 bytes.
- MODIFIED: `src/config/types.rs` — add `role: Option<BgpRole>` to `PeerConfig` where `BgpRole` is a new enum `{ Provider, Rs, RsClient, Customer, LateralPeer }`. When set, the Role Capability is advertised in OPEN and OTC validation is active.
- MODIFIED: `src/rib/types.rs` — add `peer_role: Option<u8>` to `PeerInfo` (populated on PeerUp from the negotiated peer role).
- MODIFIED: `src/rib/manager.rs` — in the `UpdateReceived` handler, check OTC attribute:
  - If route received from Customer/RS-Client and OTC is present: REJECT (NOTIFICATION, but session already processed; treat-as-withdraw).
  - If route received from Provider/RS/Lateral and our role requires setting OTC: set `PathAttribute::Otc(local_as)` before storing in AdjRibIn.
  - On outbound (AdjRibOut building): strip OTC when sending to Customers; reject sending to non-Customers if OTC is present.

**Key decision:** OTC validation belongs in RibManager, not the session/FSM, because it requires knowledge of the local AS and the negotiated peer role — information only RibManager has in one place. The session task already discards the raw UPDATE bytes and passes `ParsedUpdate` to RibManager; OTC fits naturally in the `UpdateReceived` handler.

**Config schema addition:**
```toml
[[peers]]
address = "10.0.0.2"
remote_as = 65001
role = "customer"  # or "provider", "rs", "rs_client", "lateral_peer"
```

---

### Feature 4: BGP Add-Path (RFC 7911)

**Scope:** Largest structural change in v2.3. Requires changes to capability negotiation, NLRI encoding/decoding, and RIB storage (multiple paths per prefix).

**Integration points:** Almost all of: `bgp/capabilities.rs`, `bgp/update.rs`, `rib/types.rs`, `rib/adj_rib_in.rs`, `rib/adj_rib_out.rs`, `rib/loc_rib.rs`, `rib/manager.rs`, `decision/select.rs`

**RFC 7911 summary:**
- Add-Path Capability (code 69): 4-byte tuples of (AFI, SAFI, send/receive flags). Negotiated per AFI/SAFI.
- When negotiated for RECEIVE: NLRI in UPDATE messages carry a 4-byte Path ID prepended to each prefix.
- When negotiated for SEND: RibManager sends multiple paths per prefix, each with a locally-assigned Path ID.
- Path ID is local to the session pair — it's not globally meaningful.

**New vs modified:**

- MODIFIED: `src/bgp/capabilities.rs` — add `Capability::AddPath(Vec<AddPathTuple>)` variant where `AddPathTuple` contains `afi: u16, safi: u8, send_receive: u8` (1=receive, 2=send, 3=both). Code 69.
- MODIFIED: `src/rib/types.rs` — add `path_id: Option<u32>` field to both `Route` and `RouteV6`. `None` = standard single-path, `Some(id)` = Add-Path mode.
- MODIFIED: `src/bgp/update.rs` — add `parse_nlri_with_path_id()` that reads 4-byte path ID before each prefix. The `ParsedUpdate` struct gets an `add_path: bool` flag. The parser chooses the correct NLRI reader based on whether Add-Path was negotiated for that peer session.
- MODIFIED: `src/rib/adj_rib_in.rs` — change storage from `HashMap<Ipv4Network, Route>` to `HashMap<Ipv4Network, Vec<Route>>` (multiple paths per prefix, keyed by path_id). The existing `AdjRibIn::insert()` and `get()` APIs need updating.
- MODIFIED: `src/decision/select.rs` — `select_best()` already operates over `&[Route]`; no change needed for single-best selection. Add-Path "send multiple" is an AdjRibOut concern.
- MODIFIED: `src/rib/adj_rib_out.rs` — when Add-Path send is negotiated, build outbound UPDATE with multiple paths by iterating all paths for each prefix, assigning sequential Path IDs. When not negotiated, behavior is identical to today.
- MODIFIED: `src/rib/manager.rs` — populate `PeerInfo` with `peer_supports_add_path: bool` and `add_path_send: bool` flags. Route encoding path in RibManager must check this per-peer before calling encode.
- MODIFIED: `src/session.rs` / `peer_manager.rs` — the FSM `Fsm::new()` receives `advertise_add_path: bool` analogous to `advertise_ipv6`, to gate capability advertisement.

**Structural note:** The parallel-struct pattern (V4/V6 structs instead of generics) established in v2.1 should be continued: Add-Path changes AdjRibIn, AdjRibOut, and LocRib for both the V4 and V6 variants. Do not introduce generics — the existing `RouteV6` + `AdjRibInV6` pattern is the project convention.

**Config schema addition:**
```toml
[[peers]]
address = "10.0.0.2"
remote_as = 65001
add_path_receive = true   # negotiate Add-Path receive for IPv4 unicast
add_path_send = true      # negotiate Add-Path send for IPv4 unicast
```

---

### Feature 5: RPKI / ROV via RTR Client (RFC 8210 + RFC 6811)

**Scope:** Largest new subsystem. Requires a new async actor (RpkiManager) that maintains RTR client state, populates a VRP (Validated ROA Payload) cache, and exposes a validation function consumed by RibManager's decision process.

**RFC summary:**
- RTR (RFC 8210): TCP protocol for fetching VRPs from a RPKI validator (e.g., Routinator, OctoRPKI). Client connects, sends Serial/Reset queries, receives Route Origin Authorization records as (prefix, max-len, origin-AS) tuples. Session uses incremental updates via serial numbers.
- ROV (RFC 6811): Given a BGP route's (prefix, origin-AS), look it up in the VRP cache: Valid (matching ROA), Invalid (covered by ROA but wrong AS or too long), NotFound (no matching ROA).

**New component: `src/rpki/`**

```
src/rpki/
├── mod.rs          # pub re-exports
├── manager.rs      # RpkiManager actor: RTR client loop, VRP cache, validation fn
├── rtr.rs          # RTR wire protocol (PDU parse/encode per RFC 8210)
└── vrp_cache.rs    # VRP storage: HashMap<(Ipv4Network, u8, u32), ()> with prefix trie for lookup
```

**RpkiManager actor:**
- Owns a tokio TCP connection to the configured RTR server (host:port from config).
- Implements RTR session state machine: Serial Notify → Serial Query → Cache Response → End of Data.
- Maintains `vrp_cache: HashMap<Ipv4Network, Vec<VrpEntry>>` where `VrpEntry = { max_len: u8, origin_as: u32 }`.
- Exposes `fn validate(prefix: Ipv4Network, origin_as: u32) -> RouteValidity` (enum: Valid, Invalid, NotFound).
- On RTR session drop: retains last-known cache (RFC 8210 §7: do not flush on disconnect, continue using stale VRPs).
- Actor channel: `RpkiCommand { Validate { ... reply_tx }, GetStatus { reply_tx } }`.

**RibManager integration:**
- MODIFIED: `src/rib/manager.rs` — `RibManager` struct gets `rpki_tx: Option<mpsc::Sender<RpkiCommand>>`.
- MODIFIED: decision process — after `select_best()`, if `rpki_tx` is Some, send `Validate` command for the best route's (prefix, origin-AS). The result is stored in `Route::rpki_validity: RouteValidity` and used:
  - **Invalid routes**: drop from Loc-RIB (configurable: `rpki_invalid_action: Drop | Accept`).
  - **Valid routes**: prefer over NotFound in the decision process (add as tiebreaker step after BGP identifier).
- MODIFIED: `src/rib/types.rs` — add `rpki_validity: RouteValidity` field to `Route` and `RouteV6`. Default: `NotFound`.
- MODIFIED: `src/decision/select.rs` — add `step_rpki_validity()` as step 8.5 (between peer IP and end) if ROV is enabled.

**Router.rs integration:**
- MODIFIED: `src/router.rs` — spawn RpkiManager if `config.rpki` is Some, pass `rpki_tx` to RibManager via a new `with_rpki()` builder.

**Config schema addition:**
```toml
[rpki]
server = "127.0.0.1:8282"   # RTR server address (e.g., Routinator)
refresh_interval = 300       # seconds between Serial Queries
retry_interval = 600         # seconds before reconnect on failure
rpki_invalid_action = "drop" # or "accept" (default "drop")
```

**VRP cache lookup:** Use a prefix-based lookup. For a BGP route to prefix P with origin-AS O: iterate all VRPs where VRP.prefix contains P and P.len <= VRP.max_len. If any match O → Valid. If at least one matches prefix but none match O → Invalid. If no VRP covers P → NotFound. A simple `Vec<VrpEntry>` scan over ~500K ROAs would be ~10ms worst case — acceptable for background validation, not inline in the hot path.

**Async design:** Validation is asynchronous (channel query to RpkiManager). The RibManager sends a fire-and-forget `Validate` message and uses a cached `rpki_validity` on the Route. On VRP cache refresh, RibManager receives a `RpkiCacheUpdated` notification and re-runs selection on the full Adj-RIB-In. This avoids blocking the decision process on RTR latency.

---

## Complete v2.3 System Architecture

```
┌─────────────────────────────────────────────────────────────────────────┐
│                          Management Layer                                │
│  gRPC Server  │  CLI (reedline)  │  Config: RouterConfig + rpki field   │
├───────────────────────────────────┬─────────────────────────────────────┤
│           Router Event Loop       │                                     │
│  Spawns: FIB, RIB, Peer, BFD,    │                                     │
│          RPKI actors              │                                     │
├───────────────────────────────────┼──────────────────┬──────────────────┤
│  PeerManager                      │  RibManager       │  RpkiManager     │
│  - GTSM: setsockopt(IP_TTL=255,   │  - OTC validation │  (NEW)           │
│    IP_MINTTL=254) on TCP sockets  │  - ROV via RPKI   │  RTR client:     │
│  - Add-Path capability advertise  │    rpki_tx channel│  RFC 8210 PDUs   │
│  - Role capability advertise      │  - Add-Path aware │  VRP cache       │
│                                   │    AdjRibIn/Out   │  Validate fn     │
│  Per-peer Session task            │  - MRAI + GR      │                  │
│  - Shutdown reason in NOTIFICATION│    unchanged      │                  │
│    (RFC 8203 Cease data encoding) │                   │                  │
├───────────────────────────────────┴──────────────────┴──────────────────┤
│  BGP Wire Layer (bgp/)                                                   │
│  capabilities.rs: + AddPath(code 69) + BgpRole(code 9)                  │
│  attributes.rs:   + PathAttribute::Otc(u32) (type 35)                   │
│  messages.rs:     + NotificationMessage::cease_with_reason()            │
│  update.rs:       + parse_nlri_with_path_id() for Add-Path NLRI         │
├─────────────────────────────────────────────────────────────────────────┤
│  RIB Layer (rib/)                                                        │
│  types.rs:        + rpki_validity: RouteValidity on Route/RouteV6       │
│                   + path_id: Option<u32> on Route/RouteV6               │
│                   + peer_role: Option<u8> on PeerInfo                   │
│  adj_rib_in.rs:   + multi-path storage Vec<Route> per prefix            │
│  adj_rib_out.rs:  + Add-Path send: multiple paths with path IDs         │
│  decision/select: + step_rpki_validity() tiebreaker                     │
├─────────────────────────────────────────────────────────────────────────┤
│  Config Layer (config/types.rs)                                          │
│  PeerConfig: + gtsm, role, add_path_receive, add_path_send,             │
│                shutdown_reason fields                                    │
│  RouterConfig: + rpki: Option<RpkiConfig>                               │
└─────────────────────────────────────────────────────────────────────────┘
```

---

## Component Boundaries: New vs Modified

| Component | Status | What Changes |
|-----------|--------|--------------|
| `src/rpki/` | **NEW** | Entire directory: RpkiManager actor, RTR protocol, VRP cache |
| `src/tcp_md5.rs` | MODIFIED | Add `set_gtsm()` helper; `IP_MINTTL` constant (Linux = 21) |
| `src/bgp/capabilities.rs` | MODIFIED | Add `AddPath` (code 69) and `BgpRole` (code 9) variants |
| `src/bgp/attributes.rs` | MODIFIED | Add `PathAttribute::Otc(u32)` (type 35) |
| `src/bgp/messages.rs` | MODIFIED | Add `NotificationMessage::cease_with_reason()` |
| `src/bgp/update.rs` | MODIFIED | Add path-ID-aware NLRI parser for Add-Path |
| `src/session.rs` | MODIFIED | `PeerCommand::Shutdown` carries `Option<String>` reason |
| `src/peer_manager.rs` | MODIFIED | GTSM socket setup; pass role/add-path flags to FSM |
| `src/rib/types.rs` | MODIFIED | `Route`/`RouteV6`: +`rpki_validity`, +`path_id`; `PeerInfo`: +`peer_role` |
| `src/rib/adj_rib_in.rs` | MODIFIED | Multi-path storage for Add-Path |
| `src/rib/adj_rib_in_v6.rs` | MODIFIED | Multi-path storage for Add-Path (parallel V6) |
| `src/rib/adj_rib_out.rs` | MODIFIED | Add-Path send with path ID assignment |
| `src/rib/adj_rib_out_v6.rs` | MODIFIED | Add-Path send (parallel V6) |
| `src/rib/manager.rs` | MODIFIED | OTC validation, RPKI query integration, Add-Path aware encode |
| `src/decision/select.rs` | MODIFIED | Add ROV tiebreaker step |
| `src/config/types.rs` | MODIFIED | Add `gtsm`, `role`, `add_path_*`, `shutdown_reason` to PeerConfig; add `RpkiConfig` struct to RouterConfig |
| `src/router.rs` | MODIFIED | Spawn RpkiManager; wire `rpki_tx` into RibManager |
| `src/bgp/fsm.rs` | MODIFIED | Store `advertise_add_path`, `advertise_role` flags; include in OPEN construction |

**Unchanged:** `bfd/`, `fib/`, `management/`, `cli/`, `gr_state.rs`, `policy/`, `config/persistence.rs`

---

## Data Flow Changes

### ROV Validation Flow

```
RTR Server (Routinator/etc)
    │ TCP RFC 8210 PDUs
    ▼
RpkiManager::run() loop
    │ VRP cache update
    ▼
vrp_cache: HashMap<prefix, Vec<VrpEntry>>
    │
    │  On UpdateReceived in RibManager:
    ▼
RibManager receives ParsedUpdate
    → stores in AdjRibIn
    → runs select_best()
    → sends RpkiCommand::Validate to RpkiManager
    ← RouteValidity (Valid/Invalid/NotFound)
    → sets Route::rpki_validity
    → if Invalid and rpki_invalid_action=Drop: discard from LocRib
    → FIB sync
```

### Add-Path Flow (receive side)

```
Peer UPDATE with Path IDs in NLRI
    │ session.rs parses with add_path flag
    ▼
ParsedUpdate::nlri = [(path_id, prefix), ...]
    │
    ▼
RibManager::UpdateReceived
    → AdjRibIn::insert(prefix, path_id, route)
    → stored as Vec<Route> per prefix
    → select_best() over all paths for the prefix
    → best path → LocRib
```

### OTC Validation Flow

```
Peer UPDATE with PathAttribute::Otc(as_number)
    │
    ▼
RibManager::UpdateReceived
    → check peer_role from PeerInfo
    → if role requires OTC enforcement:
        → if route received from non-Customer and has OTC: treat-as-withdraw
        → if route received from Customer session: set OTC(local_as) on outbound
    → store in AdjRibIn (without OTC manipulation in inbound copy)
    → apply OTC on outbound in AdjRibOut building
```

### Shutdown Communication Flow

```
PeerConfig::admin_down = true
PeerConfig::shutdown_reason = Some("maintenance window")
    │
    ▼
PeerManager → PeerCommand::ShutdownWithReason { reason }
    │
    ▼
session.rs execute_actions()
    → NotificationMessage::cease_with_reason(subcode=2, reason)
    → BgpMessage::Notification encoded with RFC 8203 data field
    → sent over TCP before close
```

---

## Build Order Recommendation

Features ordered by dependency and blast radius:

**Phase 1: GTSM + Shutdown Communication** (independent, narrow changes)

GTSM and Shutdown Communication touch the fewest components and have zero dependencies on each other or later features. GTSM is a socket option change in `tcp_md5.rs` and `peer_manager.rs`. Shutdown Communication is a NOTIFICATION data encoding change. Build these first to validate the socket infrastructure (GTSM) and the PeerCommand/NOTIFICATION pipeline (Shutdown) before touching the RIB.

**Phase 2: BGP Roles / OTC** (depends on: capabilities.rs, attributes.rs already stable)

BGP Roles require capability parsing + a new path attribute + RibManager validation logic. The codec and attributes layers are well-established; this is the first RibManager behavior change. Build after GTSM/Shutdown to keep Phase 1 clean. OTC validation is the most RFC-nuanced piece in this milestone — validate against FRR first.

**Phase 3: RPKI / ROV** (depends on: nothing from above, but benefits from clean RibManager)

RpkiManager is a self-contained new actor. Build the RTR client + VRP cache first, then integrate with RibManager. The integration is one new field on Route and one new decision step. RPKI can be built before Add-Path since it only changes the decision tiebreaker, not the storage structure.

**Phase 4: Add-Path** (most complex, last)

Add-Path requires structural changes to AdjRibIn/AdjRibOut storage (Vec<Route> per prefix) and NLRI encoding. These changes touch the most code and have the highest regression risk to the 561-test suite. Build last so the other features are locked in before the RIB storage changes. The parallel V4/V6 struct pattern means each AdjRibIn change doubles — budget accordingly.

---

## Architectural Patterns to Follow

### Pattern: Actor isolation (established in v2.2 with BFD)

RpkiManager follows the same actor pattern as BfdManager: independent tokio task, command channel in, event channel out. RibManager does not call RpkiManager synchronously — it sends a command and updates the route's `rpki_validity` field when the reply arrives. This keeps the hot path non-blocking.

**Apply to:** RpkiManager design.

### Pattern: Additive parallel V6 structs (established in v2.1)

Do not add generics over AFI. When Add-Path changes `AdjRibIn`, change `AdjRibInV6` identically. This preserves the 364+ IPv4 test suite without any risk of AFI dispatch bugs bleeding across.

**Apply to:** Add-Path changes to adj_rib_in, adj_rib_out, loc_rib.

### Pattern: PeerInfo as capability summary (established in v1.1)

New negotiated capabilities are stored in `PeerInfo` as `bool` fields, populated on `PeerUp`. RibManager uses `PeerInfo` to gate encoding decisions. Add `peer_supports_add_path_send`, `peer_role` to `PeerInfo` — do not query the config from within RibManager.

**Apply to:** Add-Path and BGP Roles integration.

### Pattern: Config fields with serde defaults (established throughout)

All new `PeerConfig` fields (`gtsm`, `role`, `add_path_receive`, `add_path_send`, `shutdown_reason`) use `#[serde(default)]`. Existing config files without these fields must deserialize cleanly.

---

## Anti-Patterns to Avoid

### Anti-Pattern: Inline RTR validation in the decision hot path

**What:** Calling `rpki_tx.send().await` and waiting for a reply inside `select_best()`.
**Why bad:** Adds RTR round-trip latency (~1-5ms) to every route selection event. With a full table of 500K prefixes, this would stall the RibManager for minutes.
**Do this instead:** Validate asynchronously. Store `rpki_validity` on the Route when validation completes. Re-run decision after a batch VRP update.

### Anti-Pattern: Generics over AFI in RIB types

**What:** Refactoring `AdjRibIn<T>` to be generic over `Route`/`RouteV6` to avoid duplicating Add-Path changes.
**Why bad:** Breaks the existing 561-test suite which directly constructs typed `AdjRibIn`. The project decision (v2.1 key decision) explicitly chose parallel structs over generics.
**Do this instead:** Duplicate the Add-Path changes in both `adj_rib_in.rs` and `adj_rib_in_v6.rs`. The diff is mechanical.

### Anti-Pattern: Flushing the VRP cache on RTR disconnect

**What:** Setting all routes to NotFound when the RTR session drops.
**Why bad:** RFC 8210 §7 explicitly says VRPs from a disconnected cache SHOULD be retained and used until the session is restored. Flushing would cause Invalid→NotFound transitions and could re-admit hijacked prefixes.
**Do this instead:** Keep the VRP cache stale on disconnect. Log a warning. Re-sync on reconnect using the Serial Number to fetch incremental updates.

### Anti-Pattern: OTC attribute forwarding in the unknown-transitive passthrough

**What:** OTC (type 35) is optional-transitive, so the existing unknown-attribute passthrough (v1.1) would forward it unchanged.
**Why bad:** RFC 9234 §4 requires OTC to be stripped or validated, not blindly forwarded.
**Do this instead:** Add explicit handling for type 35 in the attribute parser before the unknown-attribute fallthrough case. Handle OTC explicitly regardless of the unknown-passthrough logic.

---

## Integration Points Summary

| Feature | Touches Session/FSM | Touches RibManager | Touches Wire Codec | New Component |
|---------|---------------------|-------------------|-------------------|---------------|
| GTSM | peer_manager.rs socket setup only | No | No | No |
| Shutdown Comm. | PeerCommand extension | No | NotificationMessage encoding | No |
| BGP Roles/OTC | Capability advertisement | OTC validation | Capability + Attribute parsing | No |
| RPKI/ROV | No | Decision tiebreaker, route validity | No | RpkiManager actor |
| Add-Path | Capability advertisement, path-ID NLRI | AdjRibIn/Out storage rewrite | NLRI parse/encode | No |

---

## Sources

- RFC 5082: https://www.rfc-editor.org/rfc/rfc5082 (GTSM — IP_MINTTL socket option)
- RFC 8203: https://www.rfc-editor.org/rfc/rfc8203 (Shutdown Communication — Cease data encoding)
- RFC 9234: https://www.rfc-editor.org/rfc/rfc9234 (BGP Roles, OTC attribute type 35, code 9 capability)
- RFC 8210: https://www.rfc-editor.org/rfc/rfc8210 (RTR protocol — PDU format, serial numbers, VRP distribution)
- RFC 6811: https://www.rfc-editor.org/rfc/rfc6811 (Route Origin Validation — Valid/Invalid/NotFound algorithm)
- RFC 7911: https://www.rfc-editor.org/rfc/rfc7911 (Add-Path — code 69 capability, path ID NLRI encoding)
- Source: src/bgp/capabilities.rs (existing capability parse/encode structure)
- Source: src/rib/manager.rs (RibManager struct fields, RibCommand enum)
- Source: src/rib/types.rs (Route/RouteV6/PeerInfo struct definitions)
- Source: src/tcp_md5.rs (socket2-based raw socket setup pattern for GTSM reuse)
- Source: src/bfd/manager.rs (BfdManager actor pattern for RpkiManager design)
- Source: src/config/types.rs (PeerConfig/RouterConfig serde patterns)

---
*Architecture research for: v2.3 BGP Security & Path Diversity (RPKI/ROV, Add-Path, BGP Roles/OTC, GTSM, Shutdown Communication)*
*Researched: 2026-03-23*
