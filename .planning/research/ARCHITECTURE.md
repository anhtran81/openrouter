# Architecture Research

**Domain:** BGP Graceful Restart + TCP Session Authentication integration
**Researched:** 2026-03-20
**Confidence:** HIGH (all integration points verified against source)

## Standard Architecture

### System Overview: Current State

```
┌─────────────────────────────────────────────────────────────────┐
│  router.rs (coordinator)                                         │
│  Loop: peer_rx | management_rx                                   │
│  Owns: peer_states (session_state, negotiated_hold_time)         │
├─────────────────────────────────────────────────────────────────┤
│  peer_manager.rs                      management/server.rs       │
│  Owns: sessions HashMap               gRPC → ManagementCommand   │
│  Handles: TCP accept + retry loop                                │
├──────────────┬──────────────────────────────────────────────────┤
│  session.rs  │  per-peer tokio task                              │
│  Drives FSM  │  Framed<TcpStream, BgpCodec> select! loop        │
│  Timers:     │  hold, keepalive, send_hold, connect_retry        │
├──────────────┴──────────────────────────────────────────────────┤
│  rib/manager.rs (RibManager)                                     │
│  Owns: AdjRibIn, LocRib, AdjRibOut                              │
│  Handles: UpdateReceived, PeerUp, PeerDown, RouteRefresh         │
│  MRAI: per-peer timer; withdrawals bypass                        │
├─────────────────────────────────────────────────────────────────┤
│  fib.rs (FibSyncTask)    bgp/capabilities.rs                     │
│  Netlink route sync      Capability enum + encode/parse          │
└─────────────────────────────────────────────────────────────────┘
```

### Component Responsibilities (Current)

| Component | Responsibility | Key Types |
|-----------|---------------|-----------|
| `router.rs` | Top-level coordinator; routes events between PeerManager, RibManager, gRPC | `PeerRuntimeState` |
| `peer_manager.rs` | TCP accept/reject, outgoing retry loop, collision resolution, RibManager wiring | `SessionHandle`, `CollisionOutcome` |
| `session.rs` | Per-peer FSM select! loop; dispatches UPDATEs to RibManager, events to PeerManager | `SessionState`, `PeerCommand`, `PeerEvent` |
| `bgp/fsm.rs` | Pure RFC 4271 state machine; no I/O; returns `Vec<Action>` | `Fsm`, `State`, `Event`, `Action` |
| `bgp/capabilities.rs` | OPEN capability encode/parse; current codes: MP-Ext(1), RouteRefresh(2), FourOctetASN(65) | `Capability` |
| `rib/manager.rs` | RIB pipeline: inbound policy, best-path selection, outbound encoding, MRAI, FIB sync | `RibManager`, `RibCommand` |
| `rib/types.rs` | `Route` with attributes, source, peer_info; `RouteSource` eBGP/iBGP | `Route`, `PeerInfo` |
| `config/types.rs` | TOML deserialization; `RouterConfig`, `PeerConfig` | `PeerConfig`, `RouterConfig` |
| `fib.rs` | Netlink-based FIB sync from Loc-RIB snapshot | `FibCommand`, `FibSyncTask` |

---

## v2.0 Integration Architecture

### Two Independent Features

GR and TCP auth are conceptually independent. TCP auth is a socket-level concern (pre-connection setup). GR is a session-state concern (RIB and FSM behaviour during reconnect). They share only `PeerConfig` as a common entry point for configuration.

**Build order consequence:** TCP auth can ship without GR, and GR can ship without TCP auth. However, GR depends on the GR capability being properly negotiated (capability code 64), so capabilities.rs must be extended before GR RIB logic can be tested end-to-end.

---

### TCP-MD5 / TCP-AO Integration

#### Where Socket Options Are Set

TCP-MD5 (`TCP_MD5SIG`, sockopt 14) and TCP-AO (`TCP_AO_ADD_KEY`, sockopt 38) must be set **before** `connect()` or `accept()` returns to BGP code. The kernel associates the key with the socket at the time of the call; setting it after the TCP handshake is complete has undefined behavior for MD5 and is rejected for AO.

