---
phase: 07-route-reflector
plan: 01
subsystem: bgp
tags: [rfc4456, route-reflector, ibgp, loop-prevention, cluster-list, originator-id]

# Dependency graph
requires:
  - phase: 06-ibgp-peering
    provides: iBGP split horizon, apply_ibgp_outbound_attrs, apply_ebgp_outbound_attrs, RouteSource::Ibgp
provides:
  - PathAttribute::OriginatorId(Ipv4Addr) and ClusterList(Vec<Ipv4Addr>) with type codes 9 and 10
  - RouterConfig.cluster_id and PeerConfig.rr_client config fields
  - RouteSource::Ibgp extended with peer_addr: Ipv4Addr for reflection source tracking
  - RFC 4456 loop prevention in handle_update (RR-04 ORIGINATOR_ID, RR-05 CLUSTER_LIST)
  - should_reflect() three-case reflection matrix (client/non-client/eBGP)
  - apply_rr_outbound_attrs() ORIGINATOR_ID injection and CLUSTER_LIST prepend
  - eBGP stripping of OriginatorId and ClusterList in apply_ebgp_outbound_attrs
  - effective_bgp_id() tiebreaker using ORIGINATOR_ID when present (RFC 4456 §8)
affects:
  - phase-08-netconf-yang
  - phase-09-integration-lab

# Tech tracking
tech-stack:
  added: []
  patterns:
    - RFC 4456 route reflection three-case matrix (eBGP→all, client→all, non-client→clients-only)
    - Loop prevention via ORIGINATOR_ID and CLUSTER_LIST checks before adj_rib_in insertion
    - apply_rr_outbound_attrs as a pure function operating on a clone (consistent with apply_ibgp/apply_ebgp pattern)
    - effective_bgp_id() as helper used in step_bgp_id() for decision process

key-files:
  created: []
  modified:
    - src/bgp/attributes.rs
    - src/config/types.rs
    - src/rib/types.rs
    - src/bgp/update.rs
    - src/decision/select.rs
    - src/rib/manager.rs
    - src/session.rs
    - src/policy/mod.rs

key-decisions:
  - "RouteSource::Ibgp carries peer_addr: Ipv4Addr to identify source for RFC 4456 reflection decisions"
  - "effective_cluster_id() falls back to router_id with tracing::warn when cluster_id not configured"
  - "apply_rr_outbound_attrs called for ALL iBGP reflections (not just when rr_client); RR always adds attrs"
  - "should_reflect() replaces iBGP split horizon entirely; handles non-RR configs correctly (eBGP→always true)"

requirements-completed: [RR-01, RR-02, RR-03, RR-04, RR-05, RR-06]

# Metrics
duration: 30min
completed: 2026-03-19
---

# Phase 7 Plan 01: Route Reflector Summary

**RFC 4456 Route Reflector implemented: OriginatorId/ClusterList attributes, loop prevention, three-case reflection matrix, and effective_bgp_id tiebreaker — 225 tests all green**

## Performance

- **Duration:** ~30 min
- **Started:** 2026-03-19T10:00:00Z
- **Completed:** 2026-03-19T10:30:00Z
- **Tasks:** 3
- **Files modified:** 8

## Accomplishments
- Two new PathAttribute variants (OriginatorId, ClusterList) with full parse/encode support for type 9 and 10
- RFC 4456 §8 loop prevention: routes with own ORIGINATOR_ID or own CLUSTER_ID in CLUSTER_LIST are dropped before adj_rib_in insertion
- should_reflect() replaces iBGP split horizon with the three-case reflection matrix
- apply_rr_outbound_attrs() adds ORIGINATOR_ID on first reflection and prepends CLUSTER_ID on every hop
- eBGP peers never see OriginatorId or ClusterList (stripped in apply_ebgp_outbound_attrs)
- effective_bgp_id() uses ORIGINATOR_ID when present for RFC 4456 §8 tiebreaker in decision process
- 225 tests pass (200 existing + 25 new: 4 attribute, 6 update parser, 2 decision, 11 manager RR)

