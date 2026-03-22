# Architecture Research: IPv6 Unicast MP-BGP (v2.1)

**Domain:** Extending an existing Rust BGP router with IPv6 Unicast MP-BGP (RFC 4760)
**Researched:** 2026-03-22
**Confidence:** HIGH — based on RFC text (RFC 4760, RFC 2545, RFC 4724), direct codebase reading, and rtnetlink 0.20 API verification

---

## Existing Architecture (v2.0 Baseline)

```
┌─────────────────────────────────────────────────────────────────┐
│                        Session Layer                            │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐          │
│  │ peer_session │  │ peer_session │  │ peer_session │  ...     │
│  │  (FSM actor) │  │  (FSM actor) │  │  (FSM actor) │          │
│  └──────┬───────┘  └──────┬───────┘  └──────┬───────┘          │
│         │ PeerEvent        │                  │                  │
├─────────┴──────────────────┴──────────────────┴─────────────────┤
│                       PeerManager                               │
│  collision resolution, TCP-MD5 listener, session lifecycle      │
│                         │ RibCommand                            │
├─────────────────────────┴───────────────────────────────────────┤
│                        RibManager                               │
│  AdjRibIn   LocRib   AdjRibOut   GrState   MraiTimer           │
│  keyed: HashMap<(Ipv4Addr,u8), Route>  per peer                 │
│                         │ FibCommand::Sync                      │
├─────────────────────────┴───────────────────────────────────────┤
│                       FibSyncTask                               │
│  diff-based reconciliation → FibSink (NetlinkFib)              │
│  NetlinkFib: RouteMessageBuilder<Ipv4Addr> only                 │
└─────────────────────────────────────────────────────────────────┘
```

### What Is IPv4-Only Today

| Component | IPv4 Coupling |
|-----------|---------------|
| `rib/types.rs::Route` | `prefix: Ipv4Network` |
| `rib/adj_rib_in.rs::AdjRibIn` | `HashMap<(Ipv4Addr, u8), Route>` inner key |
| `rib/loc_rib.rs::LocRib` | `HashMap<Ipv4Network, Route>` |
| `rib/adj_rib_out.rs::AdjRibOut` | `HashMap<Ipv4Network, Route>` |
| `rib/manager.rs::RibManager` | `GetLocRib` reply is `Vec<(Ipv4Network, Route)>` |
| `bgp/update.rs::ParsedUpdate` | `withdrawn: Vec<Ipv4Network>`, `nlri: Vec<Ipv4Network>` |
| `bgp/update.rs::encode_update` | IPv4 NLRI/withdrawn only |
| `bgp/attributes.rs::PathAttribute` | `NextHop(Ipv4Addr)` — no IPv6 next-hop variant |
| `fib/mod.rs::FibSink` | `add_route(Ipv4Network, Ipv4Addr)` |
| `fib/task.rs::FibSyncTask` | `HashMap<Ipv4Network, Ipv4Addr>` |
| `fib/netlink.rs::NetlinkFib` | `RouteMessageBuilder<Ipv4Addr>` |
| `bgp/fsm.rs` OPEN generation | advertises `MultiprotocolExtensions { afi: 1, safi: 1 }` only |
| `bgp/fsm.rs` GR capability | `afis: vec![(1, 1, false)]` hardcoded IPv4 |
| `policy/prefix_list.rs` | `Ipv4Network` only |

---

## Target Architecture (v2.1)

```
┌─────────────────────────────────────────────────────────────────┐
│                        Session Layer (unchanged)                │
│  peer_session FSM actors — no AFI awareness needed              │
│  MP-BGP attributes arrive as opaque PathAttribute variants      │
├─────────────────────────────────────────────────────────────────┤
│                 Wire Codec / Update Parser                      │
│  parse_update: recognizes attr type 14 (MP_REACH_NLRI)          │
│               and attr type 15 (MP_UNREACH_NLRI)                │
│  ParsedUpdate grows: mp_reach / mp_unreach optional fields      │
│  encode_update: emits MP_REACH_NLRI / MP_UNREACH_NLRI           │
├─────────────────────────────────────────────────────────────────┤
│                       RibManager                               │
│  Dispatches on AFI/SAFI:                                        │
│  ┌─────────────────────┐  ┌─────────────────────┐             │
│  │  IPv4 Unicast RIB   │  │  IPv6 Unicast RIB   │             │
│  │  (AdjRibIn/Loc/Out) │  │  (AdjRibIn/Loc/Out) │             │
│  └─────────────────────┘  └─────────────────────┘             │
│  GrState per-peer already stores Vec<(u16, u8)> AFI/SAFI       │
│  EoR detection extended: IPv6 EoR = MP_UNREACH_NLRI empty      │
├─────────────────────────────────────────────────────────────────┤
│                       FibSyncTask                              │
│  Two commands:                                                  │
│  FibCommand::Sync(HashMap<Ipv4Network, Ipv4Addr>)              │
│  FibCommand::SyncV6(HashMap<Ipv6Network, Ipv6Addr>)            │
│  NetlinkFib: RouteMessageBuilder<Ipv6Addr> for IPv6            │
└─────────────────────────────────────────────────────────────────┘
```