This means the socket option must be applied in `peer_manager.rs`, not in `session.rs`. The session task receives an already-connected `TcpStream`.

#### Config Flow: TOML to Socket

```
PeerConfig { tcp_auth: Option<TcpAuthConfig> }
    ↓
peer_manager.rs: spawn_peer()
    ├── outgoing: TcpSocket::new_v4() → bind() → [apply_tcp_auth(socket, &auth)] → connect()
    └── incoming: TcpListener::accept() → [apply_tcp_auth(&stream, &auth)] → spawn session task
```

The `apply_tcp_auth` helper is a new `src/auth.rs` module with two functions:
- `apply_md5(socket, peer_addr, key: &[u8])` — wraps `setsockopt(TCP_MD5SIG_EXT)`
- `apply_ao(socket, peer_addr, key: &[u8], send_id: u8, recv_id: u8)` — wraps `setsockopt(TCP_AO_ADD_KEY)`

Both use `libc::setsockopt` directly via FFI or the `socket2` crate's raw fd access. Kernel 6.8 on this machine has both `TCP_MD5SIG`/`TCP_MD5SIG_EXT` (codes 14, 32) and `TCP_AO_ADD_KEY` (code 38) in `/usr/include/linux/tcp.h`.

#### Incoming TCP: Auth Mismatch Is Silent at BGP Layer

If the peer sends MD5-signed packets but the listener has no key set, the kernel silently drops the TCP SYN. The BGP accept loop never sees the connection. This is correct RFC 2385 behavior. No BGP-layer error handling is needed.

#### Listener-Side MD5: Must Set Before Accept

For incoming connections with MD5, `TCP_MD5SIG` must be set on the `TcpListener` socket (not per-connection). This means `PeerManager::run()` must apply MD5 keys to the listener before entering the accept loop, one `setsockopt` per configured peer that has MD5 enabled.

This is a structural constraint: the listener setup in `PeerManager::run()` must change from:
```rust
TcpListener::bind(("0.0.0.0", 179u16)).await
```
to using `socket2::Socket` so raw `setsockopt` calls can be made before binding. The `TcpListener` is then created from the `socket2::Socket` via `TcpListener::from_std()`.

#### Component Changes for TCP Auth

| Component | Change Type | What Changes |
|-----------|-------------|--------------|
| `config/types.rs` | Modified | Add `tcp_auth: Option<TcpAuthConfig>` to `PeerConfig` |
| `peer_manager.rs` | Modified | Use `socket2::Socket` for listener; call `apply_tcp_auth` before connect/accept |
| `src/auth.rs` | New | `TcpAuthConfig`, `apply_md5()`, `apply_ao()`, unsafe setsockopt wrappers |
| `Cargo.toml` | Modified | Add `socket2 = { version = "0.5", features = ["all"] }` |

#### No Changes Needed for TCP Auth

- `session.rs` — receives an already-authenticated `TcpStream`; no changes
- `bgp/fsm.rs` — auth is invisible to the FSM
- `rib/manager.rs` — no changes
- `bgp/capabilities.rs` — no changes

---

### Graceful Restart Integration

#### Capability Wire Format (RFC 4724 §3)

