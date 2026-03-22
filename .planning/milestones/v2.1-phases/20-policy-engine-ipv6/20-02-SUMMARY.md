---
phase: 20-policy-engine-ipv6
plan: "02"
subsystem: policy
tags: [ipv6, route-map, policy-engine, rfc-8212, bgp, rust]

requires:
  - phase: 20-policy-engine-ipv6
    provides: "Plan 01: PrefixListEntryV6, evaluate_prefix_list_v6, PolicyDb.prefix_lists_v6, SetAction::NextHopV6"

provides:
  - "entry_matches_route_v6 with AF guard (IPv4-only prefix list names return no-match for RouteV6)"
  - "apply_set_actions_v6 with NextHopV6 rewriting MpReachNlri.next_hop_global; IPv4 NextHop is no-op"
  - "evaluate_route_map_v6 using AF-guarded matching and V6 set actions"
  - "apply_inbound_v6 and apply_outbound_v6 with RFC 8212 enforcement for IPv6 eBGP routes"
  - "Policy wiring at inbound handle_update and outbound populate_adj_rib_out_v6 in RIB manager"

affects:
  - 21-ipv6-fib-netlink
  - 22-ipv6-peer-transport

tech-stack:
  added: []
  patterns:
    - "Parallel V6 route map evaluation mirrors IPv4 exactly — same RouteMapEntry structs, different prefix-list lookup map"
    - "AF guard at PrefixList match clause: lookup in prefix_lists_v6 only — IPv4-only names return false without checking IPv4 map"
    - "apply_set_actions_v6 omits NextHop (IPv4) arm entirely — type system enforces no cross-family next-hop assignment"
    - "apply_inbound_v6/apply_outbound_v6 call peer_policy_config(peer) which uses IPv4 peer address for config lookup"

key-files:
  created: []
  modified:
    - src/policy/route_map.rs
    - src/policy/mod.rs
    - src/rib/manager.rs

key-decisions:
  - "AF guard implemented by looking up MatchClause::PrefixList name in prefix_lists_v6 only — if not found (IPv4-only name), return false; no cross-family fallback"
  - "apply_set_actions_v6 omits SetAction::NextHop arm rather than making it a no-op — clear separation prevents accidental IPv4 NH injection into V6 routes"
  - "Existing ipv6_pipeline_tests changed to iBGP peers (remote_as=65000) in base_config_ipv6 — RFC 8212 enforcement is correct behavior, tests should use iBGP to avoid needing route maps"

patterns-established:
  - "V6 policy pipeline matches IPv4 structure: entry_matches → apply_set_actions → evaluate_route_map → apply_inbound/apply_outbound"
  - "Test configs for IPv6 pipeline tests use iBGP peers to bypass RFC 8212 without needing route map setup"

requirements-completed: [POL-02, POL-03]

duration: 3min
completed: 2026-03-22
---

# Phase 20 Plan 02: Policy Engine IPv6 — Route Map V6 Evaluation and Manager Wiring Summary

**IPv6 route map evaluation with AF guard (POL-02), NextHopV6 set action (POL-03), and apply_inbound_v6/apply_outbound_v6 wired into RIB manager with RFC 8212 enforcement for IPv6 eBGP routes**

## Performance

- **Duration:** 3 min
- **Started:** 2026-03-22T07:01:22Z
- **Completed:** 2026-03-22T07:04:xx Z
- **Tasks:** 2
- **Files modified:** 3

## Accomplishments
- entry_matches_route_v6 with AF guard: MatchClause::PrefixList looks up only in prefix_lists_v6 — IPv4-only names return false (POL-02 compile-time AF isolation)
- apply_set_actions_v6: SetAction::NextHopV6 rewrites MpReachNlri.next_hop_global; SetAction::NextHop (IPv4) arm intentionally absent (POL-03)
- evaluate_route_map_v6: full route map evaluation for RouteV6 with seq ordering, permit/deny, set action application
- apply_inbound_v6 and apply_outbound_v6 in policy/mod.rs with RFC 8212 enforcement (eBGP without policy → None, iBGP passes through)
- Policy wiring at handle_update inbound site (replaces Phase 20 TODO) and populate_adj_rib_out_v6 outbound site (replaces Phase 19 pass-through)
- New integration test: test_v6_inbound_policy_filters_route verifies eBGP deny-all map filters V6 routes before adj_rib_in_v6
- All 459 tests pass (3 ignored)

## Task Commits

Each task was committed atomically:

1. **Task 1: Add evaluate_route_map_v6, apply_inbound_v6, apply_outbound_v6** - `718ddba` (feat)
2. **Task 2: Wire apply_inbound_v6 and apply_outbound_v6 into RIB manager** - `68f4744` (feat)

## Files Created/Modified
- `src/policy/route_map.rs` - entry_matches_route_v6, apply_set_actions_v6, evaluate_route_map_v6 with V6 tests
- `src/policy/mod.rs` - apply_inbound_v6 and apply_outbound_v6 with RFC 8212 enforcement and 5 new tests
- `src/rib/manager.rs` - Policy wiring at inbound/outbound V6 sites; fixed ipv6_pipeline_tests peer configs; new test_v6_inbound_policy_filters_route test

## Decisions Made
- AF guard: PrefixList lookup in prefix_lists_v6 only — IPv4-only names return false without fallback to IPv4 map; prevents cross-family prefix matching
- apply_set_actions_v6 omits SetAction::NextHop arm entirely (not a no-op) — stronger safety guarantee than a silent no-op
- Existing ipv6_pipeline_tests updated to use iBGP peers (remote_as == local_as) — RFC 8212 is working correctly, tests should use iBGP topology to avoid needing explicit route maps

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed ipv6_pipeline_tests to use iBGP peers**
- **Found during:** Task 2 (wiring apply_outbound_v6 in populate_adj_rib_out_v6)
- **Issue:** Existing tests used remote_as=65001 (eBGP) in make_peer_info and had no peers in base_config_ipv6. After outbound policy wiring, RFC 8212 filtered all routes for these eBGP peers with no route map.
- **Fix:** Changed make_peer_info remote_as from 65001 to 65000 (iBGP, same as local_as). Added peer_a and peer_b to base_config_ipv6 peers list with remote_as=65000 so peer_policy_config resolves correctly. Added make_peer_config helper.
- **Files modified:** src/rib/manager.rs
- **Verification:** All 5 ipv6_pipeline_tests pass, full suite 459 passing
- **Committed in:** 68f4744 (Task 2 commit)

---

**Total deviations:** 1 auto-fixed (Rule 1 — test config fix required for compilation correctness with new policy enforcement)
**Impact on plan:** Auto-fix necessary because RFC 8212 enforcement is the correct behavior. Tests now accurately model the iBGP topology they intend to test. No scope creep.

## Issues Encountered
None — both tasks executed cleanly. Route_map.rs V6 functions (entry_matches_route_v6, apply_set_actions_v6, evaluate_route_map_v6) were already present as uncommitted work from parallel agent; committed as part of Task 1 alongside mod.rs additions.

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- Phase 20 complete: full IPv6 policy pipeline from prefix-list matching through route map evaluation to RIB manager wiring
- Phase 21 (IPv6 FIB netlink) can now receive IPv6 routes from loc_rib_v6 with confidence they have been policy-processed
- Phase 22 (IPv6 peer transport) can configure IPv6 peers with route maps knowing RFC 8212 is enforced

---
*Phase: 20-policy-engine-ipv6*
*Completed: 2026-03-22*
