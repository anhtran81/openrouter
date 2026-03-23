---
phase: 23-config-persistence
verified: 2026-03-23T00:00:00Z
status: passed
score: 10/10 must-haves verified
re_verification: false
human_verification:
  - test: "gRPC SaveConfig end-to-end: run the router, call SaveConfig via grpcurl, verify startup.toml is written"
    expected: "startup.toml appears on disk with TOML content matching running config; no temp file left behind"
    why_human: "Cannot run the router binary in this verification context (requires NET_ADMIN capability for Netlink)"
  - test: "gRPC ShowDiff end-to-end: call EditConfig to change hold_time, then call ShowDiff via grpcurl"
    expected: "Diff output contains unified diff showing hold_time change"
    why_human: "Requires live router process"
  - test: "gRPC ReloadConfig end-to-end: modify startup.toml on disk, call ReloadConfig, verify running config changes"
    expected: "Router applies new config without tearing down existing BGP sessions"
    why_human: "Requires live router process and active BGP sessions"
  - test: "Missing startup.toml at startup: launch router without config file"
    expected: "Router starts successfully with no peers, logs a warning about missing startup.toml"
    why_human: "Requires running the binary"
---

# Phase 23: Config Persistence Verification Report

**Phase Goal:** Router configuration survives restarts and operators can inspect, save, and diff it
**Verified:** 2026-03-23
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

| #  | Truth | Status | Evidence |
|----|-------|--------|---------|
| 1  | RouterConfig round-trips through TOML serialize/deserialize without data loss | VERIFIED | `router_config_round_trips_through_toml` test passes; all 12 types derive Serialize |
| 2  | startup.toml is never left in a partially-written or corrupted state if the router crashes during a save | VERIFIED | `save_config` writes to `{path}.toml.tmp`, calls `f.sync_all()`, then `fs::rename()` — atomic pattern confirmed in persistence.rs:34-43 |
| 3  | Diff between two RouterConfig values produces unified diff output | VERIFIED | `config_diff_shows_hold_time_change` and `config_diff_shows_added_peer` tests pass; uses `similar::TextDiff` |
| 4  | Router loads startup.toml on start and applies full peer and policy configuration | VERIFIED | `main.rs:33` calls `config::persistence::load_config(&config_path)`; config passed to `Router::new(config, config_path)` |
| 5  | Missing startup.toml returns a default empty RouterConfig, not an error | VERIFIED | `load_config_returns_default_for_missing_file` test passes; `ErrorKind::NotFound` branch returns `Ok(RouterConfig::default())` with tracing::warn |
| 6  | gRPC SaveConfig RPC calls save_config and writes startup.toml atomically | VERIFIED | server.rs:82-95 sends `ManagementCommand::SaveConfig`; router.rs:159-173 handles it with `crate::config::persistence::save_config`, updates `saved_config` |
| 7  | gRPC ShowDiff RPC returns unified diff between startup and running config | VERIFIED | server.rs:97-110 sends `ManagementCommand::ShowDiff`; router.rs:174-183 calls `crate::config::persistence::config_diff(&saved_config, &current_config)` |
| 8  | gRPC ReloadConfig RPC loads startup.toml and applies delta without restarting unchanged sessions | VERIFIED | server.rs:112-125 sends `ManagementCommand::ReloadConfig`; router.rs:185-211 calls `load_config`, updates both `saved_config` and `current_config`, sends `RibCommand::SoftReconfig` |
| 9  | Router tracks saved_config separate from current_config for accurate diff | VERIFIED | router.rs:87 `let mut saved_config = self.config.clone()`; SaveConfig updates saved_config on success; EditConfig does NOT update saved_config |
| 10 | config_path stored in Router struct and threaded through event loop | VERIFIED | Router struct has `config_path: std::path::PathBuf` (router.rs:15); passed as `config_path` local in run() (router.rs:88) |