Capability code 64. Payload structure:
```
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
| Restart Flags |     Restart Time in Seconds   (12 bits)        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|          AFI          |   SAFI    |  Flags for addr family     |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- Restart Flags (4 bits): bit 0 = Restart State (R bit, set when restarting)
- Restart Time (12 bits): seconds peer will take to re-establish BGP
- Per-AFI/SAFI tuple: AFI(16) + SAFI(8) + Flags(8), where bit 7 of Flags = Forwarding State (F bit)

For IPv4-only (v2.0 scope), a single AFI=1/SAFI=1 tuple is emitted.

#### GR Negotiation: Capabilities Extension

Add `Capability::GracefulRestart { restart_time: u16, afi_safi_list: Vec<(u16, u8, u8)> }` to the `Capability` enum. Parse code 64 in `parse_capabilities()`. Add encoding in `encode_capabilities()`.

The FSM's `build_open()` must conditionally include the GR capability if the peer config enables GR. This requires threading `PeerConfig` (or a subset) into `Fsm::new()`, which currently only takes `local_as`, `router_id`, `hold_time`, and `peer_addr`.

#### GR State: Where It Lives

GR state per peer needs to be tracked in two places:

**In `session.rs` / `SessionState`:** Whether the current session was established with a GR-capable peer, and the negotiated restart time. Populated on `ReportSessionEstablished` when peer's OPEN contains GR capability.

**In `rib/manager.rs` / `RibManager`:** Whether Adj-RIB-In routes from a peer are stale (retained after session drop) and the deadline for the restart timer. This is the authoritative state for stale route retention.

```rust
// New struct in rib/manager.rs or gr.rs
struct GrPeerState {
    restart_time_secs: u16,           // from peer's GR capability in OPEN
    stale_deadline: Option<Instant>,  // set when peer goes down, used for timer
    eor_received: bool,               // whether EoR was received after reconnect
}
```

`RibManager` gets a `HashMap<SocketAddr, GrPeerState>` (new field).

#### GR Data Flow: Helper Role

The helper role is the simpler role to implement first (peer restarts, we help):

```
Normal:  PeerDown → adj_rib_in.remove_peer() → loc_rib rebuild → withdrawals sent
With GR: PeerDown → mark routes stale in adj_rib_in → start restart timer
                  → loc_rib NOT rebuilt yet (stale routes stay)
         Timer expires without reconnect → remove stale routes → loc_rib rebuild
         Peer reconnects before timer → receive UPDATEs → EoR received
                                     → remove remaining stale routes → loc_rib rebuild
```

This requires `RibManager::handle_peer_down()` to branch on whether the peer is GR-capable. The branch decision requires `RibManager` to know if the peer had a GR capability in its OPEN — passed via an extended `RibCommand::PeerDown { peer, is_gr_capable: bool, restart_time_secs: u16 }`.

The `Route` struct does not need a `stale` flag. Instead, `AdjRibIn` gets a separate `stale_peers: HashSet<SocketAddr>` that marks which peer's entire Adj-RIB-In is stale. Routes from stale peers participate in best-path selection (they stay in Loc-RIB) but are marked for deferred cleanup.

RFC 4724 §4.2 states: stale routes MUST be retained, but the restarting peer's routes should not be used to forward traffic if possible. For the helper role, the simplest correct implementation is to retain stale routes in Loc-RIB and in FIB unchanged — the routes remain valid because the restarting router claims forwarding state is preserved.

#### GR Data Flow: Restarting Speaker Role

The restarting speaker role requires:
1. Setting the R bit in the GR capability on the next OPEN after restart
2. Deferring best-path selection until EoR is received from all GR-capable peers (or Selection_Deferral_Timer expires)
3. Sending EoR after finishing initial UPDATE flood

The Selection_Deferral_Timer lives in `RibManager`. After a full restart, the router must detect it is "restarting" — signaled by a config flag or by the R bit in the GR capability on reconnect.

For v2.0 scope, implement helper first; the restarting speaker role is a second phase within v2.0.

#### End-of-RIB Handling

End-of-RIB is already sent (as empty `ParsedUpdate`) in the existing code. What is missing:

1. Detection of received EoR from peer: `parse_update()` must distinguish EoR (UPDATE with no withdrawn NLRI, no announced NLRI, and empty or absent path attributes) from a regular UPDATE with no routes
2. `session.rs` must forward the EoR signal to `RibManager` via a new `RibCommand::EorReceived { peer, afi, safi }`
3. `RibManager` must handle `EorReceived` by clearing stale marks for that peer and triggering Loc-RIB rebuild

Currently, EoR falls through `parse_update` as an empty `ParsedUpdate` with zero NLRI and zero withdrawals. Adding detection requires checking for this specific combination and emitting a distinct signal.

#### Restart Timer: Select! Branch in RibManager

The restart timer for stale route expiry is structurally identical to the MRAI timer already in `RibManager::run()`. The select! loop already has a pattern for sleeping until the next timer deadline:

```rust
// Existing MRAI pattern in RibManager::run()
let sleep_fut = match self.next_mrai_deadline() {
    Some(deadline) => tokio::time::sleep_until(deadline),
    None => tokio::time::sleep(Duration::from_secs(3600)),
};
```

The GR restart timer follows the same pattern: a `next_gr_deadline()` helper that returns the earliest stale peer expiry, and a `check_gr_timers()` function that removes stale routes for expired peers and triggers Loc-RIB rebuild. The select! branch combines both:

```rust
let next_wake = [next_mrai_deadline(), next_gr_deadline()]
    .into_iter()
    .flatten()
    .min()
    .unwrap_or(now + Duration::from_secs(3600));
