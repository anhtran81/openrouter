---
phase: 21-fib-ipv6-sync
plan: 02
subsystem: fib
tags: [ipv6, netlink, fib, rib-manager, router]

requires:
  - phase: 21-fib-ipv6-sync plan 01
    provides: FibSinkV6 trait, FibCommandV6 enum, FibSyncTaskV6 actor, NetlinkFibV6 implementation

provides:
  - PeerConfig.interface_index: Option<u32> field for link-local OIF resolution
  - RibManager V6 FIB wiring (fib_tx_v6 field, with_fib_v6 builder, build_fib_snapshot_v6, trigger_fib_sync_v6)
  - Router::run() spawns NetlinkFibV6 + FibSyncTaskV6 and wires fib_tx_v6 into RibManager
  - 6 new unit tests in v6_fib_tests module

affects: [22-ipv6-peer-transport, fib, rib-manager]

tech-stack:
  added: []
  patterns:
    - "Parallel V6 FIB wiring mirrors IPv4 pattern (fib_tx / fib_tx_v6 pair)"
    - "Link-local OIF resolution via PeerConfig.interface_index lookup in build_fib_snapshot_v6"
    - "trigger_fib_sync_v6 always called alongside trigger_fib_sync at all 3 sync points"

key-files:
  created: []
  modified:
    - src/config/types.rs
    - src/rib/manager.rs
    - src/router.rs
    - src/management/server.rs

key-decisions:
  - "interface_index stored on PeerConfig not as a runtime lookup — TOML-configured per peer, simple and explicit"
  - "build_fib_snapshot_v6 excludes link-local routes when interface_index absent (warn + skip, not error) — non-fatal degradation"
  - "trigger_fib_sync_v6 uses try_send like IPv4 counterpart — pending syncs coalesce, no blocking"

patterns-established:
  - "V6 FIB snapshot builder pattern: loc_rib_v6.all_routes() + filter_map + link-local branch"
  - "is_ipv6_link_local helper: (segments[0] & 0xffc0) == 0xfe80"

requirements-completed: [FIB-01, FIB-02, FIB-03]

duration: 7min
completed: 2026-03-22
---

# Phase 21 Plan 02: FIB IPv6 Sync Wiring Summary

**V6 FIB end-to-end path completed: LocRibV6 changes now trigger kernel IPv6 route installation via NetlinkFibV6 with link-local OIF resolution from PeerConfig.interface_index**

## Performance

- **Duration:** 7 min
- **Started:** 2026-03-22T07:25:43Z
- **Completed:** 2026-03-22T07:32:20Z
- **Tasks:** 2
- **Files modified:** 4

## Accomplishments

- Added `interface_index: Option<u32>` to PeerConfig for link-local next-hop OIF resolution (fe80::/10)
- Wired V6 FIB channel into RibManager: `fib_tx_v6`, `with_fib_v6()`, `build_fib_snapshot_v6()`, `trigger_fib_sync_v6()` — called at all 3 existing trigger_fib_sync() call sites
- Router::run() now spawns NetlinkFibV6 + FibSyncTaskV6 and chains `.with_fib_v6(fib_tx_v6)` onto RibManager
- 6 new unit tests in `v6_fib_tests` module covering global NH, no NH, link-local with/without OIF, peer-down sync, no-fib-tx safety

## Task Commits

1. **Task 1: PeerConfig interface_index and RibManager V6 FIB wiring** - `9c77aa0` (feat)
2. **Task 2: Router V6 FIB actor spawn** - `f49db5c` (feat)

## Files Created/Modified

- `src/config/types.rs` - Added `interface_index: Option<u32>` field to PeerConfig
- `src/rib/manager.rs` - Added fib_tx_v6 field, with_fib_v6 builder, build_fib_snapshot_v6, trigger_fib_sync_v6, is_ipv6_link_local; 6 new unit tests
- `src/router.rs` - Spawns NetlinkFibV6 + FibSyncTaskV6, wires fib_tx_v6 into RibManager
- `src/management/server.rs` - Added `interface_index: None` to PeerConfig literal in gRPC config builder

## Decisions Made

- interface_index stored on PeerConfig (TOML-configured) rather than resolved at runtime — explicit, no runtime netlink calls needed for OIF lookup
- Link-local routes excluded with warning when interface_index absent — non-fatal degradation preserves global-NH routes in FIB
- trigger_fib_sync_v6 uses try_send matching IPv4 pattern — coalescing semantics, no blocking on full channel

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed missing interface_index field in PeerConfig struct literals across test modules and management server**

- **Found during:** Task 1 (adding interface_index field to PeerConfig)
- **Issue:** 35+ PeerConfig struct literals in test modules and management/server.rs needed the new field — Rust struct exhaustiveness requires all fields at construction sites
- **Fix:** Added `interface_index: None` to all PeerConfig literal constructions (tests in manager.rs, server.rs gRPC builder)
- **Files modified:** src/rib/manager.rs, src/management/server.rs
- **Verification:** `cargo build` exits 0, all 474 tests pass
- **Committed in:** 9c77aa0 (Task 1 commit)

---

**Total deviations:** 1 auto-fixed (Rule 1 - exhaustiveness fix for new struct field)
**Impact on plan:** Necessary side effect of adding the new field. No scope creep.

## Issues Encountered

None — plan executed cleanly.

## Next Phase Readiness

- V6 FIB end-to-end path complete: LocRibV6 -> trigger_fib_sync_v6 -> FibCommandV6::Sync -> FibSyncTaskV6 -> NetlinkFibV6 -> kernel
- Phase 22 (IPv6 peer transport) can now rely on full FIB sync being wired
- Blocker in STATE.md for Phase 21 (interface_index lookup) resolved by adding the field to PeerConfig

---
*Phase: 21-fib-ipv6-sync*
*Completed: 2026-03-22*
