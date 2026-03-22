---
phase: 18-capability-negotiation
plan: "01"
subsystem: bgp
tags: [bgp, ipv6, capability, mp-bgp, open-message, graceful-restart]

# Dependency graph
requires:
  - phase: 17-wire-codec
    provides: MP_REACH_NLRI/MP_UNREACH_NLRI wire codec foundation
provides:
  - PeerConfig.enable_ipv6 bool flag for per-peer IPv6 capability control
  - Fsm.advertise_ipv6 field and conditional capability insertion in build_open()
  - IPv6 MultiprotocolExtensions { afi: 2, safi: 1 } in OPEN when enabled
  - GR capability afis extended with (2, 1, false) IPv6 tuple when enabled
affects: [19-rib-tables, 20-fib-sync, 21-peer-transport, 22-containerlab]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - Capability advertisement controlled via per-peer config flag (enable_ipv6: bool)
    - Conditional capability vec construction with mutable vec push pattern
    - serde(default) on new bool fields for backward-compatible TOML config

key-files:
  created: []
  modified:
    - src/config/types.rs
    - src/bgp/fsm.rs
    - src/session.rs
    - src/management/server.rs
    - src/rib/manager.rs
    - tests/session_isolation.rs

key-decisions:
  - "enable_ipv6 defaults false via serde(default) — all existing IPv4-only peers unaffected"
  - "IPv4 MP capability always present at index 0 even when IPv6 enabled — maintains ordering guarantee"
  - "GR AFI tuple list extended (not replaced) when IPv6 enabled — both (1,1,false) and (2,1,false) in GR"

patterns-established:
  - "Pattern 1: build_open() uses mutable caps vec with conditional push — enables clean per-AFI capability insertion"
  - "Pattern 2: Fsm::new() takes advertise_ipv6 as last bool param — follows is_restarting precedent"

requirements-completed: [CAP-01, CAP-03]

# Metrics
duration: 5min
completed: 2026-03-22
---

# Phase 18 Plan 01: Capability Negotiation Summary

**IPv6 unicast MP capability (AFI=2/SAFI=1) and IPv6 GR AFI tuple conditionally advertised in OPEN via per-peer enable_ipv6 config flag**

## Performance

- **Duration:** 5 min
- **Started:** 2026-03-22T05:53:39Z
- **Completed:** 2026-03-22T05:58:47Z
- **Tasks:** 1
- **Files modified:** 6

## Accomplishments
- Added `enable_ipv6: bool` to `PeerConfig` with `#[serde(default)]` for backward-compatible TOML config
- Added `advertise_ipv6: bool` to `Fsm` struct and `Fsm::new()` as 6th parameter
- Refactored `build_open()` to use a mutable `caps` vec with conditional IPv6 capability insertion
- Extended GR `afis` vec with `(2u16, 1u8, false)` when `advertise_ipv6=true` (CAP-03)
- Passed `config.enable_ipv6` to `Fsm::new()` in `session.rs`
- 6 new TDD tests covering all enabled/disabled paths; 383 total tests pass (0 regressions)

## Task Commits

1. **Task 1: Add enable_ipv6 config, advertise_ipv6 on Fsm, conditional IPv6 capability in build_open()** - `8b832a5` (feat)

**Plan metadata:** (docs commit below)

## Files Created/Modified
- `src/config/types.rs` - Added `enable_ipv6: bool` to `PeerConfig`
- `src/bgp/fsm.rs` - Added `advertise_ipv6` field, updated `Fsm::new()`, refactored `build_open()`, 6 new tests + `make_fsm_ipv6()` helper
- `src/session.rs` - Pass `config.enable_ipv6` to `Fsm::new()`
- `src/management/server.rs` - Added `enable_ipv6: false` to gRPC-sourced `PeerConfig` literal
- `src/rib/manager.rs` - Added `enable_ipv6: false` to all `PeerConfig` test struct literals (Rule 3 auto-fix)
- `tests/session_isolation.rs` - Added 6th `false` arg to `Fsm::new()` calls (Rule 3 auto-fix)

## Decisions Made
- `enable_ipv6` defaults to `false` via `serde(default)` — all existing IPv4-only peers and all 377 pre-existing tests unaffected
- IPv4 `MultiprotocolExtensions { afi: 1, safi: 1 }` always present at index 0 even when IPv6 enabled — maintains deterministic capability ordering
- GR AFI list uses `push` not replacement — both `(1,1,false)` and `(2,1,false)` present when IPv6 enabled

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Updated all PeerConfig struct literals and Fsm::new() call sites**
- **Found during:** Task 1 (GREEN phase — compile errors after Fsm::new signature change)
- **Issue:** Adding `advertise_ipv6` to `Fsm::new()` and `enable_ipv6` to `PeerConfig` caused compile failures in `rib/manager.rs` (32 struct literals), `management/server.rs` (1 literal), and `tests/session_isolation.rs` (2 `Fsm::new()` calls)
- **Fix:** Added `enable_ipv6: false` to all `PeerConfig` literals via sed on `stalepath_time:` lines, then manually fixed `management/server.rs` and `session_isolation.rs`
- **Files modified:** src/rib/manager.rs, src/management/server.rs, tests/session_isolation.rs
- **Verification:** `cargo test --lib -p openrouter` passes 383 tests, 0 failures
- **Committed in:** 8b832a5 (Task 1 commit)

---

**Total deviations:** 1 auto-fixed (Rule 3 - blocking)
**Impact on plan:** Necessary mechanical fix for Rust struct completeness. No scope creep.

## Issues Encountered
None beyond the mechanical call-site updates required by Rust's exhaustive struct initialization.

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- CAP-01 and CAP-03 complete: OPEN capability advertisement fully conditional on `enable_ipv6`
- Phase 19 (per-AFI/SAFI RIB tables) can now safely read `PeerConfig.enable_ipv6` to determine which route families to track per peer
- All 377 pre-existing tests preserved; 6 new tests validate enabled/disabled paths

## Self-Check: PASSED

- src/config/types.rs: FOUND
- src/bgp/fsm.rs: FOUND
- src/session.rs: FOUND
- commit 8b832a5: FOUND

---
*Phase: 18-capability-negotiation*
*Completed: 2026-03-22*
