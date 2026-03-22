---
phase: 18-capability-negotiation
plan: "02"
subsystem: bgp
tags: [capability-negotiation, ipv6, mp-bgp, peer-info, rib]

# Dependency graph
requires:
  - phase: 18-01
    provides: PeerConfig.enable_ipv6, FSM advertise_ipv6 flag, MultiprotocolExtensions in OPEN
provides:
  - peer_supports_ipv6_unicast field on PeerInfo (rib/types.rs)
  - peer_supports_ipv6_unicast extraction from peer OPEN in session.rs
  - IPv6 gating guard in send_outbound_updates (manager.rs)
affects: [19-ipv6-rib, 20-ipv6-fib, 21-ipv6-netlink]

# Tech tracking
tech-stack:
  added: []
  patterns: [capability extraction follows same pattern as peer_supports_gr using matches! macro]

key-files:
  created: []
  modified:
    - src/rib/types.rs
    - src/session.rs
    - src/rib/manager.rs
    - src/peer_manager.rs
    - src/bgp/fsm.rs
    - src/bgp/capabilities.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs
    - src/rib/loc_rib.rs
    - src/rib/adj_rib_out.rs
    - src/rib/adj_rib_in.rs
    - src/decision/select.rs

key-decisions:
  - "IPv6 gating guard uses _supports_ipv6 with underscore prefix to avoid dead-code warnings until Phase 19 adds IPv6 RIBs"
  - "Extraction follows exact same pattern as peer_supports_gr — one-liner using matches! on capabilities vec"

patterns-established:
  - "New PeerInfo capability fields: add to struct, extract in ReportSessionEstablished, propagate through PeerInfo construction, fix all call sites"

requirements-completed: [CAP-02]

# Metrics
duration: 8min
completed: 2026-03-22
---

# Phase 18 Plan 02: Capability Negotiation Summary

**peer_supports_ipv6_unicast flows from peer OPEN through SessionState to PeerInfo to RibManager, with CAP-02 gating guard for Phase 19 IPv6 dispatch**

## Performance

- **Duration:** 8 min
- **Started:** 2026-03-22T06:31:00Z
- **Completed:** 2026-03-22T06:39:00Z
- **Tasks:** 1
- **Files modified:** 12

## Accomplishments
- Added `peer_supports_ipv6_unicast: bool` to `PeerInfo` struct in `src/rib/types.rs`
- Added `peer_supports_ipv6_unicast` to `SessionState` with extraction from peer OPEN via `matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 })`
- Propagated flag through `PeerInfo` construction in `session.rs` and `peer_manager.rs`
- Added IPv6 gating guard `_supports_ipv6` in `send_outbound_updates()` for Phase 19 use
- Fixed all 9 PeerInfo construction sites across the codebase
- Added 3 new TDD tests: extraction present, extraction absent, GR two-AFI round-trip

## Task Commits

Each task was committed atomically:

1. **Task 1: Add peer_supports_ipv6_unicast to PeerInfo, SessionState, extraction + gating** - `7614d0f` (feat)

## Files Created/Modified
- `src/rib/types.rs` - Added `peer_supports_ipv6_unicast: bool` field to PeerInfo struct
- `src/session.rs` - Added field to SessionState, extraction in ReportSessionEstablished handler
- `src/rib/manager.rs` - CAP-02 gating guard in send_outbound_updates, fixed make_peer_info helpers
- `src/peer_manager.rs` - Added extraction and field in PeerInfo construction
- `src/bgp/fsm.rs` - Fixed PeerInfo construction, added peer_supports_ipv6_set_from_open and peer_supports_ipv6_absent_from_open tests
- `src/bgp/capabilities.rs` - Added gr_two_afi_tuples_encode_decode test
- `src/policy/mod.rs` - Fixed make_peer_info helper
- `src/policy/route_map.rs` - Fixed make_peer_info helper
- `src/rib/loc_rib.rs` - Fixed inline PeerInfo construction
- `src/rib/adj_rib_out.rs` - Fixed inline PeerInfo construction
- `src/rib/adj_rib_in.rs` - Fixed inline PeerInfo construction
- `src/decision/select.rs` - Fixed make_peer_info helper

## Decisions Made
- IPv6 gating guard uses `_supports_ipv6` (underscore prefix) to avoid dead-code warnings until Phase 19 adds IPv6 RIBs
- Extraction follows exact same one-liner pattern as `peer_supports_gr` for consistency

## Deviations from Plan

None — plan executed exactly as written. The tests initially failed to compile because the `Capability` type wasn't in scope in the `mod tests` block, which was expected RED-phase behavior. Adding `use crate::bgp::capabilities::Capability;` inside each test function resolved it.

## Issues Encountered
- `Capability` type not in scope in `mod tests` block of `src/bgp/fsm.rs` — resolved by adding per-test `use` imports (standard Rust pattern for test modules that import types not in parent scope).

## Next Phase Readiness
- `peer_supports_ipv6_unicast` is now tracked per-peer in `RibManager::peer_capabilities`
- Phase 19 can access the flag via `self.peer_capabilities.get(&peer_addr).map(|pi| pi.peer_supports_ipv6_unicast)` for IPv6 RIB dispatch gating
- All 386 existing tests pass — zero regressions

---
*Phase: 18-capability-negotiation*
*Completed: 2026-03-22*
