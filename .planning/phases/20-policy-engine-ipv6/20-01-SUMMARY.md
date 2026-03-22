---
phase: 20-policy-engine-ipv6
plan: "01"
subsystem: policy
tags: [ipv6, prefix-list, policy-engine, bgp, rust]

requires:
  - phase: 19-ipv6-rib-tables
    provides: "RouteV6, IPv6 RIB tables — V6 policy types build on same IPv6 foundation"

provides:
  - "PrefixListEntryV6 and PrefixListV6 config types with Ipv6Network prefix field"
  - "SetAction::NextHopV6 variant with Ipv6Addr"
  - "entry_matches_v6 function with ge/le semantics identical to IPv4"
  - "evaluate_prefix_list_v6 function returning first matching entry by seq"
  - "PolicyDb.prefix_lists_v6 HashMap populated from RouterConfig"

affects:
  - 20-policy-engine-ipv6
  - 21-ipv6-fib-netlink
  - 22-ipv6-peer-transport

tech-stack:
  added: []
  patterns:
    - "Additive parallel V6 types — PrefixListEntryV6 mirrors PrefixListEntry with Ipv6Network, preserving compile-time AF isolation"
    - "entry_matches_v6 and evaluate_prefix_list_v6 are exact mirrors of IPv4 counterparts"
    - "serde(default) on prefix_lists_v6 ensures all existing TOML configs remain backward compatible"

key-files:
  created: []
  modified:
    - src/config/types.rs
    - src/policy/prefix_list.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs
    - src/management/server.rs
    - src/rib/manager.rs

key-decisions:
  - "SetAction::NextHopV6 is no-op in IPv4 apply_set_actions (route_map.rs) — V6 route map wiring is Plan 20-02"
  - "prefix_lists_v6 added between prefix_lists and route_maps in RouterConfig — all existing struct literals updated with prefix_lists_v6: vec![]"

patterns-established:
  - "V6 config types placed immediately after their IPv4 counterparts in types.rs for visual symmetry"
  - "New SetAction variants require exhaustive match update in route_map.rs apply_set_actions"

requirements-completed: [POL-01]

duration: 4min
completed: 2026-03-22
---

# Phase 20 Plan 01: Policy Engine IPv6 — V6 Prefix List Types and Matching Summary

**IPv6 prefix list types (PrefixListEntryV6, PrefixListV6), entry_matches_v6/evaluate_prefix_list_v6 with ge/le semantics, and PolicyDb.prefix_lists_v6 with compile-time AF isolation**

## Performance

- **Duration:** 4 min
- **Started:** 2026-03-22T06:35:29Z
- **Completed:** 2026-03-22T06:39:48Z
- **Tasks:** 2
- **Files modified:** 6

## Accomplishments
- PrefixListEntryV6 and PrefixListV6 config types with Ipv6Network prefix, ge, le fields and serde deserialization
- SetAction::NextHopV6 variant with Ipv6Addr for future V6 route map set actions
- entry_matches_v6 and evaluate_prefix_list_v6 matching IPv6 prefixes with ge/le semantics identical to IPv4
- PolicyDb.prefix_lists_v6 HashMap populated from RouterConfig in from_config and empty()
- 12 new unit tests across config::types and policy::prefix_list covering exact match, ge/le range, network isolation, match-any, seq ordering, and PolicyDb indexing
- All 445 tests pass (433 pre-existing + 12 new)

## Task Commits

Each task was committed atomically:

1. **Task 1: Add IPv6 prefix list config types and SetAction::NextHopV6** - `4c7369c` (feat)
2. **Task 2: Add IPv6 prefix list matching functions and PolicyDb V6 field** - `030796a` (feat)

## Files Created/Modified
- `src/config/types.rs` - PrefixListEntryV6, PrefixListV6 structs, SetAction::NextHopV6 variant, prefix_lists_v6 field on RouterConfig, 4 new tests
- `src/policy/prefix_list.rs` - entry_matches_v6, evaluate_prefix_list_v6 functions, 7 new V6 tests
- `src/policy/mod.rs` - PolicyDb.prefix_lists_v6 field, from_config population, empty() update, policy_db_from_config_indexes_prefix_lists_v6 test
- `src/policy/route_map.rs` - NextHopV6 no-op arm in apply_set_actions for exhaustive match
- `src/management/server.rs` - prefix_lists_v6: vec![] in RouterConfig struct literal
- `src/rib/manager.rs` - prefix_lists_v6: vec![] in all 27 RouterConfig struct literals

## Decisions Made
- SetAction::NextHopV6 added to route_map.rs apply_set_actions as no-op: the function applies actions to IPv4 PathAttributes; V6 route map evaluation is Plan 20-02's scope
- All existing RouterConfig struct literals updated with `prefix_lists_v6: vec![]` (Rule 1 auto-fix — required for compilation)

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Updated all RouterConfig struct literals with prefix_lists_v6 field**
- **Found during:** Task 1 (compile after adding prefix_lists_v6 to RouterConfig)
- **Issue:** Adding a new non-optional field to RouterConfig breaks all struct literal initializers across 3 files (policy/mod.rs, management/server.rs, rib/manager.rs — 29 instances total)
- **Fix:** Added `prefix_lists_v6: vec![]` to all 29 struct literals. Used sed for the 27 instances in rib/manager.rs, manual edit for the other 2 files
- **Files modified:** src/policy/mod.rs, src/management/server.rs, src/rib/manager.rs
- **Verification:** cargo test --lib passes 445 tests
- **Committed in:** 4c7369c (Task 1 commit)

**2. [Rule 1 - Bug] Added NextHopV6 match arm in route_map.rs**
- **Found during:** Task 1 (non-exhaustive pattern error after adding SetAction::NextHopV6)
- **Issue:** apply_set_actions in route_map.rs has an exhaustive match on SetAction; new variant causes compile error
- **Fix:** Added `SetAction::NextHopV6 { .. } => {}` no-op arm with comment explaining V6 wiring is Plan 20-02
- **Files modified:** src/policy/route_map.rs
- **Verification:** Compiler accepts, existing tests unaffected
- **Committed in:** 4c7369c (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (both Rule 1 — required for compilation correctness)
**Impact on plan:** Both auto-fixes necessary for compilation. No scope creep — struct literal updates are mechanical, no-op arm is explicitly planned for Plan 20-02 wiring.

## Issues Encountered
None beyond the auto-fixed compilation issues above.

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- Plan 20-02 can now use PrefixListEntryV6, entry_matches_v6, and PolicyDb.prefix_lists_v6 to wire IPv6 prefix list evaluation into route map matching
- SetAction::NextHopV6 no-op arm is ready to be replaced with actual V6 next-hop rewrite logic in Plan 20-02
- Type separation enforced at compile time: PrefixListEntryV6 cannot accept Ipv4Network

---
*Phase: 20-policy-engine-ipv6*
*Completed: 2026-03-22*
