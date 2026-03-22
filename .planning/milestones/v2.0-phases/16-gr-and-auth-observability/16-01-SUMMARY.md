---
phase: 16-gr-and-auth-observability
plan: 01
subsystem: api
tags: [grpc, protobuf, bgp, graceful-restart, tcp-md5, observability]

# Dependency graph
requires:
  - phase: 15-gr-restarting-speaker-and-notification-gr
    provides: GrState enum, stalepath_timers HashMap, adj_rib_in.stale_count_for_peer()
  - phase: 13-tcp-md5-authentication
    provides: PeerConfig.password field for TCP-MD5 auth detection
provides:
  - gRPC GetOperationalState returns per-peer GR state (gr_state, stale_route_count, stalepath_timer_remaining)
  - gRPC GetOperationalState returns tcp_md5_enabled per peer
  - gRPC GetOperationalState returns selection_deferral_time at router level
  - RibCommand::GetGrState for querying per-peer GR data from RibManager
  - NeighborState struct replacing tuple in OperationalState
affects: [grpc-clients, observability-tooling]

# Tech tracking
tech-stack:
  added: []
  patterns: [RibManager query pattern via oneshot channel for GR state, named struct over tuple for extensible operational state]

key-files:
  created: []
  modified:
    - proto/openrouter.proto
    - src/management/commands.rs
    - src/rib/manager.rs
    - src/router.rs
    - src/management/server.rs

key-decisions:
  - "NeighborState struct replaces (String, String, u64, u32) tuple — named fields are cheaper than a second refactor when more fields land"
  - "selection_deferral_time defaults to 360s (RFC 4724 default) when not configured — avoids zero in proto response"
  - "GetGrState iterates config.peers (not gr_states keys) — ensures all configured peers appear in response even before first session"

patterns-established:
  - "RibManager query pattern: send RibCommand with oneshot reply_tx, await reply in Router event loop, default to empty on channel error"

requirements-completed: [OBS-01, OBS-02]

# Metrics
duration: 4min
completed: 2026-03-21
---

# Phase 16 Plan 01: GR and Auth Observability Summary

**Per-peer GR state, stale route count, stalepath timer, and TCP-MD5 auth status exposed via gRPC GetOperationalState using RibCommand::GetGrState**

## Performance

- **Duration:** 4 min
- **Started:** 2026-03-21T23:09:52Z
- **Completed:** 2026-03-21T23:13:40Z
- **Tasks:** 2
- **Files modified:** 5

## Accomplishments

- Extended BgpNeighborSummary proto with 4 new fields: stale_route_count, stalepath_timer_remaining, gr_state, tcp_md5_enabled
- Extended OperationalState proto with selection_deferral_time
- Replaced flat tuple in OperationalState.neighbors with named NeighborState struct for maintainability
- Added RibCommand::GetGrState with handle_get_gr_state() implementation in RibManager
- Wired GetGrState query into GetOperationalState handler in router.rs
- 3 new unit tests covering NotCapable, StaleRetention, and Converged GR states

## Task Commits

Each task was committed atomically:

1. **Task 1: Extend proto, OperationalState, and RibCommand for GR/auth fields** - `7ea820c` (feat)
2. **Task 2: Wire GR/auth fields into GetOperationalState handler and proto conversion** - `ac4c3f2` (feat)

## Files Created/Modified

- `proto/openrouter.proto` - Added 4 fields to BgpNeighborSummary, selection_deferral_time to OperationalState
- `src/management/commands.rs` - New NeighborState struct, updated OperationalState with selection_deferral_time
- `src/rib/manager.rs` - RibCommand::GetGrState variant, handle_get_gr_state() method, 3 unit tests
- `src/router.rs` - GetGrState query after GetLocRib, NeighborState construction with GR/auth fields
- `src/management/server.rs` - ops_state_to_proto_response updated to map NeighborState fields

## Decisions Made

- NeighborState struct replaces `(String, String, u64, u32)` tuple: named fields avoid a second refactor when more fields land, and the struct is cheap to extend
- `selection_deferral_time` defaults to 360s (RFC 4724 default) when not configured: avoids zero in proto response, matches RFC expectations
- GetGrState iterates `config.peers` (not `gr_states` keys): ensures all configured peers appear in response even before first BGP session is established

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- Phase 16 plan 01 complete — all OBS-01/OBS-02 requirements met
- v2.0 milestone fully complete: TCP-MD5 auth (Phase 13), GR helper (Phase 14), GR restarting speaker (Phase 15), observability (Phase 16)
- Operators can now verify GR behavior and TCP-MD5 auth status via `grpcurl ... Get` without inspecting logs

---
*Phase: 16-gr-and-auth-observability*
*Completed: 2026-03-21*