---

## Component-by-Component Integration Analysis

### 1. Wire Codec — PathAttribute and ParsedUpdate

**Status: MODIFIED**

Add two new `PathAttribute` variants (RFC 4760 attribute type codes 14 and 15):

```rust
pub enum PathAttribute {
    // ... existing variants ...
    MpReachNlri {
        afi: u16,
        safi: u8,
        next_hop_global: Ipv6Addr,
        next_hop_link_local: Option<Ipv6Addr>, // RFC 2545: present for eBGP on shared subnet
        nlri: Vec<Ipv6Network>,
    },
    MpUnreachNlri {
        afi: u16,
        safi: u8,
        withdrawn: Vec<Ipv6Network>,
    },
}
```

`ParsedUpdate` does not need new fields. The MP_REACH/UNREACH information lives inside `attributes: Vec<PathAttribute>`. RibManager inspects attributes for `MpReachNlri` and `MpUnreachNlri` variants after parsing. This avoids a breaking change to `ParsedUpdate` and keeps the codec symmetric.

`parse_update` changes:
- Add cases for type code 14 and 15 in the attribute parser loop
- Type 14 (MP_REACH_NLRI): parse AFI (2B) + SAFI (1B) + next-hop-len (1B) + next-hop bytes + reserved (1B) + IPv6 NLRI prefix list
- Type 15 (MP_UNREACH_NLRI): parse AFI (2B) + SAFI (1B) + withdrawn IPv6 prefix list
- Unknown AFI/SAFI in MP_REACH: treat as `Unknown` attribute per RFC 4760 §5 (silently ignore unrecognized AFI/SAFI)

`encode_update` changes:
- Add encoding of `MpReachNlri` and `MpUnreachNlri` variants in `encode_attribute`
- For IPv6 outbound: emit only `MP_REACH_NLRI` (no `NEXT_HOP` type-3 attribute — it does not apply to IPv6)
- IPv4 outbound path is unchanged

IPv6 NLRI wire format: prefixes packed as `(prefix_len: u8, prefix_bytes[0..ceil(prefix_len/8)])` — same variable-length scheme as IPv4 NLRI, up to 16 address bytes. Prefix length is 0..=128.

### 2. Next-Hop Encoding (RFC 2545)

**Status: NEW LOGIC in encode path**

IPv6 next-hop goes in `MP_REACH_NLRI`, never in `NEXT_HOP` (type 3).

Next-hop length rules (RFC 2545 §2):
- `next_hop_len = 16`: global IPv6 address only — used for iBGP and eBGP where link-local is unavailable
- `next_hop_len = 32`: global (16 bytes) + link-local (16 bytes) — used for eBGP when sharing a direct IPv6 subnet

Practical rule for v2.1: For eBGP peers on a direct IPv6 link, include both. For iBGP peers, send global only. `PeerConfig` needs to carry the local IPv6 interface address for next-hop-self on outbound advertisements.

Receiving (inbound): Accept both 16-byte and 32-byte next-hop. Store global address in `RouteV6` for FIB. Store link-local separately if needed for kernel route install on directly connected eBGP links.

### 3. Capability Negotiation — FSM OPEN Generation

**Status: MODIFIED (bgp/fsm.rs)**

Current OPEN advertises:
- `MultiprotocolExtensions { afi: 1, safi: 1 }` — IPv4 unicast
- `GracefulRestart { afis: [(1, 1, false)] }` — IPv4 unicast only