**Score:** 10/10 truths verified

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/config/types.rs` | Serialize derives on all 12 config types + custom Serialize for ExtCommunityHex | VERIFIED | Line 1: `use serde::{Deserialize, Deserializer, Serialize, Serializer};`; all 12 structs/enums have Serialize; custom `impl Serialize for ExtCommunityHex` at line 122 |
| `src/config/persistence.rs` | load_config, save_config, config_diff public functions | VERIFIED | All three functions present and substantive (259 lines including tests); atomic write, fsync, unified diff all implemented |
| `src/config/mod.rs` | Re-exports persistence module | VERIFIED | Line 1: `pub mod persistence;` |
| `proto/openrouter.proto` | SaveConfig, ShowDiff, ReloadConfig RPC definitions | VERIFIED | Lines 9-11: all three RPCs defined; message types at lines 96-115 |
| `src/management/commands.rs` | SaveConfig, ShowDiff, ReloadConfig ManagementCommand variants | VERIFIED | Lines 43-51: all three variants with correct oneshot channel types |
| `src/management/server.rs` | gRPC handler implementations for new RPCs | VERIFIED | `save_config` (line 82), `show_diff` (line 97), `reload_config` (line 112) — each sends command and awaits reply |
| `src/router.rs` | Event loop handlers for config persistence commands + config_path field | VERIFIED | Router struct has `config_path` (line 15); `saved_config` tracked (line 87); all three match arms at lines 159-211 |
| `src/main.rs` | Startup config loading via persistence module | VERIFIED | Line 33-34: `config::persistence::load_config(&config_path)` replaces old inline toml parsing; `Router::new(config, config_path)` at line 69 |

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/config/persistence.rs` | `src/config/types.rs` | `toml::to_string_pretty` on RouterConfig | VERIFIED | Line 32: `toml::to_string_pretty(config)` works because RouterConfig derives Serialize |
| `src/config/persistence.rs` | startup.toml | atomic write (write tmp + rename) | VERIFIED | Lines 34-43: `tmp_path`, `fs::File::create`, `sync_all`, `fs::rename` |
| `src/management/server.rs` | `src/management/commands.rs` | ManagementCommand::SaveConfig/ShowDiff/ReloadConfig variants | VERIFIED | server.rs imports and sends all three variants; commands.rs defines them |
| `src/router.rs` | `src/config/persistence.rs` | save_config, config_diff, load_config calls | VERIFIED | Lines 160, 175, 186: `use crate::config::persistence::save_config/config_diff/load_config` — all three called in respective match arms |
| `src/router.rs` | startup.toml | config_path stored in Router struct | VERIFIED | Router.config_path passed to persistence functions at runtime |
| `src/main.rs` | `src/config/persistence.rs` | load_config at startup | VERIFIED | Line 33: `config::persistence::load_config(&config_path)` |

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|---------|
| CFG-01 | 23-01, 23-02 | Router loads configuration from startup.toml at process start | SATISFIED | `main.rs:33` uses `persistence::load_config`; test `load_config_reads_valid_toml_file` passes |
| CFG-02 | 23-01, 23-02 | User can persist running config to disk (write / save) | SATISFIED | `SaveConfig` gRPC RPC -> router event loop -> `save_config` -> atomic write to disk |
| CFG-03 | 23-01, 23-02 | User can view diff between running and startup config (show diff) | SATISFIED | `ShowDiff` gRPC RPC -> `config_diff(saved_config, current_config)` -> unified diff via similar crate |
| CFG-04 | 23-02 | User can reload config from disk and apply delta to running state | SATISFIED | `ReloadConfig` gRPC RPC -> `load_config` -> `RibCommand::SoftReconfig` (no session teardown) |

All four requirements are satisfied. No orphaned requirements found — all CFG-01 through CFG-04 are claimed by plans 23-01 and/or 23-02.

### Anti-Patterns Found

None. Scanned `src/config/persistence.rs`, `src/config/types.rs`, `src/management/server.rs`, `src/router.rs`, `src/main.rs` for TODO/FIXME, placeholder comments, empty implementations, and stub returns. All clear.

### Notable Observations

1. **23-02-SUMMARY.md is missing.** The plan required creating this file after completion. The commit `08d973a` titled "docs(23-02): complete config persistence wiring plan summary and state updates" only modified `REQUIREMENTS.md` and `STATE.md` — the summary file was not committed. This is a documentation gap only; all code artifacts are present and functional.

2. **Cargo.toml dependencies confirmed:** `similar = "2"` at line 35, `tempfile = "3"` at line 47 (dev-dependencies).

3. **Build status:** Project compiles cleanly (`Finished dev profile` with warnings only, no errors). 60 config module tests pass (52 types tests + 8 persistence tests).

4. **EditConfig does not update saved_config** (correct behavior): The diff baseline tracks last-saved-to-disk config, not last-applied-in-memory config. This ensures `ShowDiff` correctly shows what has changed since the last explicit `SaveConfig`.

### Human Verification Required

These items pass all automated checks but require a live router process to verify end-to-end behavior:

**1. SaveConfig end-to-end**
- **Test:** Start router, call `grpcurl -plaintext localhost:50051 openrouter.v1.ManagementService/SaveConfig`
- **Expected:** startup.toml written atomically; no `.toml.tmp` file left; response `success: true`
- **Why human:** Requires NET_ADMIN capability for Netlink initialization

**2. ShowDiff end-to-end**
- **Test:** Call EditConfig to change hold_time, then call ShowDiff
- **Expected:** Unified diff output showing hold_time change with `---`/`+++` lines
- **Why human:** Requires live router process

**3. ReloadConfig end-to-end**
- **Test:** Modify startup.toml on disk, call ReloadConfig, verify running config changes
- **Expected:** Config applied via SoftReconfig without BGP session teardown
- **Why human:** Requires live router with active BGP sessions to verify session continuity

**4. Missing startup.toml at startup**
- **Test:** Launch router binary with a path to a nonexistent config file
- **Expected:** Router starts successfully with no peers; warning log: "startup.toml not found, starting with empty default config"
- **Why human:** Requires running the binary

### Gaps Summary

No gaps. All code-verifiable must-haves are satisfied. The phase goal — "Router configuration survives restarts and operators can inspect, save, and diff it" — is fully implemented:

- Survives restarts: `main.rs` loads via `persistence::load_config`; `SaveConfig` RPC persists to disk atomically
- Operators can inspect: `ShowDiff` RPC compares saved vs running config with unified diff
- Operators can save: `SaveConfig` RPC writes startup.toml with fsync+rename atomicity
- Operators can diff: `ShowDiff` RPC and `config_diff` function with `similar` crate

---

_Verified: 2026-03-23_
_Verifier: Claude (gsd-verifier)_
