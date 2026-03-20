---
phase: 06-ibgp-peering
plan: 01
subsystem: bgp
tags: [ibgp, local-pref, next-hop-self, split-horizon, rib, rust]

# Dependency graph
requires:
  - phase: 05-ebgp-peering
    provides: apply_ebgp_outbound_attrs, populate_adj_rib_out, send_outbound_updates pipeline
provides:
  - normalize_local_pref: adds LOCAL_PREF=100 on eBGP inbound, passes iBGP unchanged
  - apply_ibgp_outbound_attrs: next-hop-self rewrite without AS_PATH modification
  - iBGP split horizon filter in populate_adj_rib_out
  - LOCAL_PREF stripping in apply_ebgp_outbound_attrs
affects: [07-route-reflector, 09-integration-lab-validation]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "normalize_local_pref called in handle_update after policy application, before adj_rib_in.insert"
    - "iBGP split horizon enforced in populate_adj_rib_out via RouteSource::Ibgp check before apply_outbound"
    - "Free functions (normalize_local_pref, apply_ibgp_outbound_attrs) for unit-testable attribute transforms"

key-files:
  created: []
  modified:
    - src/rib/manager.rs

key-decisions:
  - "normalize_local_pref placed as free function after apply_ebgp_outbound_attrs for symmetry and direct unit testability"
  - "iBGP split horizon check before apply_outbound call to avoid unnecessary policy evaluation on skipped routes"
  - "apply_ebgp_outbound_attrs LOCAL_PREF strip placed after NEXT_HOP rewrite, before return — strip applies regardless of attribute presence"
  - "Updated existing test populate_adj_rib_out_ibgp_no_policy_included to use eBGP-sourced route (Rule 1 auto-fix: test assumed iBGP-to-iBGP readvertisement which is now correctly blocked by split horizon)"

patterns-established:
  - "iBGP inbound: normalize_local_pref adds LOCAL_PREF=100 for eBGP routes, passes iBGP unchanged"
  - "iBGP outbound: apply_ibgp_outbound_attrs rewrites NEXT_HOP only, no AS_PATH touch"
  - "Split horizon: matches!(route.source, RouteSource::Ibgp { .. }) guard in populate_adj_rib_out"

requirements-completed: [IBG-01, IBG-02, IBG-03, IBG-04]

# Metrics
duration: 5min
completed: 2026-03-19
---

# Phase 6 Plan 01: iBGP Route Processing Summary

**Four iBGP-specific attribute transforms in manager.rs: LOCAL_PREF=100 normalization on eBGP inbound, next-hop-self rewrite for iBGP outbound, split horizon blocking iBGP-to-iBGP readvertisement, and LOCAL_PREF stripping from eBGP outbound**

## Performance

- **Duration:** 5 min
- **Started:** 2026-03-19T10:26:14Z
- **Completed:** 2026-03-19T10:31:00Z
- **Tasks:** 1
- **Files modified:** 1

## Accomplishments
- IBG-04: `normalize_local_pref` normalizes LOCAL_PREF on eBGP inbound (adds 100, strips any peer-sent value), passes iBGP routes unchanged
- IBG-02/IBG-03: `apply_ibgp_outbound_attrs` rewrites NEXT_HOP to local interface address (next-hop-self) without touching AS_PATH
- IBG-01: iBGP split horizon in `populate_adj_rib_out` skips iBGP-learned routes when advertising to iBGP peers
- IBG-04 completeness: `apply_ebgp_outbound_attrs` strips LOCAL_PREF before sending to eBGP peers
- 12 new unit tests added; 200 total tests pass (up from 188 baseline)

## Task Commits

Each task was committed atomically:

1. **Task 1: normalize_local_pref + apply_ibgp_outbound_attrs + split horizon + LOCAL_PREF eBGP strip** - `a025f02` (feat)

**Plan metadata:** (to be committed with this SUMMARY)

## Files Created/Modified
- `src/rib/manager.rs` - Added normalize_local_pref, apply_ibgp_outbound_attrs, iBGP split horizon in populate_adj_rib_out, LOCAL_PREF strip in apply_ebgp_outbound_attrs, normalize_local_pref call in handle_update, 12 new unit tests

## Decisions Made
- normalize_local_pref placed as free function adjacent to apply_ebgp_outbound_attrs for symmetry — both are inbound/outbound attribute normalizers
- iBGP split horizon check runs before apply_outbound to avoid unnecessary policy evaluation on routes that will be skipped
- LOCAL_PREF strip in apply_ebgp_outbound_attrs placed after next-hop rewrite (end of function before return) — applies regardless of attribute presence
- Updated existing `populate_adj_rib_out_ibgp_no_policy_included` test to use an eBGP-sourced route, because the test was asserting iBGP-to-iBGP readvertisement which is now correctly blocked by split horizon

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed existing test asserting incorrect iBGP-to-iBGP readvertisement**
- **Found during:** Task 1 (during GREEN phase after implementing split horizon)
- **Issue:** `populate_adj_rib_out_ibgp_no_policy_included` inserted an iBGP-sourced route and expected it to appear in adj_rib_out for an iBGP peer. This was wrong — split horizon must block this, making the test's assertion incorrect for correct RFC behavior.
- **Fix:** Updated the test to insert an eBGP-sourced route (via a new eBGP peer_b config with PERMIT-ALL inbound), then assert that the iBGP peer_a correctly receives the eBGP-learned route. Test now validates the correct behavior: iBGP peers receive eBGP-learned routes but not iBGP-learned ones.
- **Files modified:** src/rib/manager.rs
- **Verification:** All 200 tests pass after fix
- **Committed in:** a025f02 (Task 1 commit)

**2. [Rule 1 - Bug] Fixed test pattern errors (Some(*v) for Copy types)**
- **Found during:** Task 1 (TDD RED phase compilation)
- **Issue:** New test code used `Some(*v)` where `v: u32` (Copy type extracted by value from pattern match on &PathAttribute), causing E0614 "type u32 cannot be dereferenced" errors
- **Fix:** Changed to `Some(v)` throughout new test assertions; `v` is already a `u32` copy from the auto-deref pattern match
- **Files modified:** src/rib/manager.rs
- **Verification:** Compilation succeeds, all tests pass
- **Committed in:** a025f02 (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (2 Rule 1 bugs)
**Impact on plan:** Both fixes necessary for correctness. The test fix makes assertions match RFC 4271 §9.1.3 split horizon requirements. No scope creep.

## Issues Encountered
- Plan stated 13 new tests but the plan's own `<action>` section only lists 12 test functions. Added all 12 tests from the plan — the plan had a miscounted spec. All 12 behaviors are covered.

## Next Phase Readiness
- All four iBGP attribute processing rules implemented and unit-tested
- manager.rs ready for Phase 7 Route Reflector (RR client/server designation will need new RouteSource handling)
- Containerlab validation (Phase 6 Plan 02 or Phase 9) can now test iBGP peering with correct LOCAL_PREF and NEXT_HOP behavior

## Self-Check: PASSED

- SUMMARY.md: FOUND
- Commit a025f02: FOUND
- fn normalize_local_pref in manager.rs: FOUND
- fn apply_ibgp_outbound_attrs in manager.rs: FOUND
- 200 tests pass: VERIFIED

---
*Phase: 06-ibgp-peering*
*Completed: 2026-03-19*
