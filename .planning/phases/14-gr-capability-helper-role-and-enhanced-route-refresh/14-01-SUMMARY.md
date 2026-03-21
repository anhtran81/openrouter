---
phase: 14-gr-capability-helper-role-and-enhanced-route-refresh
plan: 01
subsystem: bgp
tags: [graceful-restart, enhanced-route-refresh, capabilities, bgp-open, rfc4724, rfc7313, peer-info, rib]

# Dependency graph
requires:
  - phase: 13-tcp-md5-authentication
    provides: socket2 listener infrastructure and TCP-MD5 auth foundation
provides:
  - GracefulRestart (code 64) capability: parse, encode, advertise in OPEN
  - EnhancedRouteRefresh (code 70) capability: parse, encode, advertise in OPEN
  - RouterConfig.restart_time field (Option<u16>)
  - PeerConfig.stalepath_time field (Option<u64>)
  - PeerInfo.peer_supports_gr and peer_supports_enhanced_route_refresh fields
  - Route.is_stale field (bool, defaults false)
  - AdjRibIn.mark_peer_stale, clear_peer_stale, stale_count_for_peer methods
affects:
  - phase 14 plan 02 (GR helper RibManager: consumes stalepath_time, mark_peer_stale, clear_peer_stale)
  - phase 14 plan 03 (Containerlab GR validation: uses peer_supports_gr from PeerInfo)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "GR capability code 64 MUST appear before ERR code 70 in OPEN (FRR bug #16126 mitigation)"
    - "Route.is_stale initialized false everywhere; only stale marking methods mutate it"
    - "PeerInfo fields derived from parsed OPEN capabilities at session establishment"

key-files:
  created: []
  modified:
    - src/bgp/capabilities.rs
    - src/bgp/fsm.rs
    - src/config/types.rs
    - src/rib/types.rs
    - src/rib/adj_rib_in.rs
    - src/session.rs
    - src/peer_manager.rs
    - src/management/server.rs
    - src/rib/manager.rs
    - src/decision/select.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs
    - src/rib/loc_rib.rs
    - src/rib/adj_rib_out.rs

key-decisions:
  - "restart_time=120s hardcoded in build_open for Phase 14 (helper role); Phase 15 reads from config for restarting speaker role"
  - "restart_state=false in OPEN because OpenRouter acts as GR helper, not a restarting speaker"
  - "afis=[(1,1,false)] in GR capability: IPv4 unicast only, forwarding not preserved (helper)"
  - "stalepath_time on PeerConfig overrides router-level default (consumed by Plan 02)"
  - "Code 64 before code 70 order enforced in build_open to work around FRR bug #16126"

patterns-established:
  - "Capability parsing: add new code match arm in parse_capabilities() and encode_capabilities()"
  - "PeerInfo GR fields set from peer_open.capabilities at session establishment in both session.rs and peer_manager.rs"
  - "All Route construction sites use is_stale: false; only stale marking methods mutate the field"

requirements-completed: [GR-01, GR-14]

# Metrics
duration: 25min
completed: 2026-03-21
---

# Phase 14 Plan 01: GR Capability Foundation Summary

**RFC 4724 GR capability (code 64) and RFC 7313 Enhanced Route Refresh (code 70) added to capability system with parse/encode, OPEN advertisement, config fields, Route.is_stale, and AdjRibIn stale marking methods**

## Performance

- **Duration:** ~25 min
- **Started:** 2026-03-21T00:00:00Z
- **Completed:** 2026-03-21T00:25:00Z
- **Tasks:** 2
- **Files modified:** 14

## Accomplishments

- GR capability (code 64) fully parsed (with restart_state R bit and per-AFI forwarding flags) and encoded per RFC 4724 section 3
- Enhanced Route Refresh (code 70) parsed/encoded as zero-length capability per RFC 7313
- build_open now advertises GR + ERR after RouteRefresh, with code 64 before code 70 (FRR bug #16126 mitigation)
- Route.is_stale field added; AdjRibIn gains mark_peer_stale, clear_peer_stale, stale_count_for_peer — foundation for GR stale retention in Plan 02
- Config extended with stalepath_time (PeerConfig) and restart_time (RouterConfig)
- PeerInfo tracks peer_supports_gr and peer_supports_enhanced_route_refresh from OPEN parsing

## Task Commits

1. **Task 1: GR and ERR capability encoding, parsing, config, and build_open** - `d87aa9d` (feat)
2. **Task 2: Route is_stale field and AdjRibIn stale marking methods** - `dd0ca23` (feat)

## Files Created/Modified

- `src/bgp/capabilities.rs` - Added GracefulRestart + EnhancedRouteRefresh enum variants, parse/encode arms, 8 new tests
- `src/bgp/fsm.rs` - build_open appends GR (restart_time=120, helper) and ERR after RouteRefresh; 2 new tests
- `src/config/types.rs` - Added stalepath_time to PeerConfig, restart_time to RouterConfig; 4 new tests
- `src/rib/types.rs` - Added is_stale to Route struct; updated make_peer_info with gr fields
- `src/rib/adj_rib_in.rs` - Added mark_peer_stale, clear_peer_stale, stale_count_for_peer; 5 new tests
- `src/session.rs` - PeerInfo construction now sets peer_supports_gr and peer_supports_enhanced_route_refresh
- `src/peer_manager.rs` - Same as session.rs (dual code path)
- `src/management/server.rs` - gRPC proto-to-config converter updated with new fields
- `src/rib/manager.rs`, `src/decision/select.rs`, `src/policy/mod.rs`, `src/policy/route_map.rs`, `src/rib/loc_rib.rs`, `src/rib/adj_rib_out.rs` - Updated PeerInfo and Route construction sites

## Decisions Made

- restart_time hardcoded to 120 in build_open (helper role; Plan 15 adds restarting speaker with config-read restart_time)
- restart_state=false in OPEN because this router acts as GR helper, not a restarting speaker
- Code 64 before code 70 ordering enforced in build_open to mitigate FRR bug #16126

## Deviations from Plan

**1. [Rule 1 - Bug] Fixed test data: param_len byte was 10 instead of 8 in GR parse tests**
- **Found during:** Task 1 (test execution)
- **Issue:** test_gr_capability_parsed and test_gr_capability_with_restart_bit had param_len=10 but only 8 bytes of inner capability data, causing Truncated error
- **Fix:** Corrected param_len to 8 in both tests
- **Files modified:** src/bgp/capabilities.rs
- **Committed in:** d87aa9d (Task 1 commit)

**2. [Rule 2 - Missing Critical] Updated management/server.rs gRPC converter for new config fields**
- **Found during:** Task 1 (compilation)
- **Issue:** src/management/server.rs builds RouterConfig and PeerConfig structs manually; new fields caused compile error
- **Fix:** Added stalepath_time: None and restart_time: None to the gRPC-to-config converter
- **Files modified:** src/management/server.rs
- **Committed in:** d87aa9d (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (1 bug in test data, 1 missing critical field)
**Impact on plan:** Both auto-fixes essential for correctness. No scope creep.

## Issues Encountered

- Many PeerInfo/RouterConfig/Route construction sites across 14 files required updating due to new fields. Used `sed` for bulk updates with targeted patterns, then verified with `cargo test --lib`.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- Plan 02 can now use stalepath_time from config and the adj_rib_in stale marking methods to implement GR helper RibManager behavior
- peer_supports_gr field in PeerInfo available for session-down handling logic
- All 328 tests pass, 0 failures

---
*Phase: 14-gr-capability-helper-role-and-enhanced-route-refresh*
*Completed: 2026-03-21*