let sleep_fut = tokio::time::sleep_until(next_wake);
```

#### PeerInfo: GR Capability Propagation

`PeerInfo` (in `rib/types.rs`) currently carries:
```rust
pub peer_is_4byte: bool,
pub peer_supports_route_refresh: bool,
```

Add:
```rust
pub peer_supports_gr: bool,
pub peer_gr_restart_time: u16,   // seconds; 0 if GR not supported
```

`session.rs` populates these from the peer OPEN's capabilities when firing `ReportSessionEstablished`. `PeerManager` reads them when sending `RibCommand::PeerUp`. This is the same path that already exists for route refresh capability.

#### Component Changes for Graceful Restart

| Component | Change Type | What Changes |
|-----------|-------------|--------------|
| `bgp/capabilities.rs` | Modified | Add `GracefulRestart` variant; parse code 64; encode |
| `bgp/fsm.rs` | Modified | `build_open()` includes GR capability when config enables it |
| `bgp/update.rs` | Modified | `parse_update()` detects EoR and distinguishes from empty UPDATE |
| `session.rs` | Modified | `SessionState` tracks peer GR capability; `ReportSessionEstablished` includes GR fields; forwards EoR signal |
| `rib/types.rs` | Modified | `PeerInfo` gains `peer_supports_gr`, `peer_gr_restart_time` |
| `rib/manager.rs` | Modified | `GrPeerState` tracking; `handle_peer_down` branches on GR; restart timer in select! loop; `EorReceived` handler |
| `rib/adj_rib_in.rs` | Modified | `stale_peers: HashSet<SocketAddr>`; `mark_stale(peer)`, `clear_stale(peer)`, `is_stale(peer)` |
| `config/types.rs` | Modified | `PeerConfig` gains `graceful_restart: bool`, `restart_time_secs: u16` |
| `src/gr.rs` | New (optional) | `GrPeerState` struct; timer helpers — can also live inline in `rib/manager.rs` |

---

## Recommended Project Structure (post-v2.0)

```
src/
├── auth.rs              # NEW: TcpAuthConfig, apply_md5(), apply_ao()
├── gr.rs                # NEW (optional): GrPeerState, timer helpers
├── bgp/
│   ├── capabilities.rs  # MODIFIED: add GR capability code 64
│   ├── codec.rs         # unchanged
│   ├── fsm.rs           # MODIFIED: GR capability in build_open()
│   ├── messages.rs      # unchanged
│   ├── update.rs        # MODIFIED: EoR detection
│   └── attributes.rs    # unchanged
├── config/
│   └── types.rs         # MODIFIED: TcpAuthConfig, GR fields in PeerConfig
├── rib/
│   ├── adj_rib_in.rs    # MODIFIED: stale_peers tracking
│   ├── adj_rib_out.rs   # unchanged
│   ├── loc_rib.rs       # unchanged
│   ├── manager.rs       # MODIFIED: GR timer, EorReceived, stale-aware PeerDown
│   └── types.rs         # MODIFIED: GR fields in PeerInfo
├── fib/                 # unchanged
├── management/          # unchanged
├── peer_manager.rs      # MODIFIED: socket2 for listener, apply_tcp_auth
├── session.rs           # MODIFIED: GR capability propagation, EoR forwarding
└── router.rs            # unchanged (may add GR state to peer_states later)
```

---

## Architectural Patterns

### Pattern 1: Socket Auth Applied at TCP Layer, Transparent to BGP

**What:** TCP-MD5/AO keys are set on the socket before the TCP handshake completes. The BGP FSM and codec see a plain authenticated stream with no knowledge of auth.

**When to use:** This is the only correct approach for TCP-MD5. The kernel enforces the signature check at the TCP layer; no BGP-layer handling is possible or required.

**Trade-offs:** The peer_manager.rs TCP setup code becomes more complex (requires raw socket manipulation), but the rest of the stack is untouched. Testing requires either root access for setsockopt or mocking the socket setup path.

### Pattern 2: GR State as RibManager Concern, Not FSM Concern

**What:** The FSM remains a pure RFC 4271 session state machine. GR behavior (stale route retention, restart timer, EoR handling) is owned entirely by `RibManager`. The FSM only advertises the GR capability in OPEN — it does not change state transitions.

**When to use:** This is the correct separation because GR affects route retention policy, not connection state. The FSM going to Idle on peer drop is correct behavior; what changes is what `RibManager` does with routes when it receives `PeerDown`.

**Trade-offs:** `RibManager` becomes more complex. However, the alternative — making the FSM GR-aware — would couple protocol mechanics with routing policy in ways that are hard to test. The existing MRAI timer pattern in `RibManager` proves this approach is workable.

### Pattern 3: Capability Negotiation via PeerInfo Propagation

**What:** Capabilities negotiated in OPEN (GR restart time, 4-byte ASN, route refresh) flow from `session.rs` to `PeerManager` to `RibManager::PeerUp` via the `PeerInfo` struct. The RIB pipeline then uses these capabilities to gate behavior.

**When to use:** Whenever a capability negotiated at session setup needs to influence RIB behavior. GR capability follows the same path as route refresh capability already does.

**Trade-offs:** `PeerInfo` grows with each new capability. This is acceptable given the bounded set of BGP capabilities.

---

## Data Flow

### GR Helper: Peer Down and Stale Route Retention

```
session.rs: TCP connection drops
    FSM: TcpConnectionFails → Idle → Action::ReportSessionDown
        ↓
