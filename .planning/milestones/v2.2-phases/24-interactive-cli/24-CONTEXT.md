# Phase 24: Interactive CLI - Context

**Gathered:** 2026-03-23
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase delivers an interactive CLI binary (`openrouter-cli`) that connects to the router via gRPC and provides a Cisco/Junos-style REPL with tab completion, context help, show commands, running-config display, config persistence commands, and a config mode for peer admin operations.

</domain>

<decisions>
## Implementation Decisions

### CLI Framework & Architecture
- Use `reedline` crate for the line editor (Nushell's editor, pure Rust, async-friendly, tab completion API)
- Separate binary (`openrouter-cli`) connecting to the router via gRPC — clean separation, supports remote connections
- Tree-based command registry — each node holds completions and handler function. Cisco-style hierarchical command structure
- Modal state machine for config mode — `configure terminal` changes prompt and available commands, `exit` returns to exec mode

### Show Command Output Format
- `show bgp summary` uses Cisco-style fixed-width columns: Neighbor, AS, State, PfxRcd, HoldTime, GR
- `show bgp neighbors <addr>` shows key fields: state, AS, hold time, capabilities, prefix counts, GR state, TCP-MD5 status — fits one screen
- `show ip route` and `show ipv6 route` use column format: Prefix, NextHop, ASPath, LocalPref — matches RibEntry proto
- `show running-config` serializes current RouterConfig to TOML and displays it — same format as startup.toml

### Config Mode & Operations
- `neighbor X shutdown` sends gRPC EditConfig with admin_down field. Router tears down session with NOTIFICATION Cease
- `write` in CLI calls gRPC SaveConfig RPC (already implemented in Phase 23)
- Tab completion covers command keywords at each level + peer addresses for `neighbor` commands (fetched via Get RPC)
- `?` displays available commands/subcommands at current position with one-line descriptions

### Claude's Discretion
- Exact prompt string format (e.g., `openrouter#` vs `openrouter(config)#`)
- Color scheme for output (if any)
- Error message formatting for invalid commands
- gRPC connection timeout and retry behavior
- Whether to add `show bfd peers` stub (CLI-09) or defer to Phase 25

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `proto/openrouter.proto` — Full gRPC API with GetConfig, EditConfig, Get, SoftReconfigIn, SaveConfig, ShowDiff, ReloadConfig RPCs
- `src/management/server.rs` — gRPC server implementation with all handlers
- `src/management/commands.rs` — ManagementCommand enum with all command variants
- `src/config/persistence.rs` — load_config, save_config, config_diff functions (Phase 23)
- `src/config/types.rs` — RouterConfig with Serialize/Deserialize derives (Phase 23)

### Established Patterns
- gRPC proto messages: BgpNeighborSummary, RibEntry, OperationalState, RouterConfigProto, PeerConfigProto
- Management commands flow: gRPC handler → ManagementCommand channel → Router event loop
- Config persistence: SaveConfig/ShowDiff/ReloadConfig RPCs already wired end-to-end

### Integration Points
- CLI binary needs its own `main.rs` (separate binary in Cargo.toml `[[bin]]`)
- Connects to gRPC server at management_addr (default `[::]:50051`)
- Uses tonic-generated client stubs from proto
- OperationalState proto provides neighbor summaries and RIB entries for show commands
- EditConfig proto provides the mechanism for config mode changes (admin shutdown)

</code_context>

<specifics>
## Specific Ideas

No specific requirements — open to standard approaches

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
