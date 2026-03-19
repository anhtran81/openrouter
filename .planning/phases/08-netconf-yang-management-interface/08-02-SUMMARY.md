---
phase: 08-netconf-yang-management-interface
plan: 02
subsystem: rib
tags: [bgp, rib, policy, soft-reconfig, rust]

# Dependency graph
requires:
  - phase: 08-01
    provides: "AdjRibIn::all_routes_cloned(), gRPC management server foundation"
  - phase: 03
    provides: "Policy engine: PolicyDb, apply_inbound, PeerPolicyConfig"
  - phase: 02
    provides: "RibManager actor, AdjRibIn, LocRib, AdjRibOut"
provides:
  - "RibCommand::SoftReconfig { new_config: RouterConfig } variant"
  - "RibManager::handle_soft_reconfig: policy-safe Loc-RIB rebuild without session teardown"
  - "RibManager::select_and_install_best_for_prefix: per-prefix re-selection helper"
  - "LocRib::clear(): wipe entire table for full rebuild"
affects:
  - "08-03: gRPC EditConfig handler sends SoftReconfig to RibManager"

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Snapshot-then-replay: all_routes_cloned() takes owned snapshot before clearing Loc-RIB — avoids borrow conflict during mutable replay"
    - "PolicyDb rebuild first: handle_soft_reconfig replaces config and rebuilds PolicyDb as first action — prevents stale policy applying to replayed routes"
    - "Per-prefix decision re-run: collect distinct prefixes from snapshot, re-run select_and_install_best_for_prefix for each — reuses existing decision pipeline"

key-files:
  created: []
  modified:
    - src/rib/manager.rs
    - src/rib/loc_rib.rs

key-decisions:
  - "handle_soft_reconfig rebuilds PolicyDb before replay — prevents Pitfall 3 (stale PolicyDb applying old policy to replayed routes)"
  - "select_and_install_best_for_prefix extracts per-prefix re-selection as private helper — enables reuse and testability"
  - "LocRib::clear() added rather than rebuilding LocRib struct — minimal change, preserves existing API"
  - "Snapshot via all_routes_cloned() before clear() — avoids borrow conflict; clones are independent of Adj-RIB-In"

patterns-established:
  - "Soft-reconfig pattern: config swap + PolicyDb rebuild + snapshot + clear + replay per-prefix + populate_adj_rib_out + send_outbound_updates + trigger_fib_sync"

requirements-completed: [MGT-04]

# Metrics
duration: 7min
completed: 2026-03-19
---

# Phase 08 Plan 02: Soft Reconfiguration Summary

**RibCommand::SoftReconfig replays Adj-RIB-In through new PolicyDb, rebuilding Loc-RIB without touching BGP sessions**

## Performance

- **Duration:** 7 min
- **Started:** 2026-03-19T10:39:05Z
- **Completed:** 2026-03-19T10:46:00Z
- **Tasks:** 1 (TDD: RED + GREEN)
- **Files modified:** 2

## Accomplishments

- Added `RibCommand::SoftReconfig { new_config: RouterConfig }` variant and match arm in `run()`
- Implemented `handle_soft_reconfig`: rebuilds `PolicyDb` first, snapshots Adj-RIB-In via `all_routes_cloned()`, clears Loc-RIB, replays per-prefix through new policy, calls `populate_adj_rib_out()`, `send_outbound_updates()`, `trigger_fib_sync()`
- Added `select_and_install_best_for_prefix`: re-runs decision process across all stored Adj-RIB-In candidates for a single prefix under the current `policy_db`
- Added `LocRib::clear()` for full Loc-RIB wipe before soft-reconfig replay
- 3 TDD unit tests: deny-to-permit adds route, permit-to-deny removes route, PolicyDb rebuild verified (stale-db regression)
- All 232 tests pass

## Task Commits

Each task was committed atomically:

1. **Task 1: Add RibCommand::SoftReconfig and handle_soft_reconfig** - `ccea7c5` (feat)

**Plan metadata:** (final docs commit)

_Note: TDD task — RED phase confirmed missing method error, GREEN phase implemented and all 3 tests passed_

## Files Created/Modified

- `src/rib/manager.rs` - Added SoftReconfig variant, match arm, handle_soft_reconfig, select_and_install_best_for_prefix, and 3 unit tests
- `src/rib/loc_rib.rs` - Added LocRib::clear() method

## Decisions Made

- `handle_soft_reconfig` rebuilds `PolicyDb` as its very first action after setting config — critical for correctness (Pitfall 3: stale PolicyDb would apply old policy to replayed routes)
- Collect distinct prefixes from `all_routes_cloned()` snapshot before clearing Loc-RIB — avoids borrow conflict between adj_rib_in (read) and loc_rib (mutate) during replay
- `select_and_install_best_for_prefix` extracted as private helper — re-applies inbound policy and decision process, consistent with the existing handle_update path
- No BGP session state (PeerCommand) touched in handle_soft_reconfig — sessions remain established

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Adapted plan template code to actual LocRib API**

- **Found during:** Task 1 (implementation)
- **Issue:** Plan template used `loc_rib.insert()` and `loc_rib.get()` — actual LocRib API uses `insert_best()` and `best_for_prefix()`
- **Fix:** Used correct method names; tests reference `best_for_prefix()` consistently
- **Files modified:** src/rib/manager.rs
- **Verification:** All 3 unit tests and 232 total tests pass
- **Committed in:** ccea7c5

---

**Total deviations:** 1 auto-fixed (Rule 1 - API name mismatch in plan template)
**Impact on plan:** No scope change — plan intent was correct, only method names adapted to actual codebase.

## Issues Encountered

None — plan executed cleanly after adapting method names.

## Next Phase Readiness

- `RibCommand::SoftReconfig` ready for Plan 03 gRPC EditConfig handler to send it
- `handle_soft_reconfig` accepts `RouterConfig` directly — Plan 03 constructs this from proto EditConfig request
- No additional wiring needed in RibManager for Plan 03

---
*Phase: 08-netconf-yang-management-interface*
*Completed: 2026-03-19*
