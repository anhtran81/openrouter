---
phase: 02-update-parsing-and-rib-pipeline
plan: "02"
subsystem: rib
tags: [bgp, rib, routing-table, adj-rib-in, loc-rib, adj-rib-out, rust, ipnetwork]

requires:
  - phase: 02-01
    provides: PathAttribute, AsPath, AsPathSegment, Origin types from bgp::attributes

provides:
  - Route struct with prefix, attributes, source, peer_info, received_at and helper methods
  - RouteSource enum (Ebgp/Ibgp) with is_ebgp() helper
  - PeerInfo struct with peer_addr, bgp_id, remote_as
  - AdjRibIn: per-peer raw route storage with insert, withdraw, routes_for_prefix, peer_routes, remove_peer
  - LocRib: best-path per prefix with insert_best, remove, best_for_prefix, all_routes
  - AdjRibOut: per-peer outbound routes with set_routes, get_routes, remove_peer
  - src/rib/ module accessible from lib.rs

affects:
  - 02-03 (decision process needs AdjRibIn and LocRib types)
  - 02-04 (RIB manager actor will own all three tables)

tech-stack:
  added: []
  patterns:
    - "HashMap<SocketAddr, HashMap<(Ipv4Addr, u8), Route>> for per-peer prefix storage in AdjRibIn"
    - "HashMap<Ipv4Network, Route> for LocRib (Ipv4Network is Hash+Eq in ipnetwork 0.20)"
    - "Route helper methods extract specific PathAttribute variants via iteration (no indexing)"

key-files:
  created:
    - src/rib/mod.rs
    - src/rib/types.rs
    - src/rib/adj_rib_in.rs
    - src/rib/loc_rib.rs
    - src/rib/adj_rib_out.rs
  modified:
    - src/lib.rs

key-decisions:
  - "HashMap<(Ipv4Addr, u8), Route> chosen over iptrie for AdjRibIn inner table — avoids API uncertainty, correct at lab scale"
  - "HashMap<Ipv4Network, Route> for LocRib — Ipv4Network implements Hash+Eq in ipnetwork 0.20, no key reconstruction needed"
  - "eBGP local_pref always returns 100 regardless of LOCAL_PREF attribute — attribute is not meaningful for eBGP"
  - "neighboring_as returns None when AS_PATH begins with AS_SET — cannot determine neighboring AS from a set"

patterns-established:
  - "TDD: tests written in same file as types, not in separate test files"
  - "Route helper methods scan self.attributes with for/match — simple O(n) but clear intent"
  - "Per-peer table isolation: outer HashMap keyed by SocketAddr, independent inner tables"

requirements-completed:
  - RTE-05

duration: 2min
completed: "2026-03-19"
---

# Phase 2 Plan 02: RIB Tables Summary

**Three BGP RIB tables implemented in Rust: AdjRibIn (per-peer), LocRib (best-path), and AdjRibOut (outbound), with 28 unit tests covering isolation, withdrawal, and best-path replacement**

## Performance

- **Duration:** 2 min
- **Started:** 2026-03-19T07:14:18Z
- **Completed:** 2026-03-19T07:16:45Z
- **Tasks:** 2
- **Files modified:** 6

## Accomplishments

- Route, RouteSource, PeerInfo types with all helper methods (local_pref, med, next_hop, origin, as_path, neighboring_as)
- AdjRibIn with per-peer isolation: two peers' tables are fully independent, withdrawal removes complete entry
- LocRib with single best-path per prefix: insert_best replaces, remove clears, all_routes iterates
- AdjRibOut with per-peer outbound route sets: set/get/remove_peer API

## Task Commits

Each task was committed atomically:

1. **Task 1: Define RIB types** - `49d0101` (feat)
2. **Task 2: Implement AdjRibIn, LocRib, AdjRibOut** - `901a16d` (feat)

## Files Created/Modified

- `src/rib/mod.rs` - Module definition, re-exports all public types
- `src/rib/types.rs` - Route, RouteSource, PeerInfo structs with helper methods and 11 unit tests
- `src/rib/adj_rib_in.rs` - AdjRibIn implementation with 7 unit tests
- `src/rib/loc_rib.rs` - LocRib implementation with 5 unit tests
- `src/rib/adj_rib_out.rs` - AdjRibOut implementation with 5 unit tests
- `src/lib.rs` - Added `pub mod rib;`

## Decisions Made

- `HashMap<(Ipv4Addr, u8), Route>` chosen for AdjRibIn inner table over iptrie — avoids API uncertainty from research open question while remaining correct at lab scale
- `HashMap<Ipv4Network, Route>` for LocRib — Ipv4Network implements Hash+Eq in ipnetwork 0.20, making direct use as key simpler than (Ipv4Addr, u8) reconstruction
- eBGP local_pref always returns 100 regardless of LOCAL_PREF attribute — the attribute is not meaningful on eBGP sessions
- neighboring_as returns None when AS_PATH begins with AS_SET — per plan specification

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## Next Phase Readiness

- All three RIB table types are ready for Plan 03 (decision process)
- Route helpers expose all data needed for RFC 4271 §9.1.2 decision algorithm
- AdjRibIn.routes_for_prefix returns all candidate routes for a given prefix, which the decision process will rank

---
*Phase: 02-update-parsing-and-rib-pipeline*
*Completed: 2026-03-19*