After v2.1:
- `MultiprotocolExtensions { afi: 1, safi: 1 }` — IPv4 unicast (existing)
- `MultiprotocolExtensions { afi: 2, safi: 1 }` — IPv6 unicast (new)
- `GracefulRestart { afis: [(1, 1, false), (2, 1, false)] }` — both AFIs

The FSM itself needs no AFI/SAFI awareness beyond advertising the capability. Capability parsing already handles `MultiprotocolExtensions` (code 1) in `capabilities.rs` — no changes there.

`PeerInfo` gains one new field:
```rust
pub peer_supports_ipv6_unicast: bool, // peer advertised AFI=2/SAFI=1 in OPEN
```

Extracted from the peer's OPEN capabilities, passed into RibManager via `PeerUp`. Used to decide whether to advertise IPv6 routes to a given peer.

### 4. RIB Manager — Per-AFI/SAFI Tables

**Status: MODIFIED (rib/manager.rs, rib/adj_rib_in.rs, rib/loc_rib.rs, rib/adj_rib_out.rs, rib/types.rs)**

Three options considered for the `Route` type:

- Option A: Parallel `RouteV6` struct — requires duplicating RIB types
- Option B: Enum-keyed `IpPrefix` in `Route` — requires touching all IPv4 code paths
- Option C: Separate parallel V6 RIB structs — zero risk to existing IPv4 code

**Recommendation: Option C.** This is the lowest-risk approach for v2.1. Zero breakage to the existing 364-test IPv4 suite. RibManager dispatches on AFI from parsed attributes. GrState already uses `Vec<(u16, u8)>` naturally extending to both AFIs.

New types:
```rust
// rib/types.rs (new)
pub struct RouteV6 {
    pub prefix: Ipv6Network,
    pub attributes: Vec<PathAttribute>,
    pub source: RouteSource,
    pub peer_info: PeerInfo,
    pub received_at: Instant,
    pub is_stale: bool,
    pub next_hop_global: Ipv6Addr,
    pub next_hop_link_local: Option<Ipv6Addr>,
}
```

New files: `rib/adj_rib_in_v6.rs`, `rib/loc_rib_v6.rs`, `rib/adj_rib_out_v6.rs` — mirror structure of their IPv4 counterparts with `Ipv6Network`/`Ipv6Addr` key types.

RibManager dispatch on `UpdateReceived`:
```
if attributes contains MpReachNlri { afi: 2, safi: 1 }:
    → handle_ipv6_update(peer, mp_reach, peer_info, route_source)
if attributes contains MpUnreachNlri { afi: 2, safi: 1 }:
    → handle_ipv6_withdraw(peer, mp_unreach)
// existing IPv4 path handles traditional withdrawn/nlri fields unchanged
```

`GetLocRib` command: add `GetLocRibV6` variant for the management interface. IPv4 path unchanged.

### 5. IPv6 End-of-RIB (RFC 4724 Interaction)

**Status: MODIFIED (rib/manager.rs EoR detection)**

RFC 4724 §2 specifies:
- IPv4 EoR: empty UPDATE (no withdrawn, no attributes, no NLRI)
- IPv6 EoR: UPDATE containing only `MP_UNREACH_NLRI` with AFI=2/SAFI=1 and zero withdrawn routes

IPv6 EoR detection:
```rust
fn is_ipv6_eor(update: &ParsedUpdate) -> bool {
    update.withdrawn.is_empty()
    && update.nlri.is_empty()
    && update.attributes.len() == 1
    && matches!(&update.attributes[0],
        PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn }
        if withdrawn.is_empty()
    )
}
```

The existing `EorReceived` RibCommand is reused — session.rs detects IPv6 EoR and sends the same command. `GrState::StaleRetention { peer_afis }` already holds the negotiated AFI/SAFI list. The RibManager clears stale routes per AFI when EoR arrives.

`gr_afis_for_peer()` currently returns `vec![(1u16, 1u8)]` hardcoded. After v2.1 it returns the correct list based on `peer_supports_ipv6_unicast` in the stored `PeerInfo`.

### 6. Decision Process

**Status: LOW CHANGE (decision/select.rs)**

`compare_routes` / `select_best` takes `&Route`. A parallel `select_best_v6(routes: &[RouteV6]) -> Option<&RouteV6>` is needed. The comparison logic is identical — LOCAL_PREF, AS_PATH length, ORIGIN, MED, eBGP/iBGP, oldest, BGP-ID, peer-IP. Only the type signature changes. A shared generic helper or a trait bound is possible but not required for v2.1.

