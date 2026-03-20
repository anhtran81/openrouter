# Architecture Research

**Domain:** BGP Router — production readiness features (v1.1)
**Researched:** 2026-03-20
**Confidence:** HIGH (based on direct source code analysis of the existing codebase)

---

## Context: This Is a Subsequent Milestone

This document covers **how v1.1 features integrate with the existing v1.0 architecture**, not the architecture from scratch. All analysis is grounded in the actual source tree. Feature additions must fit the existing Tokio actor model without architectural rewrites.

---

## Existing Architecture (v1.0 Baseline)

### System Overview

```
+------------------------------------------------------------------+
|                        Management Layer                           |
|  management/server.rs — gRPC server (tonic)                      |
|  Sends: RibCommand::GetLocRib, RibCommand::SoftReconfig          |
+---------------------+--------------------------------------------+
                      | mpsc (rib_tx)
+---------------------v--------------------------------------------+
|                     Coordination Layer                            |
|  router.rs — wires all actors together, owns config              |
|  peer_manager.rs — spawns/restarts peer session tasks            |
+-----+------------------------------------------+-----------------+
      | mpsc (peer_tx/PeerEvent)                  | mpsc (rib_tx/RibCommand)
+-----v------------------+               +--------v----------------+
|   BGP Session Layer    |               |      RIB Layer          |
|  session.rs            |               |  rib/manager.rs         |
|  (one task per peer)   |               |  adj_rib_in.rs          |
|  bgp/fsm.rs (pure)     |               |  loc_rib.rs             |
|  bgp/codec.rs          |               |  adj_rib_out.rs         |
|  bgp/messages.rs       |               |  decision/select.rs     |
|  bgp/update.rs         |               |  policy/engine.rs       |
|  bgp/attributes.rs     |               +--------+----------------+
|  bgp/capabilities.rs   |                        | mpsc (fib_tx/FibCommand)
+------------------------+               +--------v----------------+
                                         |      FIB Layer          |
                                         |  fib/task.rs            |
                                         |  fib/netlink.rs         |
                                         +-------------------------+
```

### Component Responsibilities

| Component | Module | Responsibility | Communication |
|-----------|--------|---------------|---------------|
| FSM | `bgp/fsm.rs` | Pure state machine — no I/O, returns `Vec<Action>` | Called by `session.rs` |
| Session task | `session.rs` | Drives FSM, owns TCP framing, forwards UPDATEs to RIB | `PeerEvent` to `router.rs`; `RibCommand` to `RibManager` |
| Codec | `bgp/codec.rs` | Framed BGP message boundary detection (marker + length) | Used by `session.rs` via `tokio_util::codec::Framed` |
| Message types | `bgp/messages.rs` | OPEN/UPDATE/KEEPALIVE/NOTIFICATION encode+decode | Used by FSM and session |
| UPDATE parser | `bgp/update.rs` | TLV path attribute parse + encode; RFC 7606 error classification | Called in `session.rs` UPDATE handler |
| Attributes | `bgp/attributes.rs` | `PathAttribute` enum, `AttrFlags` bitflags, `UpdateParseError` | Shared across bgp + rib modules |
| Capabilities | `bgp/capabilities.rs` | OPEN optional-parameter encode/decode | Used by `messages.rs` and `fsm.rs` |
| RIB Manager | `rib/manager.rs` | Processes `RibCommand` messages, drives decision process, propagates to peers and FIB | Actor task; `mpsc::Receiver<RibCommand>` |
| Adj-RIB-In | `rib/adj_rib_in.rs` | Per-peer store of received routes (pre-policy) | Owned by `RibManager` |
| Loc-RIB | `rib/loc_rib.rs` | Best-path routes after decision process | Owned by `RibManager` |
| Adj-RIB-Out | `rib/adj_rib_out.rs` | Per-peer advertised routes (post-policy) | Owned by `RibManager` |
| Decision | `decision/select.rs` | 9-step BGP path selection (pure function) | Called by `RibManager` |
| Policy | `policy/engine.rs` | Prefix list + route map evaluation | Called by `RibManager` |
| FIB task | `fib/task.rs` | Receives `FibCommand`, batches netlink calls | Actor task |
| Netlink | `fib/netlink.rs` | Actual rtnetlink route install/remove | Called by FIB task |
| Config | `config/types.rs` | `RouterConfig` + `PeerConfig` + policy config deserialization | Shared across all modules |
| Management | `management/server.rs` | gRPC server for get/edit config, get-rib | Actor task |

