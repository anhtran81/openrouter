---
phase: 08-netconf-yang-management-interface
plan: 03
subsystem: management
tags: [grpc, tonic, protobuf, rust, bgp, rib, soft-reconfig]

requires:
  - phase: 08-01
    provides: ManagementServer, ManagementCommand types, proto schema, gRPC scaffolding
  - phase: 08-02
    provides: RibCommand::SoftReconfig handler in RibManager

provides:
  - RibCommand::GetLocRib variant with oneshot reply for Loc-RIB snapshot queries
  - management_addr field in RouterConfig (serde default = None, falls back to [::]:50051)
  - gRPC server spawned in Router::run() on configurable address
  - ManagementCommand::GetConfig handler returning current RouterConfig
  - ManagementCommand::EditConfig handler applying soft reconfig via RibCommand::SoftReconfig
  - ManagementCommand::GetOperationalState handler returning OperationalState with neighbors + loc_rib
  - management module added to main.rs binary crate module tree

affects:
  - 09-integration-lab-validation

tech-stack:
  added: []
  patterns:
    - "Router event loop uses tokio::select! over peer_rx and management_rx arms"
    - "gRPC → Router actor → RibManager actor chain via message passing (no shared state)"
    - "Loc-RIB queries use oneshot channel: GetLocRib { reply_tx } → collect → send"
    - "Config state held locally in Router::run() as mut current_config; updated by EditConfig"

key-files:
  created: []
  modified:
    - src/router.rs
    - src/rib/manager.rs
    - src/config/types.rs
    - src/management/server.rs
    - src/main.rs
    - src/policy/mod.rs

key-decisions:
  - "management module added to main.rs binary mod tree (was in lib.rs only) — required for router.rs to import ManagementServer"
  - "rib_tx_for_grpc cloned before move into gRPC server spawn — avoids borrow conflict with peer event arm"
  - "GetOperationalState queries Loc-RIB via GetLocRib oneshot rather than sharing RibManager state directly"
  - "management_addr: Option<String> (not SocketAddr) for simpler serde without custom deserializer"

requirements-completed: [MGT-01, MGT-02, MGT-03, MGT-04]

duration: 15min
completed: 2026-03-19
---

# Phase 8 Plan 03: gRPC Management Interface Wiring Summary

**gRPC server wired into Router::run() on [::]:50051 with GetConfig/EditConfig/Get RPCs, EditConfig applying soft reconfig via RibCommand::SoftReconfig without session teardown**

## Performance

- **Duration:** ~15 min
- **Started:** 2026-03-19T11:00:00Z
- **Completed:** 2026-03-19T11:15:00Z
- **Tasks:** 3 (2 auto + 1 checkpoint auto-approved)
- **Files modified:** 6

## Accomplishments

- Added `RibCommand::GetLocRib` with oneshot reply for Loc-RIB snapshot queries from management interface
- Added `management_addr: Option<String>` to RouterConfig with serde default (no migration cost)
- Rewrote `Router::run()` with `tokio::select!` loop handling both peer events and management commands
- gRPC server spawns on configurable address, defaults to `[::]:50051`
- EditConfig applies config changes and sends `SoftReconfig` to RibManager — no BGP sessions torn down
- All 234 lib tests pass plus 1 integration test

## Task Commits

Each task was committed atomically:

1. **Task 1: Add RibCommand::GetLocRib and management_addr to RouterConfig** - `4361357` (feat)
2. **Task 2: Wire gRPC server and ManagementCommand handlers into Router::run()** - `564c7d3` (feat)
3. **Task 3: Checkpoint** - auto-approved, no commit

**Plan metadata:** (docs commit below)

## Files Created/Modified

- `src/router.rs` — Rewritten: gRPC server spawn + select! event loop with management arm
- `src/rib/manager.rs` — Added GetLocRib variant and handler in run()
- `src/config/types.rs` — Added management_addr field + two deserialization tests
- `src/management/server.rs` — Added management_addr: None to router_config_from_proto
- `src/main.rs` — Added `mod management;` to binary crate module tree
- `src/policy/mod.rs` — Updated RouterConfig struct literals with management_addr: None

## Decisions Made

- `management` module added to `main.rs` binary mod tree (was in `lib.rs` only) — required for `router.rs` to import `ManagementServer` in the binary crate. This was a Rule 3 auto-fix.
- `rib_tx_for_grpc` cloned before the gRPC server spawn closure moves it — avoids borrow conflict with peer event arm that also needs `rib_tx`.
- `management_addr: Option<String>` chosen over `Option<SocketAddr>` for simpler serde without a custom deserializer.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added `mod management;` to main.rs binary crate**
- **Found during:** Task 2 (wiring router.rs)
- **Issue:** `management` module was declared in `lib.rs` but not in `main.rs`. The binary crate's `router.rs` could not import `ManagementServer` — two `unresolved import` errors.
- **Fix:** Added `mod management;` to `src/main.rs` alongside the other module declarations.
- **Files modified:** `src/main.rs`
- **Verification:** `cargo build` succeeds, no import errors
- **Committed in:** `564c7d3` (Task 2 commit)

---

**Total deviations:** 1 auto-fixed (Rule 3 — blocking import error)
**Impact on plan:** Necessary correctness fix. No scope creep.

## Issues Encountered

- RouterConfig struct literals across the codebase (manager.rs x16, policy/mod.rs x2, management/server.rs x1) needed `management_addr: None` added after the new field was introduced. Handled with `replace_all` and targeted edits.

## Next Phase Readiness

- All four management requirements (MGT-01 through MGT-04) satisfied
- Phase 8 (NETCONF/YANG Management Interface) is fully complete
- Phase 9 (Integration Lab Validation) can proceed: running gRPC server is now testable with grpcurl against a live openrouter instance

---
*Phase: 08-netconf-yang-management-interface*
*Completed: 2026-03-19*
