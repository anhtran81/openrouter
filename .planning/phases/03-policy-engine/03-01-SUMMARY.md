---
phase: 03-policy-engine
plan: "01"
subsystem: policy
tags: [bgp, policy, prefix-list, route-map, rfc8212, rust]

# Dependency graph
requires:
  - phase: 02-update-parsing-and-rib-pipeline
    provides: Route, RouteSource, PathAttribute types used as policy engine inputs
provides:
  - PrefixListEntry, PolicyAction, entry_matches, evaluate_prefix_list in src/policy/prefix_list.rs
  - MatchClause, SetAction, RouteMapEntry, evaluate_route_map in src/policy/route_map.rs
  - PolicyDb, PeerPolicyConfig, apply_inbound, apply_outbound in src/policy/mod.rs
  - PrefixList, RouteMap added to RouterConfig; inbound_route_map/outbound_route_map added to PeerConfig
affects:
  - 04-fib-and-packet-forwarding
  - 05-ebgp-peering
  - 06-ibgp-peering

# Tech tracking
tech-stack:
  added: []
  patterns:
    - Pure-function policy engine (no mutable state, all operations on clones)
    - seq-ordered first-match evaluation for both prefix lists and route maps
    - Serde #[serde(tag = "type", rename_all = "snake_case")] for internally-tagged TOML enums
    - RFC 8212 eBGP implicit-deny enforced at apply_inbound/apply_outbound boundary

key-files:
  created:
    - src/policy/mod.rs
    - src/policy/prefix_list.rs
    - src/policy/route_map.rs
  modified:
    - src/config/types.rs
    - src/lib.rs

key-decisions:
  - "Policy types (PrefixListEntry, MatchClause, SetAction, RouteMapEntry) live in src/config/types.rs for TOML deserialization; policy logic lives in src/policy/"
  - "evaluate_route_map re-uses evaluate_prefix_list via MatchClause::PrefixList branch — no duplication"
  - "Set actions mutate a clone of the route attributes, original route is never modified"
  - "RFC 8212: eBGP routes rejected by apply_inbound/apply_outbound when no route map configured; iBGP pass-through"
  - "PolicyDb::from_config() pre-indexes prefix_lists and route_maps into HashMaps for O(1) lookup"
  - "Named route map not found in PolicyDb → implicit deny (misconfiguration treated as reject)"

patterns-established:
  - "Policy functions take &Route and return Option<Route>: None = reject, Some(route) = accept (possibly mutated clone)"
  - "seq-ordered first-match: always sort by seq ascending, return on first hit"
  - "AND logic for match clauses: iterate all clauses, return false on first non-match"

requirements-completed: [POL-01, POL-02, POL-03, POL-04, POL-05]

# Metrics
duration: 5min
completed: 2026-03-19
---

# Phase 3 Plan 01: Policy Engine Summary

**Prefix list ge/le matching, route map evaluation with ordered seq entries and set actions (LocalPref/Med/NextHop/Community), and RFC 8212 eBGP implicit-deny enforcement in 156 passing unit tests**

## Performance

- **Duration:** ~5 min
- **Started:** 2026-03-19T08:10:49Z
- **Completed:** 2026-03-19T08:14:25Z
- **Tasks:** 3
- **Files modified:** 5

## Accomplishments
- 8 new policy config types in src/config/types.rs (PolicyAction, PrefixListEntry, PrefixList, MatchClause, SetAction, RouteMapEntry, RouteMap) with full TOML deserialization and backward compatibility
- Prefix list engine with exact-match and ge/le range semantics, seq-ordered first-match evaluation, implicit deny on no match
- Route map engine with MatchClause::PrefixList/Community/AsPathContains AND logic, 6 SetAction variants mutating route clones, seq-ordered first-match
- RFC 8212 enforcement: apply_inbound and apply_outbound reject eBGP routes when no route map configured; iBGP pass-through
- PolicyDb::from_config() for O(1) lookup during route processing
- 24 new unit tests across 3 new files (10 prefix_list, 17 route_map, 8 mod); full suite 156 tests, 0 failures

## Task Commits

Each task was committed atomically:

1. **Task 1: Config type extensions** - `565f633` (feat)
2. **Task 2: prefix_list module** - `863c4be` (feat)
3. **Task 3: route_map + mod.rs** - `ba2692d` (feat)

**Plan metadata:** (docs commit — pending)

_Note: TDD tasks — RED and GREEN merged per task since all tests were written at task start and implementation completed in the same commit cycle._

## Files Created/Modified
- `src/config/types.rs` - Added PolicyAction, PrefixListEntry, PrefixList, MatchClause, SetAction, RouteMapEntry, RouteMap; extended RouterConfig and PeerConfig with policy fields
- `src/policy/prefix_list.rs` - entry_matches() and evaluate_prefix_list() with full ge/le semantics and 10 tests
- `src/policy/route_map.rs` - evaluate_route_map(), entry_matches_route(), apply_set_actions() with 17 tests
- `src/policy/mod.rs` - PolicyDb, PeerPolicyConfig, apply_inbound(), apply_outbound() with 8 tests
- `src/lib.rs` - Added `pub mod policy`

## Decisions Made
- Policy types (PrefixListEntry, MatchClause, SetAction, RouteMapEntry) placed in src/config/types.rs for TOML deserialization; policy logic in src/policy/ — clean separation
- Set actions mutate a clone of route.attributes, never the original — ensures apply functions have no side effects on the caller's route
- Named route map not found in PolicyDb treated as implicit deny — prevents silent misconfiguration bugs
- RFC 8212 eBGP rejection: eBGP peer with no inbound_route_map → None; iBGP peer with no policy → Some(route.clone())

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered
None

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- Policy engine is complete as pure functions, ready for wiring into RibManager in Phase 5 (eBGP Peering)
- PolicyDb::from_config() ready to be called from Router initialization
- apply_inbound / apply_outbound ready to be integrated into the UPDATE processing pipeline
- FRR lab config `no bgp ebgp-requires-policy` workaround from Phase 1-2 can be removed once Phase 5 wires the policy engine

## Self-Check: PASSED

All files found, all commits verified, all key functions present, `cargo test --lib` exits 0 with 156 tests passing.

---
*Phase: 03-policy-engine*
*Completed: 2026-03-19*