### Key Invariants (Must Not Break)

- **FSM is pure**: `bgp/fsm.rs` has no I/O, no tokio, no channels — only `handle(Event) -> Vec<Action>`. New features cannot put I/O into the FSM.
- **Session task is the only BGP I/O actor**: All TCP reads/writes go through `Framed<TcpStream, BgpCodec>` in `session.rs`. No other module touches the TCP stream.
- **RibManager is single-threaded**: All RIB state is owned by one task. Concurrent access does not exist. This is intentional and must be preserved.
- **Channel types are stable contracts**: `RibCommand`, `PeerCommand`, `PeerEvent`, `FibCommand` are the inter-actor protocol. Adding variants is backward-compatible; removing or renaming is not.

---

## Feature Integration Analysis

### Feature 1: Additional Path Attributes (Extended Communities, Large Communities)

**What needs changing:**

| Change | Where | Scope |
|--------|-------|-------|
| Add `ExtendedCommunity(Vec<u64>)` and `LargeCommunity(Vec<[u32;3]>)` variants to `PathAttribute` enum | `bgp/attributes.rs` | Additive — existing arms unaffected |
| Add type code constants (`EXTENDED_COMMUNITY = 16`, `LARGE_COMMUNITY = 32`) | `bgp/attributes.rs` | Additive |
| Add `parse_extended_community()` and `parse_large_community()` functions | `bgp/update.rs` | Additive — plugs into existing match arm |
| Add encode arms for the new variants | `bgp/update.rs` `encode_attribute()` | Additive match arms |
| Add match/set clauses for extended communities in policy | `config/types.rs` + `policy/engine.rs` | Additive enum variants |
| Add community filtering to policy engine | `policy/engine.rs` | Additive match clauses |

**No changes needed in**: `session.rs`, `fsm.rs`, `rib/manager.rs`, `fib/`, `management/`

**Key constraint**: The existing `Unknown { flags, type_code, value }` variant already handles unknown optional-transitive attributes by preserving them. Extended communities currently fall through to this arm. The migration path is: add the new variant, move the existing Unknown forwarding logic, add tests.

**Data flow**: Unchanged. `parse_update()` already returns `Vec<PathAttribute>` which flows through `RibCommand::UpdateReceived` -> `RibManager` -> `AdjRibIn` -> decision process. The new attribute variants ride the same path.

---

### Feature 2: Capability Negotiation Improvements

**Current state**: `capabilities.rs` parses codes 1 (MP-BGP), 2 (RouteRefresh), 65 (4-byte ASN). Unknown codes are silently discarded. The FSM's `build_open()` always advertises all three capabilities regardless of configuration.

**What needs changing for v1.1:**

| Change | Where | Scope |
|--------|-------|-------|
| Store negotiated capabilities on session establishment | `session.rs` via `SessionState` struct | Add `negotiated_caps: Vec<Capability>` field |
| Pass negotiated capabilities in `ReportSessionEstablished` action | `bgp/fsm.rs` `Action` enum | Additive field on existing variant |
| Make capability advertisement configurable per-peer | `config/types.rs` `PeerConfig` | Add optional `capabilities` field |
| Track whether peer negotiated RouteRefresh | `session.rs` `SessionState` | Boolean flag, set from peer's OPEN |
| Track whether peer negotiated 4-byte ASN | `session.rs` `SessionState` | Boolean flag; already effectively assumed true |

**No new module needed.** Capability state belongs in `SessionState` in `session.rs` — it is session-scoped, not router-scoped. The `RibManager` does not need to know about capabilities; capability-driven behavior (e.g., do not send RouteRefresh if not negotiated) is enforced in the session layer.

**Data flow change**: `Action::ReportSessionEstablished` currently carries `negotiated_hold_time` and `peer_open`. Adding `negotiated_caps: Vec<Capability>` is backward-compatible. `PeerManager` and `RibManager` receive this event; they can ignore the new field until they need it.

