---
phase: 29-path-diversity
plan: "02"
subsystem: bgp
tags: [rfc7911, add-path, adj-rib-in, path-id, multi-path, rib-manager]

# Dependency graph
requires:
  - phase: 29-path-diversity plan 01
    provides: PeerInfo add-path direction bools, ParsedUpdate nlri_add_path/withdrawn_add_path fields, session negotiation
  - phase: 28-origin-security
    provides: RPKI VRP validation infrastructure in handle_update
provides:
  - PathIdAllocator struct for per-(peer,AFI,SAFI) monotonic ID generation (path_id.rs)
  - AdjRibIn with (Ipv4Addr, u8, u32) inner key supporting multi-path storage
  - AdjRibInV6 with (Ipv6Addr, u8, u32) inner key supporting multi-path storage
  - insert_with_path_id / withdraw_path / withdraw_all_paths on both RIB structs
  - RibManager processes nlri_add_path / withdrawn_add_path from ParsedUpdate
  - PathIdAllocator reset on peer session teardown
affects: [29-03, 30-path-selection]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "AdjRibIn 3-tuple key: (network_addr, prefix_len, path_id) — path_id=0 for non-Add-Path"
    - "insert/withdraw wrappers delegate to insert_with_path_id/withdraw_all_paths for backward compat"
    - "routes_for_prefix returns (SocketAddr, u32, &Route) — path_id included for future AdjRibOut wiring"
    - "peer_routes returns (Ipv4Network, u32, &Route) — path_id included for teardown tracking"
    - "PathIdAllocator: per-(peer,AFI,SAFI) HashMap, counters reset on peer teardown"

key-files:
  created:
    - src/rib/path_id.rs
  modified:
    - src/rib/adj_rib_in.rs
    - src/rib/adj_rib_in_v6.rs
    - src/rib/mod.rs
    - src/rib/manager.rs

key-decisions:
  - "routes_for_prefix/peer_routes return types extended with path_id u32 — callers updated to ignore with _path_id"
  - "withdraw() wrapper calls withdraw_all_paths (non-Add-Path backward compat); withdraw_path for RFC 7911 specific removal"
  - "Add-Path NLRI processing (section 2b) shares full policy pipeline with standard NLRI — no policy bypass"
  - "path_id_allocator.reset_peer called in handle_peer_down_non_gr only — GR path defers reset until stalepath expiry"

patterns-established:
  - "3-tuple RIB key pattern: (addr, len, path_id) — extend existing 2-tuple with path dimension"
  - "Backward compat wrappers: old callers unchanged, new callers use _with_path_id variants"

requirements-completed: [APATH-04, APATH-06]

# Metrics
duration: 11min
completed: 2026-03-27
---

# Phase 29 Plan 02: AdjRibIn Multi-Path Key and RibManager Add-Path Wiring Summary

**AdjRibIn/AdjRibInV6 extended to (addr, prefix_len, path_id) 3-tuple key with PathIdAllocator and full RibManager Add-Path insert/withdraw pipeline**

## Performance

- **Duration:** ~11 min
- **Started:** 2026-03-27T08:10:21Z
- **Completed:** 2026-03-27T08:20:56Z
- **Tasks:** 2
- **Files modified:** 5

## Accomplishments
- Created PathIdAllocator (src/rib/path_id.rs): per-(peer,AFI,SAFI) monotonic IDs starting at 1, reset on teardown, 6 tests
- Extended AdjRibIn/AdjRibInV6 inner key from (addr, len) to (addr, len, path_id) enabling multi-path storage per-prefix
- Added insert_with_path_id, withdraw_path, withdraw_all_paths to both structs; old insert/withdraw are backward-compat wrappers
- Updated all caller sites in manager.rs to destructure new (peer, path_id, route) tuples
- Added section 1b (Add-Path withdrawals) and section 2b (Add-Path NLRI with full policy pipeline) to handle_update()
- PathIdAllocator added to RibManager struct, reset on session teardown
- 19 new tests (6 PathIdAllocator + 8 AdjRibIn add-path + 5 AdjRibInV6 add-path); full suite: 659 passing

