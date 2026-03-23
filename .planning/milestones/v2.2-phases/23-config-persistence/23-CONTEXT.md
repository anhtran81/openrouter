# Phase 23: Config Persistence - Context

**Gathered:** 2026-03-23
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase makes the router's configuration survive restarts. Operators can save running config to disk, view diffs of unsaved changes, and reload config without restarting sessions. Exposes save/diff/reload via gRPC RPCs (CLI consumes these in Phase 24).

</domain>

<decisions>
## Implementation Decisions

### TOML Serialization & File Format
- Config file is `startup.toml` in the working directory
- Round-trip serialization loses comments — accept clean machine-generated TOML output from serde
- Config file lives in CWD (same directory as the running binary)
- `serde(skip)` fields like `is_restarting` remain excluded from serialization

### Atomic Write & Crash Safety
- Write to `startup.toml.tmp` then `rename()` for atomic persistence (rename is atomic on Linux ext4/xfs)
- If `startup.toml` doesn't exist on startup, start with empty/default config (no peers)
- Validate config at load time — reject invalid TOML or missing required fields (router_id, local_as) with clear error
- No automatic backup rotation — operator manages backups externally

### Config Diff & Reload Behavior
- `show diff` uses unified diff format (like `diff -u`) — familiar to operators
- "Running config" is the current `RouterConfig` struct in memory, serialized to TOML for comparison
- Config reload computes delta: add/remove peers, update changed fields — unchanged peers keep their sessions
- Save/diff/reload exposed as gRPC RPCs (`SaveConfig`, `ShowDiff`, `ReloadConfig`) — CLI calls these in Phase 24

### Claude's Discretion
- Exact TOML field ordering in serialized output
- Error message wording for config validation failures
- Internal diff library choice (similar-asserts, diff, or manual line comparison)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/config/types.rs` — `RouterConfig`, `PeerConfig`, all policy types already have `Deserialize`; need `Serialize` added
- `serde` already in Cargo.toml with `derive` feature
- `toml` crate already used for deserialization
- `ExtCommunityHex` has custom `Deserialize` — needs matching custom `Serialize`

### Established Patterns
- Config loaded via `toml::from_str()` in `main.rs`
- All config types use `#[derive(Debug, Clone, Deserialize)]` — add `Serialize` to each
- Tagged enums use `#[serde(tag = "type", rename_all = "snake_case")]` — works for both directions
- `#[serde(skip)]` on `is_restarting` — correctly excluded from both serialize and deserialize

### Integration Points
- `main.rs` — config loading at startup, needs startup.toml path resolution
- gRPC management server (`src/management/`) — add SaveConfig/ShowDiff/ReloadConfig RPCs
- `Router` struct — needs method to apply config delta without full restart
- Proto definition — needs new RPC service methods

</code_context>

<specifics>
## Specific Ideas

No specific requirements — open to standard approaches

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