---

### Feature 3: Route Refresh (RFC 2918)

**What it is**: A new BGP message type (code 5) that asks a peer to re-send its entire Adj-RIB-Out. Used instead of session teardown to update policy without downtime. The peer replies by sending all currently active routes, then an End-of-RIB marker (empty UPDATE).

**New component required: `BgpMessage::RouteRefresh`**

The current `BgpMessage` enum in `messages.rs` has four variants. Route Refresh requires a fifth:

```rust
// In bgp/messages.rs
pub const MSG_TYPE_ROUTE_REFRESH: u8 = 5;

// New variant in BgpMessage enum
RouteRefresh { afi: u16, safi: u8 },
```

**Integration points:**

| Change | Where | Why |
|--------|-------|-----|
| Add `MSG_TYPE_ROUTE_REFRESH = 5` constant | `bgp/messages.rs` | Wire protocol |
| Add `BgpMessage::RouteRefresh { afi, safi }` variant | `bgp/messages.rs` | New message type |
| Add encode/decode for RouteRefresh (3-byte payload: AFI hi, AFI lo, SAFI) | `bgp/messages.rs` | Wire protocol |
| Add `Event::RouteRefreshMsg` to FSM event set | `bgp/fsm.rs` | FSM must handle this event in Established state |
| Handle `RouteRefreshMsg` in Established state: stay Established, reset hold timer, return RequestRouteRefresh action | `bgp/fsm.rs` | RFC 2918 section 3 |
| Add `Action::RequestRouteRefresh { peer: SocketAddr }` | `bgp/fsm.rs` | Session task needs to trigger RIB resend |
| Route-refresh message dispatch in session select! loop | `session.rs` | Parse RouteRefresh, fire FSM event, execute Action |
| `RibCommand::RouteRefreshRequested { peer }` | `rib/manager.rs` | RIB Manager re-sends full Adj-RIB-Out to that peer |
| Check `peer_negotiated_route_refresh` before sending RouteRefresh | `session.rs` `SessionState` | RFC 2918: only send if capability was negotiated |

**End-of-RIB marker**: An empty UPDATE (withdrawn_len=0, attr_len=0, no NLRI) signals EOR after a route refresh. The UPDATE parser already handles this without error. The `RibManager` must send this marker after re-advertising all routes.

**Build dependency**: Requires capability tracking (Feature 2) to be in place first, because sending RouteRefresh to a peer that did not negotiate the capability is an error.

---

### Feature 4: Graceful Restart (RFC 4724)

**Status per PROJECT.md / REQUIREMENTS.md**: Explicitly out of scope. The REQUIREMENTS.md `Out of Scope` table documents the reasoning: "Documented interop issues, harmful in BFD scenarios, not needed for learning." This feature should not be implemented.

**Note for capability handling**: The Graceful Restart capability (code 64) is currently silently ignored in `capabilities.rs` (the existing test at line 108-118 explicitly validates this). This behavior is correct and must be preserved.

---

## Revised System Overview (v1.1)

```
+------------------------------------------------------------------+
|                        Management Layer                           |
|  management/server.rs (unchanged)                                |
+---------------------+--------------------------------------------+
                      |
+---------------------v--------------------------------------------+
|                     Coordination Layer                            |
|  router.rs, peer_manager.rs (unchanged)                          |
+-----+------------------------------------------+-----------------+
      |                                           |
+-----v------------------+               +--------v----------------+
|   BGP Session Layer    |               |      RIB Layer          |
|  session.rs            |               |  rib/manager.rs         |
|    + negotiated_caps   |               |    + RouteRefresh resend|
|  bgp/fsm.rs            |               |    + EOR marker send    |
|    + RouteRefreshMsg   |               +-------------------------+
|    event + action      |
|  bgp/messages.rs       |
|    + RouteRefresh msg  |
|  bgp/update.rs         |
|    + ExtCommunity      |
|    + LargeCommunity    |
|  bgp/attributes.rs     |
|    + new PathAttribute |
|      variants          |
|  bgp/capabilities.rs   |
|    (unchanged)         |
+------------------------+
```

