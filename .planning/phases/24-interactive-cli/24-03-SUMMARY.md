---
phase: 24-interactive-cli
plan: 03
subsystem: cli
tags: [reedline, grpc, tonic, tab-completion, repl, cisco-cli]

# Dependency graph
requires:
  - phase: 24-01
    provides: REPL scaffold with modal prompt, gRPC client connect, CliMode/RouterPrompt
  - phase: 24-02
    provides: display formatters (format_bgp_summary, format_neighbor_detail, format_rib_table, format_running_config, format_bfd_stub), RouterCompleter with context-sensitive tab completion

provides:
  - commands.rs: dispatch_command routing all exec/config mode commands to gRPC + display
  - help_for_context returning context-sensitive ? help text
  - Fully wired REPL: Tab completion with ColumnarMenu, ? help interception, command history
  - Peer address cache refresh after neighbor/write commands
  - All 9 CLI requirements (CLI-01 through CLI-09) satisfied

affects: [25-bfd, future-cli-extensions]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "dispatch_command pattern: async fn routing token-matched slice patterns to gRPC calls"
    - "help_for_context: static slice of (cmd, desc) tuples for context-sensitive ? help"
    - "Arc<Mutex<Vec<String>>> peer cache shared between REPL loop and RouterCompleter"
    - "Handle::block_on for calling async gRPC methods inside spawn_blocking closure"

key-files:
  created:
    - src/bin/cli/commands.rs
  modified:
    - src/bin/cli/main.rs
    - src/bin/cli/mod.rs
    - src/bin/cli/completer.rs

key-decisions:
  - "dispatch_command uses slice pattern matching on split_whitespace tokens — clean dispatch without regex"
  - "? help intercepted in both main.rs REPL and dispatch_command for consistency (main.rs handles it before gRPC call)"
  - "completer.rs CliMode unified: removed local CliMode definition, now imports from super::prompt::CliMode"
  - "Peer cache refresh triggered by commands that mutate config (neighbor/write) — keeps tab completion current"
  - "exit in exec mode handled in REPL loop, not dispatch_command — allows break from spawn_blocking closure"

patterns-established:
  - "CLI binary module structure: main.rs declares all modules inline (mod commands; mod completer; mod display; mod prompt)"
  - "All display formatters return String — no side effects, easily testable"
  - "build_peer_as_map helper extracted for reuse between show bgp summary and show bgp neighbors"

requirements-completed: [CLI-01, CLI-02, CLI-03, CLI-04, CLI-05, CLI-06, CLI-07, CLI-08, CLI-09]

# Metrics
duration: 30min
completed: 2026-03-23
---

# Phase 24 Plan 03: Interactive CLI — Command Dispatch and REPL Wiring Summary

**Full REPL wired: command dispatch to gRPC, Tab completion via ColumnarMenu, ? context help, FileBackedHistory, and peer address cache refresh completing all 9 CLI requirements**

## Performance

- **Duration:** ~30 min
- **Started:** 2026-03-23T02:22:00Z
- **Completed:** 2026-03-23T02:52:40Z
- **Tasks:** 2
- **Files modified:** 4 (commands.rs created, main.rs, mod.rs, completer.rs modified)

## Accomplishments
- Created commands.rs with dispatch_command handling all show commands, write/save, configure terminal, neighbor shutdown/no shutdown, and exit via gRPC
- Implemented help_for_context returning context-sensitive subcommand descriptions for ? help
- Wired full REPL in main.rs: RouterCompleter with shared peer Arc, Tab keybinding with ColumnarMenu, FileBackedHistory, ? help interception, peer cache refresh
- Unified CliMode: completer.rs now imports from super::prompt instead of duplicate local definition
- All 41 CLI tests pass (5 prompt + 16 display + 12 completer + 6 command + 2 misc), 499 lib tests unchanged

## Task Commits

1. **Merge 24-02 modules** - `2c628de` (chore: merge plan 24-02 display and completer modules)
2. **Task 1: Command dispatch module** - `088d193` (feat: implement command dispatch module with gRPC routing)
3. **Task 2: Wire REPL** - `8de5c7a` (feat: wire full REPL with completer, Tab completion, ? help, history)

## Files Created/Modified
- `src/bin/cli/commands.rs` - dispatch_command, help_for_context, build_peer_as_map; 6 unit tests
- `src/bin/cli/main.rs` - Full REPL: RouterCompleter, ColumnarMenu, Tab keybinding, ? help, peer cache refresh
- `src/bin/cli/mod.rs` - Added pub mod declarations for commands, completer, display, prompt
- `src/bin/cli/completer.rs` - Removed local CliMode, now imports from super::prompt::CliMode

## Decisions Made
- dispatch_command uses `&[&str]` slice pattern matching on tokenized input — avoids regex and matches Rust's exhaustive match semantics cleanly
- ? help intercepted in main.rs REPL before gRPC dispatch — avoids spurious gRPC call for ? queries
- CliMode unified from completer.rs local copy into prompt::CliMode — eliminates duplicate definition introduced by parallel plan development
- exit in exec mode handled by REPL loop break, not in dispatch_command — spawn_blocking closure needs direct control over loop termination

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed duplicate reedline dependency in Cargo.toml**
- **Found during:** Task 1 (first cargo build attempt)
- **Issue:** Cargo.toml had `reedline = "0.46"` at line 19 (from plan 24-01) and again at line 45 (from plan 24-02 merge), causing "duplicate key" compile error
- **Fix:** Removed the second duplicate reedline entry at line 45
- **Files modified:** Cargo.toml
- **Verification:** cargo build --bin openrouter-cli succeeds
- **Committed in:** 088d193 (Task 1 commit)

**2. [Rule 1 - Bug] Fixed missing MenuBuilder trait import**
- **Found during:** Task 2 (REPL wiring compilation)
- **Issue:** ColumnarMenu::with_name requires MenuBuilder trait in scope; compile error E0599
- **Fix:** Added `MenuBuilder` to reedline use statement in main.rs
- **Files modified:** src/bin/cli/main.rs
- **Verification:** cargo build succeeds
- **Committed in:** 8de5c7a (Task 2 commit)

---

**Total deviations:** 2 auto-fixed (2 Rule 1 bugs)
**Impact on plan:** Both bugs introduced by the parallel worktree merge; fixed inline as blocking issues. No scope changes.

## Issues Encountered
- Plan 24-02 was executed in a separate parallel worktree (worktree-agent-af1ce71c). display.rs and completer.rs were not present in this worktree. Resolved by merging the 24-02 branch and resolving add/add conflicts, choosing the plan 24-01 versions for main.rs, mod.rs, prompt.rs (the proper scaffold) and the 24-02 versions for display.rs and completer.rs.

## Next Phase Readiness
- openrouter-cli binary is fully functional — connects to gRPC daemon, handles all show commands, config mode operations, Tab completion, ? help, and command history
- Phase 25 (BFD) can proceed independently; the `format_bfd_stub()` placeholder in display.rs will be replaced when BFD sessions are implemented
- No blockers

---
*Phase: 24-interactive-cli*
*Completed: 2026-03-23*