### 7. Policy Engine — IPv6 Prefix Lists

**Status: MODIFIED (policy/prefix_list.rs, config/types.rs)**

Current `PrefixListEntry::prefix` is `Ipv4Network`. The `ipnetwork` crate already in Cargo.toml provides `IpNetwork` as an enum over both `Ipv4Network` and `Ipv6Network`.

Change `PrefixListEntry::prefix` to `ipnetwork::IpNetwork`. The `entry_matches` comparison (prefix containment + ge/le prefix length checks) works the same for IPv6 — `IpNetwork` exposes `.contains()` and `.prefix()` for both address families. TOML deserialization of IPv6 CIDR strings ("2001:db8::/32") works out of the box via `serde`.

`RouterConfig::connected_prefixes` changes from `Vec<Ipv4Network>` to `Vec<IpNetwork>` for next-hop reachability validation.

### 8. FIB Manager — IPv6 Route Sync

**Status: MODIFIED (fib/mod.rs, fib/task.rs, fib/netlink.rs)**

`rtnetlink 0.20` provides `RouteMessageBuilder<Ipv6Addr>` natively. `new()` on the IPv6 specialization automatically sets `address_family: Inet6`. No crate upgrade required.

`FibSink` trait extension:
```rust
#[async_trait]
pub trait FibSink: Send + 'static {
    async fn add_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()>;
    async fn del_route(&mut self, prefix: Ipv4Network, gateway: Ipv4Addr) -> anyhow::Result<()>;
    async fn add_route_v6(&mut self, prefix: Ipv6Network, gateway: Ipv6Addr) -> anyhow::Result<()>;
    async fn del_route_v6(&mut self, prefix: Ipv6Network, gateway: Ipv6Addr) -> anyhow::Result<()>;
}
```

`FibCommand` extension:
```rust
pub enum FibCommand {
    Sync(HashMap<Ipv4Network, Ipv4Addr>),
    SyncV6(HashMap<Ipv6Network, Ipv6Addr>),
}
```

`FibSyncTask` maintains `last_pushed_v4` and `last_pushed_v6` independently. Each `SyncV6` diffs against `last_pushed_v6` and calls `add_route_v6` / `del_route_v6`.

`NetlinkFib` new IPv6 methods use `RouteMessageBuilder::<Ipv6Addr>::new()`. `mockall` auto-generates the mock for the new trait methods — no manual mock changes needed.

### 9. gRPC / Management Server

**Status: MINOR MODIFICATION**

The `GetLocRib` RPC currently returns IPv4 routes. Add a `GetLocRibV6` RPC or extend the existing response. The proto definition needs a new message type for IPv6 routes. This is observability only and does not affect protocol correctness.

---

## Data Flow Changes

### Inbound IPv6 Route

```
Peer (FRR/BIRD)
    │ TCP stream
    ↓
bgp/codec.rs         frame BgpMessage::Update(payload)
    ↓
session.rs           parse_update(payload)
                     detects MpReachNlri { afi: 2, safi: 1 } in attributes
                     detects IPv6 EoR via is_ipv6_eor()
    ↓
RibCommand::UpdateReceived { peer, update, peer_info, route_source }
    ↓
rib/manager.rs       inspect attributes for MpReachNlri
                     apply inbound policy (IpNetwork prefix list)
                     AdjRibInV6::insert(peer, prefix6, route_v6)
                     select_best_v6 → LocRibV6::update
    ↓
FibCommand::SyncV6(snapshot_v6)
    ↓
fib/task.rs          diff against last_pushed_v6
    ↓
fib/netlink.rs       RouteMessageBuilder<Ipv6Addr> → RTM_NEWROUTE / RTM_DELROUTE
```

### Outbound IPv6 Route Advertisement

```
LocRibV6 update → AdjRibOutV6 build
    ↓
RibManager           for each peer where peer_supports_ipv6_unicast:
                     apply outbound policy
                     encode_update with MpReachNlri attribute (no NEXT_HOP type 3)
                     MRAI gating (same timer as IPv4)
    ↓
PeerCommand::SendUpdate(BgpMessage::Update(...))
    ↓
bgp/codec.rs         frame and send
    ↓
Peer
```

### IPv6 End-of-RIB / GR Interaction

