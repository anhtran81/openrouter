---
phase: 11
plan: 02
subsystem: config, session, decision
tags: [config, connect-retry, med, bgp-decision-process]
dependency_graph:
  requires: [11-01]
  provides: [connect_retry_interval-per-peer, always_compare_med-router-level]
  affects: [session.rs, peer_manager.rs, decision/select.rs, rib/manager.rs]
tech_stack:
  added: []
  patterns: [serde-default-function, parameter-threading]
key_files:
  created: []
  modified:
    - src/config/types.rs
    - src/session.rs
    - src/peer_manager.rs
    - src/decision/select.rs
    - src/rib/manager.rs
    - src/management/server.rs
    - src/policy/mod.rs
decisions:
  - connect_retry_interval threaded as Duration to execute_actions rather than as u64 — computed once at peer_session_task top level, avoids repeated conversion
  - always_compare_med stored as bool on RouterConfig — single router-level toggle matching RFC 4271 §9.1.2.2 step d semantics
  - management/server.rs router_config_from_proto uses hardcoded defaults (30s, false) — these fields are TOML-only and not exposed in gRPC proto for v1
metrics:
  duration: 7min
  completed_date: "2026-03-20"
  tasks: 2
  files: 7
---

# Phase 11 Plan 02: Configurable Connect-Retry Interval and Always-Compare-MED Summary

Per-peer connect-retry interval (default 30s) and router-level always_compare_med (default false) added as TOML-configurable fields, threaded to FSM retry paths and BGP decision process respectively.

## Tasks Completed

### Task 1: Add connect_retry_interval config and thread to both retry paths (63a3bda)

Added `connect_retry_interval: u64` to `PeerConfig` with `serde(default = "default_connect_retry_interval")` returning 30. Added `connect_retry_interval: Duration` parameter to `execute_actions` in session.rs, replacing the hardcoded `Duration::from_secs(30)` in `StartConnectRetryTimer`. Updated all 11 call sites of `execute_actions` in the select! loop. Replaced hardcoded 30s in the outer reconnect loop in peer_manager.rs. Added defaults to management/server.rs proto conversion and all test PeerConfig structs in rib/manager.rs.

**Tests added:**
- `connect_retry_interval_defaults_to_30`
- `connect_retry_interval_deserializes_custom`

### Task 2: Add always_compare_med config and modify MED decision step (205f436)

Added `always_compare_med: bool` to `RouterConfig` with `serde(default)` (false). Modified `step_med`, `compare_routes`, and `select_best` in select.rs to accept `always_compare_med: bool`. Updated all 4 `select_best` call sites in rib/manager.rs to pass `self.config.always_compare_med`. Updated management/server.rs and policy/mod.rs test constructors. Updated all existing test call sites to pass `false` preserving existing same-AS behavior.

**Tests added:**
- `always_compare_med_defaults_to_false`
- `always_compare_med_deserializes_true`
- `always_compare_med_lower_med_wins_across_different_as`

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 2 - Missing Field] PeerConfig test structs in rib/manager.rs**
- **Found during:** Task 1
- **Issue:** 20+ explicit PeerConfig struct literals in rib/manager.rs test code missing new `connect_retry_interval` field causing compilation errors
- **Fix:** Used sed to add `connect_retry_interval: 30` after each `rr_client:` line across all test structs
- **Files modified:** src/rib/manager.rs
- **Commit:** 63a3bda

**2. [Rule 2 - Missing Field] RouterConfig test structs in rib/manager.rs and policy/mod.rs**
- **Found during:** Task 2
- **Issue:** RouterConfig structs in test code missing `always_compare_med` field
- **Fix:** Used sed to add `always_compare_med: false` after each `management_addr: None,` line
- **Files modified:** src/rib/manager.rs, src/policy/mod.rs
- **Commit:** 205f436

## Verification

```
cargo test: 265 passed, 0 failed
connect_retry_interval in src/config/types.rs: field + default function present
always_compare_med in src/config/types.rs: field present
Duration::from_secs(30) in src/session.rs: 0 (no hardcoded values)
Duration::from_secs(30) in src/peer_manager.rs: 0 (no hardcoded values)
always_compare_med in src/decision/select.rs: parameter in step_med, compare_routes, select_best
```

## Self-Check: PASSED

- src/config/types.rs modified: FOUND
- src/session.rs modified: FOUND
- src/peer_manager.rs modified: FOUND
- src/decision/select.rs modified: FOUND
- src/rib/manager.rs modified: FOUND
- src/management/server.rs modified: FOUND
- Commits 63a3bda and 205f436: FOUND
