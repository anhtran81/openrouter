# Phase 14: GR Capability, Helper Role, and Enhanced Route Refresh - Context

**Gathered:** 2026-03-21
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase implements Graceful Restart helper role (RFC 4724) and Enhanced Route Refresh capability (code 70). OpenRouter will advertise GR capability (code 64) and Enhanced Route Refresh (code 70) atomically, retain stale routes during peer restart with configurable stalepath timer, detect End-of-RIB to clear stale marking, and validate GR capability on peer reconnect. Tested against both FRR and BIRD through restart cycles.

</domain>

<decisions>
## Implementation Decisions

### GR Capability Encoding
- New `Capability::GracefulRestart { restart_time: u16, restart_state: bool, afis: Vec<(u16, u8, bool)> }` variant in capabilities.rs
- New `Capability::EnhancedRouteRefresh` variant (zero-length capability, code 70)
- Always advertise code 64 and code 70 together in the same OPEN — per project decision about FRR bug #16126 (code 70 without code 64 breaks)
- GR restart_time default: 120 seconds (RFC 4724 common default, matches FRR)

### Stale Route Retention Architecture
- `is_stale: bool` flag on each route in Adj-RIB-In — minimal change to existing RIB structure
- Per-peer `tokio::time::Sleep` stalepath timer in PeerManager, configured via TOML `stalepath_time` field
- Stalepath timer default: 360 seconds (RFC 4724 recommendation)
- Stale marking triggered only for peers whose OPEN included GR capability code 64

### EoR Detection and Helper State Machine
- End-of-RIB detected as empty UPDATE (withdrawn_len=0, path_attr_len=0, no NLRI) per RFC 4724 §2 — reuses existing pattern from RIB manager
- New `GrState` enum per peer in peer_manager: `NotCapable`, `Normal`, `StaleRetention`, `Converged`
- On EoR receipt: clear stale flag on all routes from that peer, cancel stalepath timer, resume normal operation
- On reconnect: validate AFI/SAFI in reconnecting peer's OPEN matches previous session (GR-07)

### Testing Strategy
- Simulate peer restart by killing FRR BGP process (`docker exec ... pkill bgpd`), wait for reconnect
- Short stalepath timer (10s) in test config — verify routes retained during window and flushed after expiry
- New `topology-gr.clab.yml` (separate from existing and auth topologies)
- BIRD GR validation through restart cycle included (success criterion #5)

### Claude's Discretion
No items deferred to Claude's discretion — all questions answered directly.

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `Capability` enum in `src/bgp/capabilities.rs` — parse_capabilities already handles code 64 (silently ignored), encode_capabilities builds OPEN params
- End-of-RIB empty UPDATE already constructed in `src/rib/manager.rs` (Route Refresh flow, line ~604)
- `PeerManager` in `src/peer_manager.rs` — per-peer session tracking, collision resolution
- `Fsm` in `src/bgp/fsm.rs` — state machine for BGP session lifecycle
- `PeerEvent::SessionDown` — already signals when TCP drops

### Established Patterns
- Capabilities: enum variant + parse arm in parse_capabilities + encode arm in encode_capabilities
- Per-peer state: `SessionHandle` struct in peer_manager
- Timers: `tokio::time::Sleep` for hold timer, `tokio::time::Interval` for keepalive
- RIB: per-peer Adj-RIB-In stored in `rib/manager.rs`, routes keyed by (prefix, peer)

### Integration Points
- `capabilities.rs` — add GracefulRestart + EnhancedRouteRefresh variants
- `peer_manager.rs` — add GrState per peer, stalepath timer, EoR handling
- `session.rs` — detect EoR (empty UPDATE) and signal to peer_manager
- `rib/manager.rs` — stale marking on routes, flush on timer expiry
- `rib/types.rs` — add is_stale field to route entries
- `config/types.rs` — add stalepath_time and restart_time to PeerConfig/RouterConfig

</code_context>

<specifics>
## Specific Ideas

- FRR bug #20995: routes removed on first GR failure — document in test plan; validate on second session drop; cross-validate with BIRD
- Code 70 (Enhanced Route Refresh) must be advertised alongside code 64 — FRR bug #16126 breaks code 70 without code 64 in same OPEN

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