## Task Commits

Each task was committed atomically:

1. **Task 1: PathIdAllocator and AdjRibIn/AdjRibInV6 key change to (addr, prefix_len, path_id)** - `884e4f1f` (feat)
2. **Task 2: RibManager wiring for Add-Path insert/withdraw and PathIdAllocator ownership** - `d15cbd85` (feat)

## Files Created/Modified
- `src/rib/path_id.rs` - PathIdAllocator struct with per-(peer,AFI,SAFI) monotonic ID counters and reset_peer
- `src/rib/adj_rib_in.rs` - 3-tuple key, insert_with_path_id, withdraw_path, withdraw_all_paths, updated return types, 8 new tests
- `src/rib/adj_rib_in_v6.rs` - Same changes for IPv6, 5 new tests
- `src/rib/mod.rs` - Added pub mod path_id
- `src/rib/manager.rs` - PathIdAllocator field + constructor init, sections 1b+2b in handle_update, reset_peer on teardown, all caller destructuring updated

## Decisions Made
- `routes_for_prefix` and `peer_routes` return types now include `path_id` as second tuple element — callers in the decision process ignore it with `_path_id` since best-path selection operates on Route attributes, not IDs
- `withdraw()` wrapper calls `withdraw_all_paths` for backward compat (non-Add-Path peers remove all paths on any withdrawal)
- Add-Path NLRI in section 2b shares the identical policy pipeline (RPKI, RFC 8212 inbound policy, LOCAL_PREF normalization, RR loop prevention) — no policy bypass
- `path_id_allocator.reset_peer` placed only in `handle_peer_down_non_gr` — the GR path defers route removal until stalepath timer expiry, so IDs are implicitly cleaned up when that path eventually calls `handle_peer_down_non_gr`

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed 8 manager.rs call sites for changed routes_for_prefix/peer_routes return types**
- **Found during:** Task 1 (compile after key change)
- **Issue:** All callers used `(_, r)` or `(prefix, _)` destructuring; new 3-tuple required `(_, _path_id, r)` etc.
- **Fix:** Updated all 8 production call sites and 6 test call sites in manager.rs
- **Files modified:** src/rib/manager.rs
- **Verification:** cargo build passes clean; 659 tests passing
- **Committed in:** 884e4f1f (Task 1 commit)

---

**Total deviations:** 1 auto-fixed (1 bug — cascading type change)
**Impact on plan:** Necessary compiler fix from the key-type change. No scope creep.

## Issues Encountered
- The ParsedUpdate struct has only IPv4 Add-Path fields (nlri_add_path/withdrawn_add_path). The plan mentioned IPv6 Add-Path fields (withdrawn_v6_add_path, nlri_v6_add_path) but these were not created in plan 29-01. IPv6 Add-Path wiring is deferred to when those ParsedUpdate fields are added.

## Next Phase Readiness
- Multi-path storage complete: Add-Path peers can have multiple routes per prefix in Adj-RIB-In
- PathIdAllocator available for plan 29-03 (AdjRibOut Add-Path encoding — will use next_id to assign outbound path IDs)
- Decision process (select_best) runs against all path_id variants for a prefix — best-path selection already works correctly
- Non-Add-Path peers use path_id=0 and are completely unaffected by key change

## Self-Check: PASSED

Files verified:
- src/rib/path_id.rs: exists with PathIdAllocator
- src/rib/adj_rib_in.rs: contains "Ipv4Addr, u8, u32" and "insert_with_path_id"
- src/rib/adj_rib_in_v6.rs: contains "Ipv6Addr, u8, u32" and "insert_with_path_id"
- src/rib/manager.rs: contains "PathIdAllocator", "path_id_allocator", "nlri_add_path", "withdrawn_add_path", "reset_peer"

Commits verified:
- 884e4f1f: feat(29-02): PathIdAllocator, AdjRibIn/V6 3-tuple key, multi-path storage
- d15cbd85: feat(29-02): RibManager Add-Path insert/withdraw wiring and PathIdAllocator ownership

---
*Phase: 29-path-diversity*
*Completed: 2026-03-27*