---

## Recommended Project Structure (v1.1 additions)

```
src/
├── bgp/
│   ├── attributes.rs     # ADD: ExtendedCommunity, LargeCommunity variants + type codes
│   ├── capabilities.rs   # UNCHANGED (already correct)
│   ├── codec.rs          # UNCHANGED
│   ├── fsm.rs            # MODIFY: RouteRefreshMsg event, RequestRouteRefresh action
│   ├── messages.rs       # MODIFY: BgpMessage::RouteRefresh variant + encode/decode
│   ├── mod.rs            # UNCHANGED
│   └── update.rs         # MODIFY: parse/encode extended + large community attrs
├── config/
│   └── types.rs          # MODIFY: optional PeerConfig capability config field
├── rib/
│   └── manager.rs        # MODIFY: handle RouteRefreshRequested, send EOR marker
├── session.rs            # MODIFY: SessionState + RouteRefresh dispatch in select! loop
└── policy/
    └── engine.rs         # MODIFY: extended community match/set support
```

No new source files are required for v1.1.

---

## Data Flow Changes

### Extended Communities Flow

```
TCP stream
  -> session.rs: parse_update() called on UPDATE payload
  -> bgp/update.rs: parse_extended_community() matches type code 16
  -> PathAttribute::ExtendedCommunity(Vec<u64>) added to attributes vec
  -> RibCommand::UpdateReceived { update: ParsedUpdate { attributes } }
  -> RibManager -> AdjRibIn -> decision process -> policy engine
  -> AdjRibOut -> encode_update() -> BgpMessage::Update -> TCP stream
```

Same flow as existing Community attribute. No new channels or actors needed.

### Route Refresh Flow (inbound: peer requests refresh)

```
TCP stream (peer sends ROUTE-REFRESH message type 5)
  -> session.rs Framed: decodes to BgpMessage::RouteRefresh { afi, safi }
  -> fsm.handle(Event::RouteRefreshMsg) returns Action::RequestRouteRefresh { peer }
  -> execute_actions: rib_tx.send(RibCommand::RouteRefreshRequested { peer })
  -> RibManager: iterates current AdjRibOut[peer] entries
  -> RibManager: sends each route via PeerCommand::SendUpdate to session task
  -> RibManager: sends empty UPDATE (End-of-RIB marker) as final PeerCommand::SendUpdate
```

### Route Refresh Flow (outbound: we trigger a refresh)

```
Policy change or soft-reconfig event
  -> session.rs: framed.send(BgpMessage::RouteRefresh { afi: 1, safi: 1 })
     (only if session_state.peer_supports_route_refresh == true)
  -> peer responds with full route dump followed by EOR
  -> session.rs processes each UPDATE through normal parse_update() path
```

### Capability Negotiation Flow (enhanced)

```
FSM Established: OpenConfirm + KeepaliveMsg received
  -> Action::ReportSessionEstablished { negotiated_hold_time, peer_open }
  -> session.rs execute_actions:
       session_state.peer_supports_route_refresh =
           peer_open.capabilities.iter().any(|c| matches!(c, Capability::RouteRefresh))
  -> PeerEvent::SessionEstablished { peer_open } forwarded to PeerManager (unchanged)
```

---

## Build Order Considering Dependencies

The dependency graph for v1.1 features is shallow. No feature requires a new actor or new channel type.

### Phase 1: Additional Path Attributes (no dependencies)

**Files touched**: `bgp/attributes.rs`, `bgp/update.rs`, `policy/engine.rs`, `config/types.rs`

Build first because:
- Purely additive to existing types — no API breakage, no risk of breaking existing tests
- Unblocks policy engine improvements for extended community matching
- No dependency on capability tracking or RouteRefresh
- Tests use the existing `parse_update()` / `encode_update()` functions unchanged

**Acceptance**: Round-trip encode/decode tests for ExtendedCommunity and LargeCommunity. Policy engine test matching on extended community value.

### Phase 2: Capability Tracking (prerequisite for RouteRefresh)

**Files touched**: `session.rs` (SessionState), `bgp/fsm.rs` (Action::ReportSessionEstablished)