```
Peer sends UPDATE: only MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] }
    ↓
session.rs           is_ipv6_eor() → true
                     RibCommand::EorReceived { peer }  (reuse existing)
    ↓
RibManager           clear stale routes for IPv6 sub-RIB for this peer
                     check if all peer_afis have received EoR
                     if yes → GrState::Converged, cancel stalepath timer
```

---

## Build Order (Phase Sequence)

Dependencies flow bottom-up: codec before RIB, RIB before FIB, transport last.

### Phase 1 — Wire Codec

What: Add `MpReachNlri` and `MpUnreachNlri` `PathAttribute` variants. Implement parsing (attribute type codes 14 and 15) and encoding. Add IPv6 NLRI prefix codec (variable-length, 0..=128 prefix length). Handle next-hop length 16 and 32.

Why first: All other components depend on parsed MP_REACH/UNREACH. Fully unit-testable in isolation with no RIB, FIB, or sessions involved.

Tests: Decode known-good MP_REACH_NLRI bytes from Wireshark captures, encode/decode round-trips, 16-byte and 32-byte next-hop variants.

### Phase 2 — Capability Negotiation

What: FSM OPEN generation adds `MultiprotocolExtensions { afi: 2, safi: 1 }` and GR AFI list with `(2, 1, false)`. `PeerInfo` gains `peer_supports_ipv6_unicast`. `PeerManager` extracts the flag from received OPEN capabilities.

Why second: Required before sessions correctly signal IPv6 support. RIB can still be IPv4-only at this point.

Tests: OPEN encode/decode round-trip with dual AFI, `PeerInfo` field populated from parsed capabilities.

### Phase 3 — IPv6 RIB Tables

What: Add `RouteV6`, `AdjRibInV6`, `LocRibV6`, `AdjRibOutV6`. Add `select_best_v6`. Extend RibManager with dual-table dispatch. Handle `MpReachNlri`/`MpUnreachNlri` in `UpdateReceived`. Implement IPv6 EoR detection. Fix `gr_afis_for_peer` to return both AFIs when applicable.

Why third: Depends on Phase 1 (parsed attributes) and Phase 2 (capability flags). Unit-testable with mock peers before FIB is extended.

Tests: IPv6 route insert/withdraw, best path selection, stale marking, EoR clearing, GR AFI list covering both families.

### Phase 4 — Policy Engine IPv6 Support

What: Change `PrefixListEntry::prefix` to `IpNetwork`. Update `entry_matches`. Extend `RouterConfig::connected_prefixes` to `Vec<IpNetwork>`. Config deserialization of IPv6 CIDR strings.

Why fourth: Can be done in parallel with Phase 3 but depends on `RouteV6` existing in the RIB layer.

Tests: IPv6 prefix list match/deny, ge/le with 128-bit prefix lengths.

### Phase 5 — FIB IPv6 Sync

What: Extend `FibSink` trait with `add_route_v6`/`del_route_v6`. Add `FibCommand::SyncV6`. Dual-table `FibSyncTask`. `NetlinkFib` implements IPv6 via `RouteMessageBuilder<Ipv6Addr>`.

Why fifth: Depends on Phase 3 (LocRibV6 snapshots). `rtnetlink 0.20` natively supports this — no crate upgrade.

Tests: Mock FIB sink v6 calls, diff reconciliation for IPv6, no-op when unchanged.

### Phase 6 — IPv6 Peer Transport + Containerlab Validation

What: `PeerConfig` IPv6 address support. TCP listener accepts IPv6 connections (dual-stack or `[::]:179`). Containerlab topology with IPv6 peering between OpenRouter and FRR/BIRD. End-to-end route exchange validation.

Why last: Integration validation. Requires all prior phases functional. `tokio::TcpStream` is already AFI-agnostic.

Tests: Lab: OpenRouter peers with FRR over IPv6, exchanges `2001:db8::/48` prefixes, FIB receives kernel IPv6 routes, `show bgp ipv6 unicast` on FRR matches.

---

## Architectural Patterns

### Pattern 1: AFI Dispatch at RibManager Boundary

**What:** RibManager is the single point that inspects AFI/SAFI and routes to the correct sub-RIB. The session layer and FSM remain AFI-agnostic — they carry `ParsedUpdate` with opaque `PathAttribute` values.

**Why:** Keeps FSM complexity minimal. Session actors do not need to understand address families. This matches how production implementations (FRR, BIRD) structure their BGP daemon internally.