session.rs: PeerEvent::SessionDown sent to PeerManager
    ↓
peer_manager.rs: forwards to Router coordinator
    ↓
router.rs: sends RibCommand::PeerDown { peer, is_gr_capable, restart_time }
    ↓
rib/manager.rs: handle_peer_down()
    ├── [GR enabled for peer]
    │   → adj_rib_in.mark_stale(peer)
    │   → gr_state.insert(peer, GrPeerState { stale_deadline: now + restart_time, ... })
    │   → loc_rib UNCHANGED (stale routes stay in selection + FIB)
    │   → no withdrawals sent to other peers
    └── [GR not enabled] → current behavior (remove routes, rebuild, send withdrawals)
```

### GR Helper: Peer Reconnects, EoR Received

```
session.rs: peer reconnects, sends UPDATEs
    parse_update() detects EoR (empty UPDATE for IPv4 unicast)
    → RibCommand::EorReceived { peer, afi: 1, safi: 1 }
    ↓
rib/manager.rs: handle_eor_received()
    → adj_rib_in.clear_stale(peer)
    → gr_state.remove(peer)          // cancel restart timer
    → rebuild loc_rib for affected prefixes
    → send_outbound_updates()
```

### GR Helper: Restart Timer Expires

```
rib/manager.rs: select! timer branch fires
    check_gr_timers()
    → for each peer where stale_deadline < now:
        adj_rib_in.remove_peer(peer)   // remove stale routes
        rebuild loc_rib
        send withdrawals to other peers
```

### TCP Auth: Outgoing Connection Setup

```
peer_manager.rs: spawn_peer() outgoing retry loop
    TcpSocket::new_v4()
    socket.bind(local_addr)   // if configured
    [auth configured]:
        TCP_MD5: setsockopt(fd, IPPROTO_TCP, TCP_MD5SIG_EXT, &tcp_md5sig_struct)
        TCP_AO:  setsockopt(fd, IPPROTO_TCP, TCP_AO_ADD_KEY, &tcp_ao_add_struct)
    socket.connect(addr)
    TcpStream from socket → peer_session_task(stream, ...)