Build second because:
- RouteRefresh (Phase 3) requires knowing whether the peer negotiated the capability before sending
- Adds `peer_supports_route_refresh: bool` to `SessionState` — a small localized change
- No new message types, no RIB changes, no new channel variants

**Acceptance**: After session establishment, `session_state.peer_supports_route_refresh` correctly reflects what the peer advertised in its OPEN message. Unit test: mock OPEN with RouteRefresh cap -> flag is true; mock OPEN without it -> flag is false.

### Phase 3: Route Refresh Message + Protocol (depends on Phase 2)

**Files touched**: `bgp/messages.rs`, `bgp/fsm.rs`, `session.rs`, `rib/manager.rs`

Build third because:
- Requires capability tracking from Phase 2 to guard the send path
- End-of-RIB is just an empty UPDATE — `encode_update()` with empty fields produces the correct bytes already
- The FSM change is a single new event arm in the Established state match block

**Acceptance**: Session task receives RouteRefresh from FRR -> RibManager re-sends all routes for that peer -> session task sends EOR marker. Verified in Containerlab against FRR.

---

## Architectural Patterns

### Pattern 1: Additive Enum Variants for Wire Types

**What**: Add new `PathAttribute` or `BgpMessage` variants rather than redesigning the type.

**When to use**: Every new attribute or message type in v1.1.

**Trade-offs**: Adding a variant requires updating `match` statements (Rust compiler enforces exhaustiveness). The `Unknown` catch-all in `PathAttribute` means the compiler will not force updates to call sites that forward unknown attributes — this is intentional for optional-transitive forwarding during incremental development.

### Pattern 2: Actor State Extension via SessionState

**What**: Session-scoped state (capabilities, per-peer flags) lives in `SessionState` inside `session.rs`, not in a separate module.

**When to use**: Any information that is specific to one peer's session lifetime.

**Trade-offs**: Keeps session-scoped state co-located with the select! loop that owns it. Avoids threading session data through channels to the RibManager (which should not care about transport-layer capabilities).

### Pattern 3: Pure FSM, Impure Session Task

**What**: The FSM only returns `Vec<Action>`; the session task interprets actions and performs I/O.

**When to use**: Always. This is the core architectural invariant.

**Trade-offs**: New FSM behaviors require both a new `Action` variant in `fsm.rs` AND new handling code in `execute_actions()` in `session.rs`. Two-file touch for every FSM-level change. The benefit is that `fsm.rs` remains unit-testable without any async runtime.

---

## Anti-Patterns

### Anti-Pattern 1: Putting RouteRefresh Re-Advertisement in the FSM

**What people do**: Implement route refresh by having the FSM generate `Action::SendMessage` variants for each route in the RIB.

**Why it's wrong**: The FSM has no knowledge of RIB contents. It cannot enumerate routes. Route re-advertisement is a RIB-layer concern, not a protocol state machine concern.

**Do this instead**: FSM returns `Action::RequestRouteRefresh { peer }`. Session task sends `RibCommand::RouteRefreshRequested { peer }` to RibManager. RibManager handles the re-advertisement loop.

### Anti-Pattern 2: Adding Capability State to RouterConfig

**What people do**: Store negotiated capabilities in `RouterConfig` or `PeerConfig`.

**Why it's wrong**: `RouterConfig` contains static operator configuration, not dynamic session state. Negotiated capabilities change every time a session is established or torn down. Mixing the two makes soft-reconfiguration (which replays `RouterConfig` without session teardown) incorrectly alter per-session state.

**Do this instead**: Store negotiated capabilities in `SessionState` in `session.rs`. `RouterConfig` may contain capability *preferences* (what to advertise in OPEN), but the *negotiated result* belongs to the session layer.

### Anti-Pattern 3: Bypassing Framed for New Message Types

**What people do**: Handle RouteRefresh messages outside the `Framed<TcpStream, BgpCodec>` path, for example by calling `TcpStream::write` directly.

**Why it's wrong**: Bypassing `Framed` breaks the cancel-safety guarantee of the select! loop and can interleave bytes with other messages being sent through `framed.send()`.