**Trade-off:** RibManager grows larger, but it is already the central coordinator with all RIB state.

### Pattern 2: Additive Variants in PathAttribute

**What:** Add `MpReachNlri` and `MpUnreachNlri` as typed enum variants rather than raw bytes. Existing `Unknown` variant handles unrecognized AFI/SAFIs at the wire level.

**Why:** Type-safe extraction in RibManager. No stringly-typed parsing in business logic. Consistent with how `ExtCommunity`, `LargeCommunity`, and `As4Path` were added in v1.1.

**Trade-off:** `encode_attribute` match arm list grows. No functional downside.

### Pattern 3: Separate V6 RIB Structs

**What:** Parallel `RouteV6`, `AdjRibInV6`, `LocRibV6`, `AdjRibOutV6` rather than a generic or union type.

**Why:** Zero risk to the existing IPv4 test suite. Simple, focused structs. The generalization (a single RIB parameterized by address family) is YAGNI at this scope — OpenRouter is not implementing MPLS VPN or EVPN in v2.1.

**Trade-off:** Some code duplication in RIB structs. Acceptable for v2.1; can be refactored if more AFIs are added later.

---

## Anti-Patterns to Avoid

### Anti-Pattern 1: IPv4 NEXT_HOP for IPv6 Routes

**What people do:** Emit a `PathAttribute::NextHop(Ipv4Addr)` alongside `MpReachNlri` for IPv6 routes.

**Why it's wrong:** RFC 4760 §5 and RFC 2545 §3 specify that IPv6 next-hop lives exclusively in `MP_REACH_NLRI`. FRR and BIRD will reject or mishandle an IPv4 `NEXT_HOP` attribute in an IPv6 UPDATE. `NEXT_HOP` (type 3) is mandatory only for IPv4 unicast.

**Do this instead:** For outbound IPv6 UPDATEs, emit only `ORIGIN`, `AS_PATH`, `LOCAL_PREF` (if iBGP), and `MP_REACH_NLRI`. Never emit type-3 `NEXT_HOP`.

### Anti-Pattern 2: Always Sending 32-Byte Next-Hop (Global + Link-Local)

**What people do:** Include both global and link-local in every IPv6 `MP_REACH_NLRI`.

**Why it's wrong:** RFC 2545 §2 specifies link-local is included only when sharing a common subnet with the peer. For iBGP sessions using loopback-addressed next-hops, a link-local is meaningless. FRR logs warnings when it receives link-local next-hops on non-directly-connected sessions.

**Do this instead:** 32-byte for eBGP on directly connected IPv6 link. 16-byte (global only) for iBGP and eBGP through loopbacks.

### Anti-Pattern 3: Detecting IPv6 EoR as an Empty UPDATE

**What people do:** Reuse the existing "empty UPDATE" IPv4 EoR check for IPv6.

**Why it's wrong:** IPv6 EoR is an UPDATE with `MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] }` — it is not an empty UPDATE. Missing this means the GR stalepath timer never clears for IPv6 peers, causing routes to be flushed after `stalepath_time` even after convergence.

**Do this instead:** Implement `is_ipv6_eor()` matching the RFC 4724 §2 MP-BGP EoR pattern. Emit IPv6 EoR correctly after sending all IPv6 routes to a peer.

### Anti-Pattern 4: Locking Shared State Between IPv4 and IPv6 Sub-RIBs

**What people do:** Introduce a shared Mutex or RwLock between IPv4 and IPv6 RIB tables.

**Why it's wrong:** RibManager is a single-threaded tokio actor that owns both tables. No synchronization is needed — the actor processes one RibCommand at a time. Adding shared locks reintroduces the complexity the actor model eliminates.

**Do this instead:** RibManager owns both `adj_rib_in` (IPv4) and `adj_rib_in_v6` (IPv6) as direct struct fields. Process them sequentially in the actor loop.

---

## Integration Points Summary

