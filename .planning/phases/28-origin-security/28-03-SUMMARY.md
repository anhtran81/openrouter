---
phase: 28-origin-security
plan: 03
subsystem: routing
tags: [rpki, bgp, route-validation, grpc, protobuf, rtr]

# Dependency graph
requires:
  - phase: 28-origin-security-01
    provides: "ValidationState, VrpTable, validate_ipv4/v6, origin_as, RpkiPolicy, Route::rpki_validity field"
  - phase: 28-origin-security-02
    provides: "RpkiManager with RTR client, RibCommand::RpkiVrpUpdate, shared VrpTable Arc<RwLock>"
provides:
  - "RPKI route validation on insertion in Adj-RIB-In (IPv4 + IPv6)"
  - "Per-peer reject-invalid policy gate before Adj-RIB-In insertion"
  - "Batch re-validation of all routes on VRP table update"
  - "GetRpkiState gRPC RPC for show rpki observability"
  - "rpki_validity field in RibEntry proto (show bgp)"
affects:
  - "phase 29 (Add-Path) — no direct dependency"

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "try_read() for synchronous UPDATE handler: non-blocking VRP table access, falls back to NotFound on contention"
    - "update_rpki_validity() closure pattern on AdjRibIn/AdjRibInV6: efficient mutable iteration returning changed prefix set"
    - "handle_rpki_vrp_update() async method: batch re-validation + decision re-run for affected prefixes only"

key-files:
  created: []
  modified:
    - "src/rib/manager.rs — validate_route_rpki/v6 helpers, handle_update RPKI gate, handle_rpki_vrp_update"
    - "src/rib/adj_rib_in.rs — update_rpki_validity() mutable iteration helper"
    - "src/rib/adj_rib_in_v6.rs — update_rpki_validity() mutable iteration helper"
    - "proto/openrouter.proto — rpki_validity field in RibEntry, GetRpkiState RPC + messages"
    - "src/management/commands.rs — GetRpkiState variant, updated loc_rib tuple to 5-tuple"
    - "src/management/server.rs — get_rpki_state handler, rpki_validity in RibEntry mapping"
    - "src/router.rs — rpki_cmd_tx wiring, GetRpkiState dispatch arm, rpki_validity in loc_rib"

key-decisions:
  - "try_read() in UpdateReceived: avoids blocking the synchronous handle_update path; NotFound fallback on contention is safe (re-validated on next VrpUpdate)"
  - "update_rpki_validity() closure on AdjRibIn: avoids exposing private tables field, returns changed prefix set for targeted decision re-run"
  - "handle_rpki_vrp_update() as pub async: testable standalone without full RibManager::run() Tokio loop"
  - "loc_rib tuple extended to 5-tuple (prefix, nh, as_path, local_pref, rpki_validity): minimal change to existing pipeline"

patterns-established:
  - "Batch re-validation pattern: collect changed prefixes, then re-run decision process only for affected entries"
  - "RPKI policy gate placement: after VRP validation, before policy::apply_inbound — so RFC 8212 doesn't see dropped routes"

requirements-completed: [RPKI-05, RPKI-06, RPKI-08]

# Metrics
duration: 11min
completed: 2026-03-27
---

# Phase 28 Plan 03: Origin Security Integration Summary

**RPKI validation wired into route ingestion: reject-invalid policy, batch VRP re-validation, GetRpkiState RPC, and rpki_validity in show bgp output**

## Performance

- **Duration:** ~11 min
- **Started:** 2026-03-27T07:03:28Z
- **Completed:** 2026-03-27T07:14:00Z
- **Tasks:** 2 completed
- **Files modified:** 7

## Accomplishments

- Routes validated against VrpTable on insertion in handle_update (IPv4 + IPv6 paths)
- Per-peer reject-invalid policy gate drops Invalid routes before Adj-RIB-In insertion
- RpkiVrpUpdate triggers batch re-validation of all Adj-RIB-In routes, re-runs decision process for affected prefixes only
- GetRpkiState gRPC RPC returns connection state, VRP count, session_id, serial, stale flag
- rpki_validity field added to RibEntry proto — visible in show bgp output
- 5 new unit tests covering all RPKI validation behaviors

## Task Commits

1. **Task 1: Batch re-validation, RPKI policy gate, initial validation** - `97de24f7` (feat)
2. **Task 2: GetRpkiState RPC, rpki_validity in RibEntry** - `f3282b64` (feat)

## Files Created/Modified

- `/home/anh/projects/openrouter/src/rib/manager.rs` - validate_route_rpki/v6, handle_update RPKI logic, handle_rpki_vrp_update, 5 new tests
- `/home/anh/projects/openrouter/src/rib/adj_rib_in.rs` - update_rpki_validity() mutable iteration helper
- `/home/anh/projects/openrouter/src/rib/adj_rib_in_v6.rs` - update_rpki_validity() mutable iteration helper
- `/home/anh/projects/openrouter/proto/openrouter.proto` - rpki_validity in RibEntry, GetRpkiState RPC + messages
- `/home/anh/projects/openrouter/src/management/commands.rs` - GetRpkiState variant, 5-tuple loc_rib
- `/home/anh/projects/openrouter/src/management/server.rs` - get_rpki_state handler, rpki_validity mapping
- `/home/anh/projects/openrouter/src/router.rs` - rpki_cmd_tx unwrapped, GetRpkiState dispatch

## Decisions Made

- Used `try_read()` for VRP table access in `handle_update` synchronous context — avoids blocking the UPDATE ingestion path; NotFound fallback on rare contention is safe (routes re-validated on next VrpUpdate)
- Added `update_rpki_validity()` closure methods to `AdjRibIn` / `AdjRibInV6` — keeps `tables` field private while enabling efficient mutable iteration with changed-prefix tracking
- Extended loc_rib tuple from 4-tuple to 5-tuple `(prefix, nh, as_path, local_pref, rpki_validity)` — minimal disruption to existing pipeline
- `handle_rpki_vrp_update()` extracted as a `pub async` method — makes it directly testable in unit tests without spawning the full event loop

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

- Test code used wrong config type field names (`sequence` vs `seq`, `match_prefix_list` vs `match_clauses`) — fixed inline during RED phase
- Needed to add `update_rpki_validity()` helper methods to AdjRibIn/AdjRibInV6 since `tables` field is private — cleaner than making field pub

## Next Phase Readiness

Phase 28 (Origin Security) is now complete:
- Plan 01: ValidationState, VrpTable, RpkiPolicy types, decision-process tiebreaker
- Plan 02: RTR client (RFC 8210), VRP table population, RpkiManager actor
- Plan 03: Route validation integration, policy enforcement, observability

Ready for Phase 29 (Add-Path / BGP path diversity). No blockers from Phase 28.

---
*Phase: 28-origin-security*
*Completed: 2026-03-27*