**Do this instead**: Add `BgpMessage::RouteRefresh` as a proper variant. The codec's encode/decode handles framing automatically. `framed.send(BgpMessage::RouteRefresh { afi: 1, safi: 1 })` is the correct send path.

### Anti-Pattern 4: Adding Extended Communities as a Parallel Data Path

**What people do**: Create a dedicated channel or a separate `ParsedUpdate` field for extended communities.

**Why it's wrong**: Extended communities are path attributes like any other. They belong in `Vec<PathAttribute>` inside `ParsedUpdate` which already flows through `RibCommand::UpdateReceived`. Adding a parallel path creates two code paths for the same data and doubles the maintenance surface.

**Do this instead**: Add `PathAttribute::ExtendedCommunity` to the existing enum. The existing data flow handles it automatically.

---

## Integration Points

### Internal Boundaries Affected by v1.1

| Boundary | Current State | v1.1 Change |
|----------|--------------|-------------|
| `bgp/update.rs` -> `bgp/attributes.rs` | Parses known attrs, Unknown for rest | Add ExtCommunity + LargeCommunity parse arms; Unknown arm unchanged |
| `session.rs` -> `rib/manager.rs` via `RibCommand` | `UpdateReceived`, `PeerUp`, `PeerDown`, `SoftReconfig`, `GetLocRib` | Add `RouteRefreshRequested { peer: SocketAddr }` variant |
| `bgp/fsm.rs` -> `session.rs` via `Action` | Existing 14 Action variants | Add `RequestRouteRefresh { peer: SocketAddr }` variant |
| `bgp/fsm.rs` Event | 16 Event variants including `UpdateMsg` | Add `RouteRefreshMsg` variant |
| `bgp/messages.rs` `BgpMessage` | 4 variants (Open, Update, Keepalive, Notification) | Add `RouteRefresh { afi: u16, safi: u8 }` variant |
| `session.rs` `SessionState` | `local_as`, `peer_is_ibgp`, `peer_info`, `remote_as` | Add `peer_supports_route_refresh: bool` |

### External Peer Interoperability Notes

| Feature | FRR Behavior | Integration Note |
|---------|-------------|-----------------|
| Extended communities | FRR advertises type 0x00 (two-octet AS specific) and 0x01 (IPv4 address specific) | Parse as `ExtendedCommunity(Vec<u64>)`, forward unchanged; matching on specific type/subtype requires extracting the high byte |
| Large communities | FRR implements RFC 8092; advertises 12-byte values | `LargeCommunity(Vec<[u32; 3]>)` — global_admin (4 bytes) + local_data1 (4 bytes) + local_data2 (4 bytes) |
| Route Refresh | FRR always negotiates RouteRefresh; may send ROUTE-REFRESH message to trigger policy refresh | Must respond with full Adj-RIB-Out re-send + empty UPDATE EOR |
| End-of-RIB | FRR sends empty UPDATE after initial route dump and after route refresh response | Current `parse_update()` already handles empty UPDATE without error |

---

## Confidence Assessment

| Area | Confidence | Basis |
|------|------------|-------|
| Existing module map | HIGH | Direct source code analysis |
| Feature integration points | HIGH | Based on actual types and function signatures in source |
| RouteRefresh message flow | HIGH | RFC 2918 is a simple 3-byte payload; well-documented |
| Extended/large community encoding | HIGH | RFC 4360 and RFC 8092 are unambiguous wire formats |
| Capability tracking placement | HIGH | Pattern already used for `peer_is_ibgp` in `SessionState` |
| Build order dependencies | HIGH | Dependency graph is clear from source analysis |

---

## Sources

- Direct source code analysis: `/home/anh/projects/openrouter/src/` (entire tree, March 2026)
- RFC 2918: Route Refresh Capability for BGP-4
- RFC 4360: BGP Extended Communities Attribute
- RFC 8092: BGP Large Communities Attribute
- RFC 5492: Capabilities Advertisement with BGP-4
- Existing research: `.planning/research/SUMMARY.md`, `.planning/research/FEATURES.md`
- Project context: `.planning/PROJECT.md`, `.planning/REQUIREMENTS.md`

---

*Architecture research for: OpenRouter v1.1 BGP production readiness*
*Researched: 2026-03-20*
