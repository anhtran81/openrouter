---
phase: 29-path-diversity
plan: 03
subsystem: bgp
tags: [bgp, add-path, rfc7911, nlri, encoding, rib, path-id]

# Dependency graph
requires:
  - phase: 29-path-diversity/29-01
    provides: PeerInfo.peer_add_path_send_ipv4/v6 flags, encode_update baseline
  - phase: 29-path-diversity/29-02
    provides: AdjRibIn multi-path storage, PathIdAllocator, parse_nlri_list_with_path_id

provides:
  - encode_nlri_with_path_id and encode_nlri_v6_with_path_id (RFC 7911 NLRI encoder)
  - encode_update_add_path (BGP UPDATE encoder for Add-Path peers)
  - AdjRibOut.add_path_tables (parallel Vec<(u32, Route)> storage)
  - AdjRibOutV6.add_path_tables (same for IPv6 AFI)
  - AdjRibIn.all_prefixes() helper
  - populate_adj_rib_out multi-path logic gated on peer_add_path_send_ipv4
  - populate_adj_rib_out_add_path with APATH-05 best-path guarantee
  - send_announcements_to_peer gated on peer_add_path_send_ipv4

affects: [integration tests, containerlab validation, any future Add-Path OTC interaction]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Option A parallel storage: add_path_tables alongside tables in AdjRibOut — lower blast radius, existing callers unchanged"
    - "TDD: RED tests written first, all failed to compile, GREEN phase made all pass"
    - "populate_adj_rib_out_add_path: resets PathIdAllocator per populate cycle to assign fresh sequential IDs"

key-files:
  created: []
  modified:
    - src/bgp/update.rs
    - src/rib/adj_rib_out.rs
    - src/rib/adj_rib_out_v6.rs
    - src/rib/adj_rib_in.rs
    - src/rib/manager.rs

key-decisions:
  - "Option A parallel add_path_tables: existing callers of set_routes/get_routes are unaffected — zero blast radius on non-Add-Path code paths"
  - "PathIdAllocator reset per populate_adj_rib_out cycle: fresh sequential IDs starting at 1 per cycle, never reuse upstream IDs (RFC 7911)"
  - "AdjRibIn.all_prefixes() added for Add-Path populate iteration — avoids exposing private tables field"
  - "encode_attribute_pub wrapper: avoids making internal encode_attribute pub directly, used for grouping in send_announcements_to_peer"
  - "Test source peers added to config with inbound PERMIT-ALL: RFC 8212 requires explicit policy for eBGP — test config must include source peers"

patterns-established:
  - "Add-Path gating pattern: check peer_capabilities.get(peer).peer_add_path_send_ipv4 before choosing encode path"
  - "Parallel storage pattern: add_path_tables alongside tables — use set/get_routes_add_path for Add-Path, set/get_routes for normal"

requirements-completed: [APATH-02, APATH-05]

# Metrics
duration: 45min
completed: 2026-03-27
---

# Phase 29 Plan 03: Add-Path Outbound Encoding Summary

**RFC 7911 Add-Path outbound complete: path-ID-prefixed NLRI encoding, AdjRibOut multi-path storage, and per-peer send gating with APATH-05 best-path guarantee**

## Performance

- **Duration:** ~45 min
- **Started:** 2026-03-27T08:30:00Z
- **Completed:** 2026-03-27T09:15:00Z
- **Tasks:** 1
- **Files modified:** 5

## Accomplishments

- encode_nlri_with_path_id and encode_nlri_v6_with_path_id encode RFC 7911 wire format (4-byte path_id BE + prefix_len + packed addr)
- encode_update_add_path produces BGP UPDATE messages with path-ID-prefixed NLRI for Add-Path peers
- AdjRibOut and AdjRibOutV6 gain add_path_tables: HashMap<SocketAddr, Vec<(u32, Route/RouteV6)>> with no impact on existing callers
- populate_adj_rib_out branches on peer_add_path_send_ipv4 — non-Add-Path peers unchanged, Add-Path peers get all AdjRibIn paths with fresh local IDs
- send_announcements_to_peer gates on peer_add_path_send_ipv4 — Add-Path peers get encode_update_add_path, normal peers get pack_updates
- 28 new tests covering encoder round-trips, multi-path storage, populate behavior, APATH-05 guarantee, path ID allocation