```

---

## Integration Points

### Modified Boundaries

| Boundary | Current | After v2.0 |
|----------|---------|------------|
| `router.rs` → `RibManager` | `RibCommand::PeerDown { peer }` | `RibCommand::PeerDown { peer, is_gr_capable, restart_time_secs }` |
| `session.rs` → `RibManager` | no EoR signal | `RibCommand::EorReceived { peer, afi, safi }` |
| `PeerManager` → TCP socket | `TcpSocket::connect()` simple path | `socket2::Socket` + `apply_tcp_auth()` before connect/accept |
| `bgp/capabilities.rs` codes | 1, 2, 65 | + 64 (GracefulRestart) |
| `PeerInfo` fields | `peer_is_4byte`, `peer_supports_route_refresh` | + `peer_supports_gr`, `peer_gr_restart_time` |

### New Internal Boundaries

| Boundary | Communication | Notes |
|----------|---------------|-------|
| `auth.rs` ↔ `peer_manager.rs` | direct function call | applied before TCP connect/accept |
| `rib/adj_rib_in.rs` stale tracking | method calls from `rib/manager.rs` | `mark_stale()`, `clear_stale()`, `is_stale()` |
| `RibManager` GR timers | inline or `gr.rs` module | parallel to existing MRAI timer pattern |

---

## Build Order (Dependency-Aware)

Dependencies flow upward: capabilities → session → RibManager. This dictates the order.

### Step 1: Config + Auth Module (no dependencies on other changes)

Extend `PeerConfig` with `tcp_auth` and GR config fields. Create `src/auth.rs`. Modify `peer_manager.rs` TCP setup to use `socket2`. No other components change yet. This can be built and tested in isolation.

**Dependency:** none. Can start immediately.

### Step 2: Capabilities Negotiation (depends on Step 1 for config)

Add GR capability code 64 to `bgp/capabilities.rs`. Modify `bgp/fsm.rs` `build_open()` to include GR capability from config. Capability roundtrip tests are straightforward at this layer.

**Dependency:** Step 1 (config fields needed to gate GR capability advertisement).

### Step 3: PeerInfo + Session GR Propagation (depends on Step 2)

Add GR fields to `PeerInfo`. Modify `session.rs` to extract GR capability from peer OPEN and populate `PeerInfo`. Modify `PeerManager::handle_peer_event()` to include GR info in `RibCommand::PeerUp`. At this point, RibManager receives GR capability info but ignores it.

**Dependency:** Step 2 (GR capability must be parsed before propagation).

### Step 4: EoR Detection (can proceed in parallel with Step 3)

Modify `bgp/update.rs` `parse_update()` to detect EoR. Add `RibCommand::EorReceived`. Wire `session.rs` to send it. RibManager receives it but stubs the handler.

**Dependency:** Step 2 only (parse_update is independent of PeerInfo changes).

### Step 5: RibManager GR Helper Logic (depends on Steps 3 and 4)

Add `GrPeerState` tracking to `RibManager`. Modify `handle_peer_down()` to branch on GR. Implement `handle_eor_received()`. Add restart timer to the select! loop. Modify `AdjRibIn` to support stale peer marking. This is the most complex step and requires comprehensive unit tests before Containerlab validation.

**Dependency:** Steps 3 and 4 both must be complete.

### Step 6: Containerlab Validation

Test GR helper role with FRR as the restarting speaker. Use FRR's `clear bgp * graceful` to simulate restart. Verify stale routes survive session drop and are cleaned up after EoR. Test TCP-MD5 with FRR's `neighbor X password Y` config.

**Dependency:** Step 5.

---

## Anti-Patterns

### Anti-Pattern 1: Setting TCP Auth After TcpStream::connect()

**What people do:** Call `TcpStream::connect()` then try to apply MD5/AO via socket options on the resulting stream.
**Why it's wrong:** The TCP handshake has already completed without authentication. The kernel requires the key to be set before `connect()` is called. Post-handshake setsockopt is silently ignored for MD5 and rejected for AO.
**Do this instead:** Use `socket2::Socket`, apply the auth option on the raw socket, then call `connect()`, then convert to `TcpStream` via `socket.into()`.

### Anti-Pattern 2: Making the FSM GR-Aware

**What people do:** Add GR state tracking to `bgp/fsm.rs` so the FSM knows to "hold routes" during restart.
**Why it's wrong:** The FSM correctly transitions to Idle on connection loss. GR is a routing policy decision (which routes to retain) made by the RIB layer, not a connection state machine decision. Coupling them makes both harder to test.
**Do this instead:** Let the FSM fire `ReportSessionDown` as usual. Have `RibManager` decide what to do with routes based on GR capability previously negotiated.

### Anti-Pattern 3: Advertising GR Capability Without Implementing Stale Route Retention

**What people do:** Add the GR capability to OPEN advertisements before implementing the helper role in RibManager.
**Why it's wrong:** This was explicitly deferred in v1.1 (PROJECT.md key decision: "Advertising without full EoR causes 120s+ stale route retention"). FRR will retain the router's routes for the advertised restart time and not send withdrawals. If the helper role is not implemented, phantom routes accumulate in FRR's RIB for the full restart time (up to 120s) on every session drop.
**Do this instead:** Implement GR capability advertisement and stale route retention together, in the same code change. Do not enable the GR capability bit in OPEN until `handle_peer_down` correctly implements the stale-route-retention path.

### Anti-Pattern 4: Storing Stale Flag on Route

**What people do:** Add `stale: bool` to the `Route` struct in `rib/types.rs`.
**Why it's wrong:** Staleness is a property of which peer's entire Adj-RIB-In is in restart mode, not of individual routes. Marking individual routes creates correctness problems when new UPDATEs arrive during restart (some routes from the same peer become fresh while others remain stale, and the clearing logic becomes per-route rather than per-peer).
**Do this instead:** Track `stale_peers: HashSet<SocketAddr>` in `AdjRibIn`. A route from a peer in `stale_peers` is stale; routes from peers not in the set are fresh. When EoR is received, remove the peer from `stale_peers` and all its routes become fresh simultaneously.

---

## Scaling Considerations

This is a single-instance router; user-count scaling is not applicable. The relevant concern is correctness under full table load (800K+ routes):

| Concern | Current behavior | With GR |
|---------|-----------------|---------|
| PeerDown removes 800K routes | O(n) deletions from adj_rib_in, loc_rib rebuild, withdrawals to all peers | With GR: no removal, no rebuild, no withdrawals — actually faster on session drop |
| Restart timer expiry | N/A | Worst case: 800K route deletions on timer expiry — same cost as current PeerDown, deferred |
| EoR processing | N/A | O(n) scan to clear stale marks; same complexity as current PeerDown |

No scalability concerns for the target deployment (ISP topology lab scale, 2-3 peers).

---

## Sources

- RFC 4724 GR wire format, timer semantics, helper/restarting roles: [https://www.rfc-editor.org/rfc/rfc4724.html](https://www.rfc-editor.org/rfc/rfc4724.html) — HIGH confidence, authoritative
- Linux kernel TCP-AO documentation: [https://docs.kernel.org/networking/tcp_ao.html](https://docs.kernel.org/networking/tcp_ao.html) — HIGH confidence
- Linux tcp.h headers verified at `/usr/include/linux/tcp.h` on kernel 6.8.0-100-generic: `TCP_MD5SIG` (14), `TCP_MD5SIG_EXT` (32), `TCP_AO_ADD_KEY` (38) present — HIGH confidence, on-system verification
- PROJECT.md key decision log: rationale for deferring GR capability advertisement until fully implemented — HIGH confidence, on-disk
- All integration points verified directly against source files in `src/` — HIGH confidence

---

*Architecture research for: OpenRouter v2.0 Graceful Restart + TCP Session Authentication*
*Researched: 2026-03-20*
