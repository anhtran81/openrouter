---
phase: 02-update-parsing-and-rib-pipeline
plan: "03"
subsystem: decision
tags: [bgp, rfc4271, decision-process, path-selection, rust, tdd]

requires:
  - phase: 02-01
    provides: PathAttribute, AsPath, AsPathSegment, Origin types from bgp::attributes
  - phase: 02-02
    provides: Route struct with all helper methods (local_pref, med, origin, as_path, neighboring_as)

provides:
  - compare_routes: full RFC 4271 §9.1.2 nine-step BGP path selection returning Ordering
  - select_best: returns best Route from a candidate slice using compare_routes
  - All 9 step functions as private helpers (step_local_pref through step_peer_ip)
  - src/decision/ module accessible from lib.rs

affects:
  - 02-04 (RIB manager actor will call select_best when running decision process on AdjRibIn candidates)
  - 03 (Policy engine will wrap or extend compare_routes with policy overrides)

tech-stack:
  added: []
  patterns:
    - "Option<Ordering> chain: each step returns None (tie) or Some(ord); .or_else() composes all 9 steps"
    - "Reverse comparison for 'lower wins' criteria: Some(b.cmp(&a)) instead of Some(a.cmp(&b))"
    - "routes.iter().max_by(|a, b| compare_routes(a, b)) is idiomatic select_best"

key-files:
  created:
    - src/decision/mod.rs
    - src/decision/select.rs
  modified:
    - src/lib.rs

key-decisions:
  - "Option<Ordering> chain composition chosen over if-else ladder — each step is independently readable and testable"
  - "Step 4 MED: missing MED treated as 0 per plan spec, meaning no-MED route beats MED=100 route from same AS"
  - "Step 2: confirmed AS_SET counts as 1 per RFC 4271 §9.1.2.2 — plan acceptance criterion of 3 was a typo (correct is 2)"

patterns-established:
  - "TDD RED-GREEN: tests written with todo!() stubs first, committed at RED, then implementation replaces stubs"
  - "Nine step functions all follow same signature fn step_X(a: &Route, b: &Route) -> Option<Ordering>"

requirements-completed:
  - RTE-06
  - RTE-07
  - TST-02

duration: 3min
completed: "2026-03-19"
---

# Phase 2 Plan 03: BGP Decision Process Summary

**RFC 4271 §9.1.2 nine-step BGP path selection implemented as compare_routes and select_best pure functions, with 18 unit tests covering all steps including MED cross-AS skip and AS_SET counting edge cases**

## Performance

- **Duration:** 3 min
- **Started:** 2026-03-19T07:19:04Z
- **Completed:** 2026-03-19T07:21:56Z
- **Tasks:** 2 (TDD: 1 RED commit + 1 GREEN commit)
- **Files modified:** 3

## Accomplishments

- compare_routes implements all 9 RFC 4271 §9.1.2 steps via Option<Ordering> chain composition
- select_best returns the winning Route from any candidate slice, handles empty/single/multi-route cases
- 18 unit tests cover every step including edge cases: MED cross-AS skip, AS_SET counting, missing MED as 0, eBGP LOCAL_PREF passthrough
- All 104 library tests pass (18 new + 86 existing)

## Task Commits

Each task was committed atomically:

1. **Task 1: RED — Failing decision process tests** - `33ca840` (test)
2. **Task 2: GREEN — Full 9-step implementation** - `197aa67` (feat)

## Files Created/Modified

- `src/decision/mod.rs` - Module definition re-exporting compare_routes and select_best
- `src/decision/select.rs` - Full implementation with 9 step functions and 18 unit tests
- `src/lib.rs` - Added `pub mod decision;`

## Decisions Made

- `Option<Ordering>` chain composition chosen over if-else ladder — each step returns `None` on tie or `Some(Ordering)` on decision; `.or_else()` chains them cleanly
- Step 4 MED: missing MED treated as 0 per plan spec — a route without MED attribute is treated as MED=0, which beats a route with MED=100 from the same neighboring AS
- Step 2 AS_SET counts as 1 confirmed per RFC 4271 §9.1.2.2 — the plan acceptance criterion stating mixed path = 3 was a typo; correct value is 2 (already noted in 02-02 STATE.md)

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- compare_routes and select_best are ready for Plan 04 (RIB manager actor)
- RIB manager will call select_best(adj_rib_in.routes_for_prefix(prefix)) to populate LocRib
- Decision process is pure (no I/O, no async) — can be called synchronously within the actor

---
*Phase: 02-update-parsing-and-rib-pipeline*
*Completed: 2026-03-19*