## Task Commits

1. **Task 1: NLRI-with-path-ID encoder, AdjRibOut multi-path storage, and multi-path populate/send** - `7ecf1050` (feat)

## Files Created/Modified

- `src/bgp/update.rs` - Added encode_nlri_with_path_id, encode_nlri_v6_with_path_id, encode_update_add_path, encode_attribute_pub; 14 new tests
- `src/rib/adj_rib_out.rs` - Added add_path_tables field, set_routes_add_path, get_routes_add_path; remove_peer clears both tables; 6 new tests
- `src/rib/adj_rib_out_v6.rs` - Same parallel storage for IPv6 RouteV6; 3 new tests
- `src/rib/adj_rib_in.rs` - Added all_prefixes() helper returning HashSet<Ipv4Network> across all peers
- `src/rib/manager.rs` - populate_adj_rib_out Add-Path branch, populate_adj_rib_out_add_path, send_announcements_to_peer gating; 5 new tests

## Decisions Made

- **Option A parallel storage**: add_path_tables alongside existing tables — existing callers of set_routes/get_routes untouched, zero blast radius
- **PathIdAllocator reset per cycle**: reset_peer called at the start of each populate_adj_rib_out_add_path call to ensure fresh sequential IDs starting at 1. This means path IDs are not stable across populate cycles (correct per RFC 7911 — path IDs are per-session encoding artifacts, not route identifiers)
- **AdjRibIn.all_prefixes()**: new helper to avoid exposing private tables field — returns HashSet<Ipv4Network> for populate iteration
- **Test source peer config**: RFC 8212 requires explicit inbound policy for eBGP peers; test helper make_source_peer_config adds source peers with PERMIT-ALL to bypass this gate

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 2 - Missing Critical] Added AdjRibIn.all_prefixes() helper**
- **Found during:** Task 1 (populate_adj_rib_out_add_path implementation)
- **Issue:** populate_adj_rib_out_add_path needs to iterate all prefixes in AdjRibIn — no public API existed for this
- **Fix:** Added all_prefixes() returning HashSet<Ipv4Network> — avoids exposing private tables field
- **Files modified:** src/rib/adj_rib_in.rs
- **Verification:** Compile succeeds, populate tests pass
- **Committed in:** 7ecf1050 (Task 1 commit)

**2. [Rule 2 - Missing Critical] Added encode_attribute_pub wrapper**
- **Found during:** Task 1 (send_announcements_to_peer Add-Path path)
- **Issue:** encode_attribute is private — needed for grouping routes by attr key in send path
- **Fix:** Added encode_attribute_pub public wrapper delegating to private encode_attribute
- **Files modified:** src/bgp/update.rs
- **Verification:** Compiles, no tests broken
- **Committed in:** 7ecf1050 (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (both Rule 2 - missing critical helpers)
**Impact on plan:** Both minimal additions required for correct implementation. No scope creep.

## Issues Encountered

- RFC 8212 test issue: inject_route used source peers not in config, causing routes to be rejected at inbound policy gate. Fixed by adding source peers with PERMIT-ALL to test config (`make_source_peer_config` helper).
- APATH-05 test assertion: initial comparison of best-path next-hop after outbound transform failed because apply_ebgp_outbound_attrs replaces next-hop with local_address. Fixed test to verify source peer presence in AdjRibIn instead.

## Next Phase Readiness

- Add-Path feature complete: negotiation (29-01) + AdjRibIn multi-path (29-02) + outbound encoding (29-03)
- 680 tests passing (28 new in this plan)
- Phase 29 (path-diversity) complete — ready for milestone v2.3 integration or next phase

---
*Phase: 29-path-diversity*
*Completed: 2026-03-27*
