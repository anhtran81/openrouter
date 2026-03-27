---
phase: 29-path-diversity
plan: "01"
subsystem: bgp
tags: [rfc7911, add-path, bgp-capabilities, nlri, path-id, fsm, session-negotiation]

# Dependency graph
requires:
  - phase: 25-bfd-ecmp
    provides: FSM infrastructure, PeerInfo struct, session state machinery
provides:
  - Capability::AddPath codec (encode/decode, code 69, send_receive direction bits)
  - parse_nlri_list_with_path_id / parse_nlri_list_v6_with_path_id for wire decoding
  - parse_update_add_path dispatcher for UPDATE messages with path IDs
  - PeerConfig add_path_send/receive config fields
  - FSM build_open Add-Path capability advertisement
  - Session negotiation: peer_add_path_recv_ipv4/v6 tracking in SessionState
  - PeerInfo add-path negotiated direction fields (4 bools)
affects: [30-path-selection, 31-adj-rib-in-add-path, 32-update-generation]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "RFC 7911 Add-Path: 4-byte path_id prepended to each NLRI in wire format"
    - "Capability direction encoding: 1=receive, 2=send, 3=both (bitfield)"
    - "Session negotiation: local config AND peer capability must agree on direction"
    - "parse_update_add_path dispatched when session_state.peer_add_path_recv_ipv4 is true"

key-files:
  created: []
  modified:
    - src/bgp/capabilities.rs
    - src/bgp/update.rs
    - src/bgp/fsm.rs
    - src/config/types.rs
    - src/rib/types.rs
    - src/session.rs
    - src/rib/manager.rs
    - src/peer_manager.rs
    - src/config/persistence.rs
    - src/management/server.rs
    - src/decision/select.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs
    - src/rib/adj_rib_in.rs
    - src/rib/adj_rib_in_v6.rs
    - src/rib/adj_rib_out.rs
    - src/rib/adj_rib_out_v6.rs
    - src/rib/loc_rib.rs
    - src/rib/loc_rib_v6.rs

key-decisions:
  - "RFC 7911 Add-Path direction bits: 1=receive, 2=send, 3=both — stored as u8 in (AFI, SAFI, dir) tuples"
  - "ParsedUpdate extended with nlri_add_path/withdrawn_add_path fields; #[derive(Default)] added for forward compatibility"
  - "Session negotiation: local must advertise receive AND peer must advertise send to set peer_add_path_recv_ipv4"
  - "parse_update_add_path dispatched based on negotiated session state, not capability presence alone"

patterns-established:
  - "Capability codec pattern: parse arm in match on code byte, encode arm in encode_capabilities()"
  - "PeerInfo/SessionState bools track negotiated (not advertised) add-path directions"

requirements-completed: [APATH-01, APATH-03]

# Metrics
duration: 90min
completed: 2026-03-27
---

# Phase 29 Plan 01: Add-Path Wire Foundation Summary

**RFC 7911 Add-Path capability codec (code 69), IPv4/IPv6 NLRI-with-path-ID decoders, FSM OPEN advertisement, and session negotiation tracking for BGP multi-path wire protocol**

## Performance

- **Duration:** ~90 min
- **Started:** 2026-03-27T06:00:00Z
- **Completed:** 2026-03-27T08:07:42Z
- **Tasks:** 2
- **Files modified:** 19

## Accomplishments
- Implemented RFC 7911 Add-Path capability (code 69) with full encode/decode including multi-entry AFI/SAFI tuples and direction bits (1=receive, 2=send, 3=both)
- Added parse_nlri_list_with_path_id and parse_nlri_list_v6_with_path_id for IPv4/IPv6 NLRI wire decoding with 4-byte path IDs
- Extended PeerConfig with add_path_send/add_path_receive config fields; extended PeerInfo with 4 negotiated direction bools
- FSM build_open() emits Capability::AddPath based on local config; session.rs negotiates direction and sets peer_add_path_recv_ipv4/v6
- parse_update_add_path dispatched when peer_add_path_recv_ipv4 is true; entire test suite grows from 636 to 640 tests (all passing)