| Boundary | Communication | Change Type |
|----------|---------------|-------------|
| Wire → RibManager | `PathAttribute::MpReachNlri` / `MpUnreachNlri` in `ParsedUpdate.attributes` | NEW variants in existing channel |
| FSM → PeerManager | `Capability::MultiprotocolExtensions { afi: 2, safi: 1 }` in OPEN | EXTENDED (already parsed, now advertised) |
| PeerManager → RibManager | `PeerInfo::peer_supports_ipv6_unicast` flag in `PeerUp` | NEW field in existing struct |
| RibManager → FibSyncTask | `FibCommand::SyncV6(HashMap<Ipv6Network, Ipv6Addr>)` | NEW variant in existing channel |
| FibSyncTask → NetlinkFib | `add_route_v6(Ipv6Network, Ipv6Addr)` / `del_route_v6` | NEW trait methods |
| RibManager GrState | `gr_afis_for_peer()` returns `[(1,1), (2,1)]` when applicable | EXTENDED existing function |
| RibManager EoR | `is_ipv6_eor()` detection, reuse `EorReceived` RibCommand | NEW detection, REUSE command |

---

## New vs Modified Components

| Component | New or Modified | Notes |
|-----------|-----------------|-------|
| `bgp/attributes.rs` | MODIFIED | Add `MpReachNlri`, `MpUnreachNlri` variants |
| `bgp/update.rs` | MODIFIED | Parse/encode type 14/15; IPv6 NLRI prefix codec |
| `bgp/fsm.rs` | MODIFIED | OPEN: add IPv6 capability + GR AFI list |
| `bgp/capabilities.rs` | UNCHANGED | Already handles `MultiprotocolExtensions` parsing/encoding |
| `rib/types.rs` | MODIFIED | Add `RouteV6`, extend `PeerInfo` with `peer_supports_ipv6_unicast` |
| `rib/adj_rib_in_v6.rs` | NEW | IPv6 Adj-RIB-In |
| `rib/loc_rib_v6.rs` | NEW | IPv6 Loc-RIB |
| `rib/adj_rib_out_v6.rs` | NEW | IPv6 Adj-RIB-Out |
| `rib/manager.rs` | MODIFIED | Dual-table dispatch, IPv6 EoR, GR AFI extension, SyncV6 push |
| `rib/mod.rs` | MODIFIED | Re-export new V6 RIB types |
| `decision/select.rs` | MODIFIED | Add `select_best_v6` / `compare_routes_v6` |
| `policy/prefix_list.rs` | MODIFIED | `IpNetwork` instead of `Ipv4Network` for prefix entries |
| `config/types.rs` | MODIFIED | `PrefixListEntry::prefix` → `IpNetwork`; `connected_prefixes` → `Vec<IpNetwork>`; `PeerConfig` IPv6 addr |
| `fib/mod.rs` | MODIFIED | Extend `FibSink` trait with v6 methods |
| `fib/task.rs` | MODIFIED | Dual-table `FibSyncTask`, `FibCommand::SyncV6` |
| `fib/netlink.rs` | MODIFIED | `RouteMessageBuilder<Ipv6Addr>` for v6 install/remove |
| `management/` | MODIFIED | Extend gRPC for IPv6 route observability |
| `peer_manager.rs` | MODIFIED | Dual-stack or IPv6 TCP listener, `PeerConfig` IPv6 address |
| `session.rs` | MODIFIED | `is_ipv6_eor()` detection logic |

---

## Sources

- [RFC 4760 — Multiprotocol Extensions for BGP-4](https://www.rfc-editor.org/rfc/rfc4760) (HIGH — primary spec for MP_REACH_NLRI / MP_UNREACH_NLRI)
- [RFC 2545 — Use of BGP-4 Multiprotocol Extensions for IPv6](https://www.rfc-editor.org/rfc/rfc2545) (HIGH — IPv6 next-hop encoding rules, 16 vs 32 byte)
- [RFC 4724 — Graceful Restart Mechanism for BGP](https://www.rfc-editor.org/rfc/rfc4724) (HIGH — IPv6 EoR marker format for MP-BGP)
- [rtnetlink 0.20 RouteMessageBuilder docs](https://docs.rs/rtnetlink/0.20.0/rtnetlink/struct.RouteMessageBuilder.html) (HIGH — confirms `RouteMessageBuilder<Ipv6Addr>` with `Inet6` AF)
- [ipnetwork crate docs](https://docs.rs/ipnetwork/latest/ipnetwork/struct.Ipv6Network.html) (HIGH — `Ipv6Network` already in Cargo.toml)
- Codebase direct reading: all files under `src/bgp/`, `src/rib/`, `src/fib/`, `src/policy/`, `src/config/` (HIGH)

---

*Architecture research for: IPv6 Unicast MP-BGP integration into OpenRouter v2.0 architecture*
*Researched: 2026-03-22*
