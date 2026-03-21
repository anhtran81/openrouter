---
phase: 15-gr-restarting-speaker-and-notification-gr
plan: "01"
subsystem: bgp-graceful-restart
tags: [gr, graceful-restart, rfc-4724, rfc-8538, restarting-speaker, hard-reset]
dependency_graph:
  requires: []
  provides: [gr-restarting-speaker-foundation, hard-reset-capability, selection-deferral-config]
  affects: [bgp-open-encoding, fsm-construction, config-parsing, signal-handling]
tech_stack:
  added: [tokio-signal-unix, gr-state-file]
  patterns: [tdd-red-green, serde-skip-fields, signal-handling-tokio-select]
key_files:
  created:
    - src/gr_state.rs
  modified:
    - src/config/types.rs
    - src/main.rs
    - src/bgp/fsm.rs
    - src/bgp/capabilities.rs
    - src/bgp/messages.rs
    - src/session.rs
    - src/management/server.rs
    - src/lib.rs
    - src/policy/mod.rs
    - src/rib/manager.rs
    - tests/session_isolation.rs
decisions:
  - "gr_state module instead of inline in main.rs: allows unit testing detect_restart() without tokio::main complexity"
  - "is_restarting uses serde(skip): not deserialized from TOML, set programmatically after config parse"
  - "HardReset advertised after EnhancedRouteRefresh in build_open: extends existing ordering without disrupting code-64-before-code-70 invariant"
metrics:
  duration: "6 min"
  completed: "2026-03-21T05:18:26Z"
  tasks: 2
  files: 11
---

# Phase 15 Plan 01: Restart Detection, R Bit, Hard Reset Capability Summary

GR restarting speaker foundation: detect restart via state file, set R bit in OPEN, advertise HardReset capability (RFC 8538), add selection_deferral_time config field, write state file on clean shutdown.

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 | Config, restart detection, R bit in build_open, state file on shutdown | dbde8de | src/config/types.rs, src/main.rs, src/bgp/fsm.rs, src/session.rs, src/management/server.rs, src/policy/mod.rs, src/rib/manager.rs, src/lib.rs, src/gr_state.rs, tests/session_isolation.rs |
| 2 | Hard Reset capability (code 9) and NotificationMessage extensions | 7bac672 | src/bgp/capabilities.rs, src/bgp/messages.rs, src/bgp/fsm.rs |

## What Was Built

**Task 1 — Restart detection, R bit, config field, shutdown handler:**

- `src/gr_state.rs`: New module with `detect_restart()` (reads `/tmp/openrouter-gr-state`, returns `true` and removes file if found) and `write_restart_state()` (writes the file)
- `RouterConfig` gains two fields: `selection_deferral_time: Option<u64>` (TOML-deserializable, None=360s default) and `is_restarting: bool` (`#[serde(skip)]`, set programmatically)
- `Fsm::new()` gains `is_restarting: bool` parameter; `build_open()` sets `restart_state: self.is_restarting` in the GR capability (the R bit)
- `main()` updated: calls `detect_restart()` after config parse, sets `config.is_restarting`, wraps `router.run()` in `tokio::select!` with SIGTERM and ctrl-c branches that call `write_restart_state()` before exit
- All 26 `RouterConfig` struct literals in tests (policy/mod.rs, rib/manager.rs) updated with the new fields; `session_isolation.rs` integration test updated for new `Fsm::new()` signature

**Task 2 — HardReset capability and NotificationMessage extensions:**

- `Capability::HardReset` variant added (code 9, zero-length); parse/encode arms added
- `NotificationMessage::hard_reset()` constructor: `{ error_code: 6, error_subcode: 6, data: [] }`
- `NotificationMessage::is_hard_reset()`: checks `error_code == 6 && error_subcode == 6` (both fields required — avoids confusion with OPEN error code 2/subcode 6)
- `build_open()` now includes `Capability::HardReset` after `EnhancedRouteRefresh`

## Test Coverage

New tests added (4 in Task 1, 6 in Task 2):

- `config::types::tests::test_selection_deferral_time_config` — deserializes from TOML
- `config::types::tests::test_selection_deferral_time_absent_defaults_to_none` — None default
- `bgp::fsm::tests::gr_restarting_r_bit_set_when_is_restarting_true` — R bit set
- `bgp::fsm::tests::gr_normal_startup_no_r_bit` — R bit clear on normal startup
- `gr_state::tests::detect_restart_returns_true_when_file_exists` — file detection
- `gr_state::tests::detect_restart_returns_false_when_file_absent` — absent detection
- `bgp::capabilities::tests::test_hard_reset_capability_encode_parse` — roundtrip
- `bgp::fsm::tests::test_build_open_includes_hard_reset` — OPEN includes code 9
- `bgp::messages::tests::test_notification_hard_reset` — constructor and detection
- `bgp::messages::tests::notification_is_hard_reset_checks_both_code_and_subcode` — edge cases

Total test count: 350 (up from 346 before this plan — 4 new tests in lib). All pass.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] RouterConfig struct literals in tests broke after new fields added**

- **Found during:** Task 1 GREEN phase, cargo test run
- **Issue:** 26 test-only `RouterConfig { ... }` literals in `src/rib/manager.rs` and `src/policy/mod.rs` failed to compile after `selection_deferral_time` and `is_restarting` were added (Rust requires all fields in struct literals)
- **Fix:** Used `sed` to append `selection_deferral_time: None, is_restarting: false,` after each `restart_time: None,` line in both files
- **Files modified:** src/rib/manager.rs, src/policy/mod.rs
- **Commit:** dbde8de

**2. [Rule 3 - Blocking] session_isolation.rs integration test used old Fsm::new() 4-arg signature**

- **Found during:** Task 1 GREEN phase, cargo test run after lib tests passed
- **Issue:** `tests/session_isolation.rs` called `Fsm::new()` with 4 arguments; now requires 5
- **Fix:** Added `false` as `is_restarting` argument to both FSM constructions in the integration test
- **Files modified:** tests/session_isolation.rs
- **Commit:** dbde8de

**3. [Rule 3 - Blocking] gr_state module not reachable from test runner**

- **Found during:** Task 1, after creating gr_state.rs
- **Issue:** `src/lib.rs` did not declare `gr_state` module; `cargo test --lib` found 0 tests
- **Fix:** Added `pub mod gr_state;` to `src/lib.rs`
- **Files modified:** src/lib.rs
- **Commit:** dbde8de

**4. [Rule 1 - Bug] config variable not declared `mut` in main.rs**

- **Found during:** Task 1 final cargo test
- **Issue:** Compiler error E0594: `config.is_restarting = is_restarting` requires `mut config`
- **Fix:** Changed `let config` to `let mut config` on the toml::from_str line
- **Files modified:** src/main.rs
- **Commit:** dbde8de

## Self-Check: PASSED

All files verified present. Both task commits (dbde8de, 7bac672) verified in git log.