## Task Commits

Each task was committed atomically:

1. **Task 1: Capability::AddPath codec, NLRI-with-path-ID decoders, PeerConfig fields** - `4f702a81` (feat)
2. **Task 2: FSM Add-Path capability advertisement and session negotiation tracking** - `e2896133` (feat)

## Files Created/Modified
- `src/bgp/capabilities.rs` - AddPath variant in Capability enum, parse/encode arms, 4 codec tests
- `src/bgp/update.rs` - ParsedUpdate add_path fields, parse_nlri_list_with_path_id, parse_update_add_path, 6 new tests
- `src/bgp/fsm.rs` - add_path_send/receive fields, Fsm::new() expanded to 10 params, build_open Add-Path emission, 4 new tests
- `src/config/types.rs` - PeerConfig add_path_send/receive fields
- `src/rib/types.rs` - PeerInfo 4 add-path direction bools
- `src/session.rs` - SessionState peer_add_path fields, negotiation on ReportSessionEstablished, update dispatch
- `src/rib/manager.rs` - Updated all PeerInfo/PeerConfig construction sites (16+ locations)
- All other RIB/policy/decision files - Updated PeerInfo construction for new fields

## Decisions Made
- RFC 7911 direction encoding: 1=receive, 2=send, 3=both encoded as u8 in (AFI u16, SAFI u8, dir u8) tuples
- Session negotiation requires mutual agreement: local receive config AND peer sends send capability (or vice versa)
- `#[derive(Default)]` added to ParsedUpdate enabling `..Default::default()` in future struct updates
- parse_update_add_path is a full duplicate of parse_update using the path-ID parsers rather than inlining a flag

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 2 - Missing Critical] Added #[derive(Default)] to ParsedUpdate**
- **Found during:** Task 1 (NLRI decoder implementation)
- **Issue:** Adding new fields to ParsedUpdate broke 50+ inline struct constructions across the codebase
- **Fix:** Added #[derive(Default)] and updated all construction sites to include new fields
- **Files modified:** src/bgp/update.rs, src/rib/manager.rs, and 15+ other files
- **Verification:** All 640 tests pass
- **Committed in:** 4f702a81 (Task 1 commit)

**2. [Rule 1 - Bug] Fixed make_peer_info_with_role() missing add-path fields**
- **Found during:** Task 2 (test compilation)
- **Issue:** make_peer_info_with_role in manager.rs used `peer_bgp_role: role` (not `None`) so Python script missed it
- **Fix:** Manually added 4 add-path bools to that function
- **Files modified:** src/rib/manager.rs
- **Verification:** E0063 error resolved, tests pass
- **Committed in:** e2896133 (Task 2 commit)

**3. [Rule 1 - Bug] Fixed missing Capability import in new fsm.rs tests**
- **Found during:** Task 2 (test compilation)
- **Issue:** New build_open tests used Capability::AddPath without local use import
- **Fix:** Added `use crate::bgp::capabilities::Capability;` to each of the 4 new test functions
- **Files modified:** src/bgp/fsm.rs
- **Verification:** E0433 errors resolved, tests pass
- **Committed in:** e2896133 (Task 2 commit)

---

**Total deviations:** 3 auto-fixed (1 missing critical, 2 bugs)
**Impact on plan:** All auto-fixes were necessary for compilation correctness. No scope creep.

## Issues Encountered
- Large struct extension cascaded to 19 files requiring PeerInfo/PeerConfig updates — handled systematically with Python scripts plus manual fixes for edge cases

## Next Phase Readiness
- Wire foundation complete: Add-Path capability advertised, received, negotiated, and tracked in session state
- Ready for Phase 30: Add-Path path selection logic using PeerInfo.peer_add_path_recv_ipv4 to route with path IDs
- parse_update_add_path already dispatched when negotiation succeeds — RIB integration can begin immediately

## Self-Check: PASSED

All key files verified present. Both task commits (4f702a81, e2896133) confirmed in git log.

---
*Phase: 29-path-diversity*
*Completed: 2026-03-27*
