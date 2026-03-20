---
phase: 04-fib-and-packet-forwarding
plan: "01"
subsystem: fib
tags: [rust, tokio, mockall, async-trait, rtnetlink, fib, reconcile]

# Dependency graph
requires:
  - phase: 02-update-parsing-and-rib-pipeline
    provides: Route types (Ipv4Network, Ipv4Addr) used in FibCommand::Sync snapshots
  - phase: 03-policy-engine
    provides: Loc-RIB snapshot that FibSyncTask will consume
provides:
  - FibSink trait: async abstraction for kernel FIB operations, mockall-automocked for testing
  - FibCommand::Sync enum: carries prefix→gateway snapshot to FibSyncTask
  - FibSyncTask<F: FibSink>: Tokio actor with reconcile() diff engine, add/del/no-op logic
  - 7 unit tests covering all reconcile behaviors using MockFibSink (no Netlink in tests)
affects:
  - 04-02: RibManager wiring to FibSyncTask channel
  - 04-03: Router actor that creates/holds FibSyncTask

# Tech tracking
tech-stack:
  added:
    - async-trait = "0.1" (required for mockall automock on async trait methods)
    - rtnetlink = "0.20" (Netlink FIB implementation — used in Plan 02)
  patterns:
    - FibSink trait + MockFibSink: test-seam pattern isolating kernel syscalls from unit tests
    - Reconcile diff engine: compare new snapshot vs last_pushed, minimal add/del operations
    - Error-continue pattern: tracing::warn on FIB failure, reconcile loop never aborts

key-files:
  created:
    - src/fib/mod.rs
    - src/fib/task.rs
  modified:
    - Cargo.toml
    - src/lib.rs

key-decisions:
  - "async-trait used for FibSink instead of RPITIT: mockall 0.12 does not support return-position impl Trait in traits on stable Rust 2021"
  - "MockFibSink .returning() closures return Result<(), Error> directly (not Box::pin): async_trait desugars the trait, mock sees sync return type"
  - "No delete on gateway change — new add_route overwrites; del_route only for prefixes absent from new snapshot"
  - "FibSyncTask last_pushed replaced atomically at end of reconcile() — snapshot is the source of truth"

patterns-established:
  - "FibSink trait generic bound: FibSyncTask<F: FibSink> keeps mock and real impl interchangeable"
  - "reconcile() takes ownership of new HashMap, sets self.last_pushed = new at end"
  - "Two-pass diff: first add/update pass over new entries, then collect-and-delete pass over last_pushed keys absent from new"

requirements-completed: [FWD-01, FWD-02, FWD-03, FWD-05]

# Metrics
duration: 3min
completed: 2026-03-19
---

# Phase 4 Plan 01: FIB Sync Foundation Summary

**FibSink trait with mockall::automock, FibSyncTask reconcile actor diffing Loc-RIB snapshots into minimal kernel FIB add/del operations — 7 unit tests, zero Netlink syscalls in tests**

## Performance

- **Duration:** 3 min
- **Started:** 2026-03-19T08:22:56Z
- **Completed:** 2026-03-19T08:25:54Z
- **Tasks:** 1
- **Files modified:** 4

## Accomplishments

- FibSink trait defined with async_trait + mockall::automock, generating MockFibSink for unit testing
- FibSyncTask<F: FibSink> Tokio actor with reconcile() implementing add-on-new, add-on-gateway-change, delete-on-removal, error-continue semantics
- 7 unit tests cover all FWD-01/02/03/05 requirements with MockFibSink — no Netlink required in any test
- rtnetlink = "0.20" and async-trait = "0.1" added to Cargo.toml; 170 total lib tests pass with zero regressions

## Task Commits

Each task was committed atomically:

1. **Task 1: FibSink trait + FibSyncTask reconcile actor** - `c68e853` (feat)

**Plan metadata:** (docs commit follows)

## Files Created/Modified

- `src/fib/mod.rs` - FibSink async trait with automock; pub re-exports for FibCommand, FibSyncTask
- `src/fib/task.rs` - FibCommand::Sync enum, FibSyncTask<F> actor, reconcile() logic, 7 unit tests
- `Cargo.toml` - Added rtnetlink = "0.20", async-trait = "0.1"
- `src/lib.rs` - Added pub mod fib;

## Decisions Made

- Used async-trait instead of RPITIT: mockall 0.12 on stable Rust 2021 does not support return-position impl Trait in traits; async_trait macro was required for automock to compile.
- MockFibSink `.returning()` closures return `anyhow::Result<()>` directly (not `Box::pin(async { ... })`): async_trait desugars the trait definition so the generated mock sees a synchronous-style return type.
- No del_route on gateway change: when a prefix exists but the gateway changes, only add_route is called (overwrites the old route in the kernel); del_route is only issued when a prefix is entirely absent from the new snapshot.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] MockFibSink returning() type mismatch — Box::pin not required**
- **Found during:** Task 1 (compilation / test run)
- **Issue:** Plan suggested `Box::pin(async { Ok(()) })` as the returning pattern, but with async_trait, mockall generates mock methods that return `Result<(), Error>` directly (not a future), causing type mismatch compiler errors
- **Fix:** Changed all `.returning()` closures to return `Ok(())` or `Err(...)` directly
- **Files modified:** src/fib/task.rs
- **Verification:** `cargo test --lib fib` — all 7 tests pass
- **Committed in:** c68e853 (Task 1 commit)

---

**Total deviations:** 1 auto-fixed (Rule 1 - bug in plan's mock pattern example)
**Impact on plan:** Minimal — cosmetic change to test helper closures only. All behavior and acceptance criteria unchanged.

## Issues Encountered

None beyond the mock return type deviation documented above.

## Next Phase Readiness

- FibSink trait and FibSyncTask fully implemented and tested — ready for Plan 02 (RibManager → FibSyncTask wiring)
- NetlinkFibSink (concrete rtnetlink implementation) to be created in Plan 02 as `src/fib/netlink.rs`
- pub mod netlink is declared but commented out in mod.rs — Plan 02 will uncomment after creating the file

---
*Phase: 04-fib-and-packet-forwarding*
*Completed: 2026-03-19*
