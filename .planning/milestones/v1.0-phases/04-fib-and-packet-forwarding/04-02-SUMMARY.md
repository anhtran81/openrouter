---
phase: 04-fib-and-packet-forwarding
plan: 02
subsystem: fib
tags: [rust, rtnetlink, netlink, fib, rib, bgp, route-forwarding]

# Dependency graph
requires:
  - phase: 04-01
    provides: FibSink trait, FibCommand::Sync enum, FibSyncTask reconcile actor, MockFibSink
  - phase: 02-04
    provides: RibManager actor, loc_rib.all_routes(), Route::next_hop()
provides:
  - NetlinkFib implementing FibSink via rtnetlink 0.20 RouteMessageBuilder (add + delete routes)
  - RouterConfig.connected_prefixes for next-hop reachability validation
  - RibManager.fib_tx + with_fib() builder method
  - RibManager.build_fib_snapshot() with connected-prefix reachability filter
  - RibManager.trigger_fib_sync() called at end of handle_update and handle_peer_down
affects: [05-ebgp-peering, 06-ibgp-peering, 04-03]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "try_send for FIB sync coalescing: pending sync is intentionally dropped — reconcile loop handles drift"
    - "connected_prefixes reachability check: routes with unreachable next-hops excluded from FIB with tracing::warn"
    - "with_fib() builder pattern for optional channel wiring on RibManager"

key-files:
  created:
    - src/fib/netlink.rs
  modified:
    - src/config/types.rs
    - src/fib/mod.rs
    - src/rib/manager.rs
    - src/policy/mod.rs

key-decisions:
  - "async_trait applied on NetlinkFib FibSink impl — matches Plan 01 trait definition using async-trait crate"
  - "try_send for trigger_fib_sync: channel-full means sync already pending; coalescing is intentional at lab scale"
  - "connected_prefixes: Vec<Ipv4Network> with serde(default) — existing configs without the field keep working (empty vec → all next-hops excluded with warning)"

patterns-established:
  - "FIB sync trigger pattern: call trigger_fib_sync() as last line of both handle_update and handle_peer_down"
  - "Next-hop reachability: check net.contains(nh) against each connected_prefix; exclude with tracing::warn if not reachable"

requirements-completed: [FWD-01, FWD-02, FWD-03]

# Metrics
duration: 5min
completed: 2026-03-19
---

# Phase 4 Plan 02: FIB Wiring Summary

**NetlinkFib production FibSink via rtnetlink 0.20 RouteMessageBuilder + RibManager wired to FIB with connected-prefix next-hop reachability filter and 6 new unit tests**

## Performance

- **Duration:** 5 min
- **Started:** 2026-03-19T08:28:41Z
- **Completed:** 2026-03-19T08:33:49Z
- **Tasks:** 2
- **Files modified:** 5

## Accomplishments
- Created `src/fib/netlink.rs` with `NetlinkFib` implementing `FibSink` using `rtnetlink 0.20` `RouteMessageBuilder` for both RTM_NEWROUTE and RTM_DELROUTE
- Added `connected_prefixes: Vec<Ipv4Network>` to `RouterConfig` with `serde(default)` for backward compatibility
- Wired `RibManager` to FIB: `fib_tx` field, `with_fib()` builder, `build_fib_snapshot()` with reachability filter, `trigger_fib_sync()` at end of `handle_update` and `handle_peer_down`
- All 176 lib tests pass (19 manager tests, 6 new fib_sync_* tests)

## Task Commits

Each task was committed atomically:

1. **Task 1: NetlinkFib production FibSink + connected_prefixes config field** - `7b97c0a` (feat)
2. **Task 2: RibManager FIB wiring + next-hop reachability filter** - `cd78f32` (feat)

**Plan metadata:** (docs commit follows)

_Note: TDD task (Task 2) had RED phase (tests written first, failed to compile), then GREEN (implementation made all pass)_

## Files Created/Modified
- `src/fib/netlink.rs` - NetlinkFib struct implementing FibSink via rtnetlink 0.20
- `src/fib/mod.rs` - Uncommented `pub mod netlink;` (was deferred in Plan 01)
- `src/config/types.rs` - Added `connected_prefixes: Vec<Ipv4Network>` with `#[serde(default)]`
- `src/rib/manager.rs` - Added fib_tx field, with_fib(), build_fib_snapshot(), trigger_fib_sync(), 6 new tests, updated existing RouterConfig struct literals
- `src/policy/mod.rs` - Updated RouterConfig struct literals in tests to include connected_prefixes field

## Decisions Made
- `async_trait` applied on `NetlinkFib` impl block — consistent with how `FibSink` trait was defined in Plan 01
- `try_send` in `trigger_fib_sync` — channel-full means a sync is already pending; coalescing is intentional and the reconcile loop in FibSyncTask handles drift
- `connected_prefixes` defaults to empty Vec — existing configs continue working but all next-hops fail reachability check with `tracing::warn` log (explicit warning surfaced)

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Updated RouterConfig struct literals in test modules to include new connected_prefixes field**
- **Found during:** Task 1 (after adding connected_prefixes to RouterConfig)
- **Issue:** All RouterConfig struct literal constructions in src/rib/manager.rs tests and src/policy/mod.rs tests failed to compile with E0063 (missing field)
- **Fix:** Added `connected_prefixes: vec![]` to all 8 affected struct literals across manager.rs and policy/mod.rs
- **Files modified:** src/rib/manager.rs, src/policy/mod.rs
- **Verification:** `cargo test --lib` passes with 176 tests
- **Committed in:** 7b97c0a (Task 1 commit) for manager.rs; cd78f32 (Task 2 commit) for policy/mod.rs

---

**Total deviations:** 1 auto-fixed (Rule 1 - struct literal update required by new field)
**Impact on plan:** Necessary update to keep all existing tests compiling after RouterConfig schema change. No scope creep.

## Issues Encountered
None - both tasks proceeded as planned after the struct literal fix.

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- NetlinkFib is ready for integration testing in Plan 03 (Containerlab)
- RibManager FIB wiring is fully unit-tested with MockFibSink pattern
- connected_prefixes can be populated in TOML config for production use
- Full control-plane path is wired: BGP UPDATE → RibManager → Loc-RIB → FibSyncTask → NetlinkFib → kernel

---
*Phase: 04-fib-and-packet-forwarding*
*Completed: 2026-03-19*
