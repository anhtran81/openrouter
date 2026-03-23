---
phase: 24-interactive-cli
plan: "02"
subsystem: cli
tags: [display, completer, reedline, tdd, bgp, rib]
dependency_graph:
  requires: []
  provides: [display-formatters, router-completer]
  affects: [24-03-PLAN]
tech_stack:
  added: [reedline-0.46]
  patterns: [fixed-width-table-formatting, trait-impl, arc-mutex-shared-state]
key_files:
  created:
    - src/bin/cli/display.rs
    - src/bin/cli/completer.rs
    - src/bin/cli/mod.rs
    - src/bin/cli/prompt.rs
    - src/bin/cli/main.rs
  modified:
    - Cargo.toml
decisions:
  - "CliMode defined locally in completer.rs to avoid circular dependency with Plan 01 (parallel wave); Plan 03 will unify"
  - "Suggestion struct requires display_override and match_indices fields in reedline 0.46 (plan interface spec was incomplete)"
  - "Stub main.rs/prompt.rs/mod.rs created in Plan 02 worktree to enable test execution; Plan 01 provides final implementations"
  - "BFD formatter returns simple stub string per plan spec"
  - "strip_port uses rfind(':') with digit check to safely handle IPv4 addresses (no brackets needed for IPv4)"
metrics:
  duration_seconds: 512
  completed_date: "2026-03-23"
  tasks_completed: 2
  files_created: 6
  files_modified: 1
  tests_added: 28
requirements: [CLI-02, CLI-03, CLI-04, CLI-05, CLI-06, CLI-09]
---

# Phase 24 Plan 02: Display Formatters and Tab Completer Summary

**One-liner:** Cisco-style BGP/RIB display formatters and context-sensitive reedline tab completer with exec/config mode command trees

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 | Display formatters for all show commands | fedcad3 | src/bin/cli/display.rs |
| 2 | Context-sensitive tab completer | 53f38a3 | src/bin/cli/completer.rs |
| infra | CLI binary scaffold for test execution | 38d6581 | Cargo.toml, mod.rs, prompt.rs stub, main.rs stub |

## What Was Built

### display.rs (src/bin/cli/display.rs)

Five public formatter functions:

1. **`format_bgp_summary`** — Cisco-style fixed-width table with header, 62-dash separator, and per-neighbor rows. Strips port from peer_address (10.0.0.1:179 -> 10.0.0.1), looks up AS from provided HashMap, shows "N/A" for zero hold time, maps gr_state to short codes (no/ok/sr).

2. **`format_neighbor_detail`** — Multi-line detail block for a single neighbor. Matches addr with or without port suffix. Returns `% Neighbor X not found` when not in neighbor list. Shows State, Remote AS, Hold Time, Prefixes Received, GR State, TCP-MD5 with 24-char label padding.

3. **`format_rib_table`** — Filters RibEntry slice by address family (`:` in prefix = IPv6). Outputs Prefix/NextHop/ASPath/LocalPref columns. Returns `% No routes found` when filter yields empty set.

4. **`format_running_config`** — Manual TOML-format serialization of RouterConfigProto (prost types lack serde). Produces router_id, local_as, hold_time globals and `[[peers]]` sections matching startup.toml format.

5. **`format_bfd_stub`** — Returns `"% BFD not configured\n"` per plan spec.

**16 unit tests** covering all behaviors from the plan spec.

### completer.rs (src/bin/cli/completer.rs)

`RouterCompleter` implementing `reedline::Completer`:

- `peer_addrs: Arc<Mutex<Vec<String>>>` — shared peer address cache for dynamic completion
- `mode: CliMode` — current modal state (Exec/Config)
- `exec_completions()` — matches on token slice for Exec mode tree (show/bgp/ip/ipv6/bfd/diff/running-config)
- `config_completions()` — matches on token slice for Config mode tree (neighbor/no neighbor with peer cache)
- `complete()` — splits input at pos, determines word boundary vs mid-word, routes to mode handler, computes Span

**12 unit tests** covering all completion scenarios from the plan spec.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Suggestion struct missing fields in reedline 0.46**
- **Found during:** Task 2 (build)
- **Issue:** reedline 0.46's `Suggestion` struct has two additional fields (`display_override: Option<String>` and `match_indices: Option<Vec<usize>>`) not present in the plan's interface spec
- **Fix:** Added both fields set to `None` in the Suggestion construction in `completer.rs`
- **Files modified:** src/bin/cli/completer.rs
- **Commit:** 38d6581

**2. [Rule 3 - Blocking] CLI binary target not yet created by parallel Plan 01**
- **Found during:** Task 1 verification
- **Issue:** Plan 01 (running in parallel Wave 1) had not yet committed Cargo.toml changes or the binary target files, making `cargo test --bin openrouter-cli` impossible
- **Fix:** Created minimal scaffold files in Plan 02's worktree: updated Cargo.toml with reedline + [[bin]] target, created mod.rs, stub prompt.rs (full CliMode + RouterPrompt impl), and stub main.rs. These stubs will be replaced by Plan 01's final implementations after merge.
- **Files modified:** Cargo.toml, src/bin/cli/mod.rs, src/bin/cli/prompt.rs, src/bin/cli/main.rs
- **Commit:** 38d6581

## Test Results

```
running 33 tests
... (12 completer + 16 display + 3 prompt stub)
test result: ok. 33 passed; 0 failed; 0 ignored
```

Library regression check: 499 tests passing, 0 failures.

## Self-Check: PASSED

- [x] src/bin/cli/display.rs exists (444 lines)
- [x] src/bin/cli/completer.rs exists (289 lines)
- [x] Commits exist: fedcad3, 53f38a3, 38d6581
- [x] All 28 functional tests pass (16 display + 12 completer)
- [x] 499 library tests pass (no regressions)
- [x] cargo build --bin openrouter-cli succeeds
