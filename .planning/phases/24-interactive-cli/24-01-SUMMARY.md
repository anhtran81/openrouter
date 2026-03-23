---
phase: 24-interactive-cli
plan: "01"
subsystem: cli
tags: [cli, reedline, grpc, repl, modal-prompt]
dependency_graph:
  requires: [23-02]
  provides: [openrouter-cli-binary, repl-scaffold, modal-prompt]
  affects: [24-02, 24-03]
tech_stack:
  added: [reedline 0.46, FileBackedHistory]
  patterns: [spawn_blocking REPL, modal state machine, tonic gRPC client]
key_files:
  created:
    - src/bin/cli/main.rs
    - src/bin/cli/prompt.rs
    - src/bin/cli/mod.rs
  modified:
    - proto/openrouter.proto
    - Cargo.toml
    - src/config/types.rs
    - src/management/server.rs
    - src/rib/manager.rs
    - src/config/persistence.rs
decisions:
  - "mod.rs not needed for binary crate — main.rs uses 'mod prompt' directly (flat module structure)"
  - "admin_down field uses #[serde(default)] for backward compat with existing TOML configs"
  - "Added 5 prompt tests (3 required + 2 bonus: indicator and right prompt)"
metrics:
  duration_seconds: 423
  completed_date: "2026-03-23"
  tasks_completed: 2
  files_created: 3
  files_modified: 6
---

# Phase 24 Plan 01: CLI Binary Scaffold Summary

**One-liner:** reedline REPL binary scaffold with spawn_blocking gRPC client and exec/config modal prompt.

## What Was Built

The foundation for the interactive CLI — a separate `openrouter-cli` binary that:
1. Connects to the router's gRPC management server via tonic
2. Runs a reedline REPL in `spawn_blocking` (bridging async runtime to synchronous line editor)
3. Shows mode-aware prompt: `openrouter#` in exec mode, `openrouter(config)#` in config mode
4. Handles `configure terminal` (enter config mode), `exit` (return to exec or quit), Ctrl-C (continue), Ctrl-D (clean exit)
5. Persists history in `.openrouter_history` (1000 entries)

Also extended the proto and config layer with `admin_down` field on `PeerConfigProto` and `PeerConfig` for use in Plan 03 (peer admin shutdown).

## Tasks Completed

| Task | Name | Commit | Key Files |
|------|------|--------|-----------|
| 1 | Proto extension + Cargo.toml + admin_down wiring | 195fe0c | proto/openrouter.proto, Cargo.toml, src/config/types.rs, src/management/server.rs |
| 2 | CLI binary scaffold with REPL loop and modal prompt | f523376 | src/bin/cli/main.rs, src/bin/cli/prompt.rs, src/bin/cli/mod.rs |

## Verification Results

- `cargo build --bin openrouter-cli`: PASSED
- `cargo test --bin openrouter-cli`: 5/5 prompt tests pass
- `cargo test --lib`: 499/499 existing tests pass (no regressions)
- `cargo run --bin openrouter-cli -- --help`: shows correct usage

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed 39 PeerConfig struct instantiations missing admin_down field**
- **Found during:** Task 1 verification (cargo test --lib)
- **Issue:** Adding `admin_down: bool` to `PeerConfig` broke all existing test instantiations that used struct literal syntax without `..Default::default()`
- **Fix:** Used Python script to replace the pattern `interface_index: None,\n            },` with added `admin_down: false,` in rib/manager.rs (39 test helpers) and persistence.rs (1 test)
- **Files modified:** src/rib/manager.rs, src/config/persistence.rs
- **Commit:** 195fe0c (included in Task 1 commit)

## Self-Check: PASSED

Files created:
- src/bin/cli/main.rs: FOUND
- src/bin/cli/prompt.rs: FOUND
- src/bin/cli/mod.rs: FOUND

Commits:
- 195fe0c: FOUND
- f523376: FOUND