## Task Commits

Each task was committed atomically:

1. **Task 1: Types, config, and RouteSource extension** - `5d4acfb` (feat)
2. **Task 2: UPDATE parser, encoder, and decision step** - `7e7bce3` (feat)
3. **Task 3: RibManager loop prevention, reflection, and eBGP strip** - `0533db1` (feat)

## Files Created/Modified
- `src/bgp/attributes.rs` - Added OriginatorId(Ipv4Addr), ClusterList(Vec<Ipv4Addr>), attr_type constants 9+10
- `src/config/types.rs` - Added RouterConfig.cluster_id and PeerConfig.rr_client with serde defaults
- `src/rib/types.rs` - Extended RouteSource::Ibgp to carry peer_addr: Ipv4Addr
- `src/bgp/update.rs` - Parse/encode for type 9 and 10; 6 new round-trip tests
- `src/decision/select.rs` - step_bgp_id uses effective_bgp_id(); 2 new tests
- `src/rib/manager.rs` - Loop prevention, should_reflect, apply_rr_outbound_attrs, eBGP strip; 11 new tests
- `src/session.rs` - route_source() extracts peer_addr from peer_info for RouteSource::Ibgp
- `src/policy/mod.rs` - Updated RouteSource::Ibgp call site and RouterConfig test fixtures

## Decisions Made
- RouteSource::Ibgp carries peer_addr to enable reflection source identification without PeerConfig lookup at decision time
- effective_cluster_id() uses router_id as fallback with a warning (safe for single-RR deployments, not for multiple RRs)
- apply_rr_outbound_attrs is called for all iBGP reflections; should_reflect() guards which routes get through
- should_reflect() handles the non-RR case correctly: eBGP source always returns true, so non-RR iBGP configs still work

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added encode/parse for OriginatorId/ClusterList in Task 1**
- **Found during:** Task 1 (PathAttribute enum extension)
- **Issue:** Adding new PathAttribute variants without handling them in `encode_attribute` match caused non-exhaustive pattern compile error, blocking Task 1 test run
- **Fix:** Added OriginatorId and ClusterList encode and parse arms to update.rs (planned for Task 2 but needed for compilation)
- **Files modified:** src/bgp/update.rs
- **Verification:** Compilation succeeded; all 206 Task 1 tests passed
- **Committed in:** 5d4acfb (Task 1 commit)

**2. [Rule 1 - Bug] Python script added spurious rr_client/cluster_id lines in function signatures**
- **Found during:** Task 1 (batch struct field updates)
- **Issue:** Script to add `rr_client: false` after `local_address:` fields also matched function parameter declarations, inserting invalid syntax
- **Fix:** Identified and removed spurious lines from apply_ibgp_outbound_attrs, apply_ebgp_outbound_attrs function bodies
- **Files modified:** src/rib/manager.rs
- **Verification:** Compilation succeeded after removal
- **Committed in:** 5d4acfb (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (1 blocking compile fix, 1 script side-effect bug)
**Impact on plan:** Both fixed automatically. encode/parse pulled forward from Task 2 but no logic changed. No scope creep.

## Issues Encountered
- Session.rs `route_source()` needed to extract peer IP from existing PeerInfo to populate RouteSource::Ibgp.peer_addr — resolved by matching on the already-tracked peer_info.peer_addr field

## Next Phase Readiness
- Phase 7 Plan 01 complete: all 6 RR requirements satisfied and tested
- OpenRouter can now act as an RFC 4456 Route Reflector, eliminating iBGP full-mesh requirement
- Phase 8 (NETCONF/YANG) or Phase 9 (Integration Lab) can proceed

---
*Phase: 07-route-reflector*
*Completed: 2026-03-19*
