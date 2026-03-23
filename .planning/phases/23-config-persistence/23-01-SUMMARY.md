---
phase: 23-config-persistence
plan: 01
subsystem: config
tags: [serde, toml, persistence, atomic-write, unified-diff]
dependency_graph:
  requires: []
  provides: [config-serialize, config-persistence]
  affects: [config-grpc-rpc-plan-02]
tech_stack:
  added: [similar = "2", tempfile = "3" (dev)]
  patterns: [atomic-write (write-tmp+fsync+rename), serde Serialize derive, custom Serialize impl]
key_files:
  created: [src/config/persistence.rs]
  modified: [src/config/types.rs, src/config/mod.rs, Cargo.toml]
decisions:
  - RouterConfig::Default produces 0.0.0.0/AS0 unconfigured state; validate_config only runs when file IS found
  - validate_config mirrors main.rs password validation logic (empty check + 80-byte limit)
  - similar crate used for unified diff (TextDiff::from_lines + unified_diff().header().to_string())
metrics:
  duration_seconds: 257
  completed_date: "2026-03-23"
  tasks_completed: 2
  files_modified: 4
---

# Phase 23 Plan 01: Config Serialize and Persistence Module Summary

**One-liner:** TOML Serialize derives on all 12 config types plus atomic load/save/diff persistence module using similar crate for unified diffs.

## What Was Built

### Task 1: Add Serialize to all config types and ExtCommunityHex custom serializer

Added `Serialize` derive to all 12 config types that previously only had `Deserialize`:
- `RouterConfig`, `PeerConfig`, `LargeCommunityConfig`, `PolicyAction`
- `PrefixListEntry`, `PrefixList`, `PrefixListEntryV6`, `PrefixListV6`
- `MatchClause`, `SetAction`, `RouteMapEntry`, `RouteMap`

Added custom `Serialize` impl for `ExtCommunityHex` that produces a 16-character lowercase hex string (matching the deserializer's expected format). The `is_restarting` field already had `#[serde(skip)]` which works for both serialize and deserialize directions — no change needed.

Added round-trip tests for `RouterConfig`, `PeerConfig` with optional fields, `ExtCommunityHex`, and `RouteMap` with tagged enum variants (`MatchClause::ExtCommunity`, `SetAction::ExtCommunityReplace`).

**Commit:** e5051e7

### Task 2: Create persistence module with load_config, save_config, config_diff

Created `src/config/persistence.rs` with three public functions:

- `load_config(path)`: reads TOML file, validates, returns `RouterConfig`. Returns `RouterConfig::default()` (not error) for missing file, per user decision. Validates `router_id != 0.0.0.0`, `local_as != 0`, and peer password constraints.
- `save_config(config, path)`: serializes config to TOML, writes to `{path}.toml.tmp`, calls `sync_all()`, then `rename()` for atomicity.
- `config_diff(old, new)`: serializes both configs and produces unified diff via `similar::TextDiff`. Returns empty string for identical configs.

Added `RouterConfig::Default` impl in `types.rs` producing an unconfigured (0.0.0.0/AS0) router state. Added `pub mod persistence` to `src/config/mod.rs`. Added `similar = "2"` to dependencies and `tempfile = "3"` to dev-dependencies in `Cargo.toml`.

All 8 persistence tests pass including filesystem round-trip tests using `tempfile::tempdir()`.

**Commit:** c6dce23

## Test Results

- config::types::tests: 52 passed (includes 5 new round-trip tests)
- config::persistence::tests: 8 passed (all new)
- Total config module: 60 passed, 0 failed

## Deviations from Plan

None - plan executed exactly as written.

## Self-Check

- [x] src/config/types.rs exists with Serialize derives
- [x] src/config/persistence.rs exists with load_config, save_config, config_diff
- [x] src/config/mod.rs contains pub mod persistence
- [x] Cargo.toml contains similar = "2" and tempfile = "3"
- [x] Commits e5051e7 and c6dce23 exist
- [x] cargo build succeeds
- [x] 60 config module tests pass
