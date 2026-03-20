---
phase: 12-route-refresh-mrai-policy-and-interop-validation
plan: 02
subsystem: bgp-rib
tags: [mrai, rfc4271, tokio-select, timer, rate-limiting, bgp-policy]

# Dependency graph
requires:
  - phase: 12-01
    provides: RibManager with route-refresh, RibCommand enum, send_outbound_updates pipeline

provides:
  - mrai_interval field on PeerConfig (Option<u64>, TOML-configurable per peer)
  - effective_mrai() helper: 30s eBGP default, 5s iBGP default, configured override
  - mrai_pending + mrai_last_flush per-peer MRAI state in RibManager
  - send_outbound_updates() is MRAI-aware: defers announcements, bypasses for withdrawals
  - flush_mrai_pending(): dispatches deferred announcements when timer expires
  - next_mrai_deadline(): returns earliest pending expiry for tokio::select! loop
  - run() refactored to tokio::select! with MRAI timer branch

affects: [interop-validation, containerlab-testing, phase-13]

# Tech tracking
tech-stack:
  added: [tokio::time::Instant, tokio::time::sleep_until, tokio::select!]
  patterns:
    - tokio::select! with pinned sleep_until for multi-timer event loop
    - Per-peer MRAI state tracking with HashMap<SocketAddr, bool> / HashMap<SocketAddr, Instant>
    - Withdrawal-bypass MRAI: snapshot prev adj_rib_out prefixes, diff after populate, send withdrawals immediately
    - Dedicated mrai_tests module with StdInstant vs tokio::time::Instant disambiguation

key-files:
  created: []
  modified:
    - src/config/types.rs
    - src/rib/manager.rs
    - src/management/server.rs

key-decisions:
  - "mrai_interval: Option<u64> on PeerConfig — None uses RFC 4271 defaults (30s eBGP, 5s iBGP), Some(v) overrides"
  - "Withdrawal bypass MRAI via prev_prefixes snapshot: snapshot adj_rib_out before populate_adj_rib_out(), diff determines which prefixes were removed, send withdrawal UPDATE immediately"
  - "send_outbound_updates() requires prev_prefixes arg — callers snapshot before populate; test callers pass HashMap::new() + set mrai_last_flush to long-ago epoch for immediate send"
  - "PeerUp initializes mrai_last_flush to Instant::now() - 1h (effectively elapsed) for immediate first advertisement"
  - "PeerDown removes peer from both mrai_pending and mrai_last_flush to prevent stale timer state"

patterns-established:
  - "tokio::select! pattern: pin sleep_until, select on rx.recv() or timer, flush on timer branch"
  - "Snapshot-diff pattern for withdrawal detection in MRAI-aware outbound pipeline"

requirements-completed: [RFRSH-06, RFRSH-07]

# Metrics
duration: 14min
completed: 2026-03-20
---

# Phase 12 Plan 02: MRAI Timer Enforcement Summary

**Per-peer MRAI timer (RFC 4271 §9.2.1.1) with tokio::select! run loop, 30s/5s eBGP/iBGP defaults, withdrawal bypass, and configurable override**

## Performance

- **Duration:** 14 min
- **Started:** 2026-03-20T05:53:30Z
- **Completed:** 2026-03-20T06:08:13Z
- **Tasks:** 1 (TDD: RED + GREEN combined)
- **Files modified:** 3

## Accomplishments

- Added `mrai_interval: Option<u64>` to `PeerConfig` — TOML-configurable per peer, `None` uses RFC defaults
- Implemented `effective_mrai()`: 30s for eBGP, 5s for iBGP, or configured value when set
- Per-peer `mrai_pending` and `mrai_last_flush` HashMaps track timer state in RibManager
- `send_outbound_updates()` is now MRAI-aware: snapshots old adj_rib_out prefix sets, sends withdrawals immediately (bypass MRAI), defers announcements when timer not elapsed
- `flush_mrai_pending()` dispatches deferred announcements for peers whose MRAI timer has expired
- `next_mrai_deadline()` returns the earliest pending expiry so `run()` can wake precisely
- `run()` loop refactored from `while let Some(cmd) = rx.recv()` to `tokio::select!` with pinned `sleep_until`
- 9 new MRAI-specific tests; all 306 existing tests continue to pass

## Task Commits

1. **Task 1: MRAI config field + per-peer timer state + batched flush** - `2996f03` (feat)

## Files Created/Modified

- `src/config/types.rs` — Added `mrai_interval: Option<u64>` field to `PeerConfig` with `#[serde(default)]`; 2 new deserialization tests
- `src/rib/manager.rs` — MRAI fields on `RibManager`, `effective_mrai()`, `next_mrai_deadline()`, `flush_mrai_pending()`, `send_announcements_to_peer()`, `snapshot_adj_rib_out_prefixes()`, refactored `send_outbound_updates()` and `run()`; 9 new tests in `mod mrai_tests`
- `src/management/server.rs` — Added `mrai_interval: None` to `PeerConfig` construction (gRPC path uses TOML default)

## Decisions Made

- **Withdrawal bypass via prev_prefixes snapshot:** `send_outbound_updates()` now takes `prev_prefixes: &HashMap<SocketAddr, HashSet<Ipv4Network>>`. Callers snapshot adj_rib_out prefix sets before `populate_adj_rib_out()`, then diff to find removed prefixes (withdrawals). Withdrawals are encoded and sent immediately regardless of MRAI state.
- **PeerUp initializes mrai_last_flush to `now - 1h`:** Ensures the first advertisement after a peer comes up is sent immediately without waiting for MRAI. PeerDown cleans up MRAI state to prevent stale timer entries.
- **Test module separation:** MRAI tests are in a dedicated `mod mrai_tests` (parallel to existing `mod route_refresh_tests`) with their own `use` imports, to avoid Rust's `std::time::Instant` vs `tokio::time::Instant` ambiguity within the outer `tests` module.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 2 - Missing Critical] Test infrastructure for send_outbound_updates() test callers**
- **Found during:** Task 1 (compilation of existing tests after signature change)
- **Issue:** Three existing tests in `soft_reconfig_tests` call `send_outbound_updates()` directly. Changing the signature to require `prev_prefixes` broke them. Additionally, MRAI timer logic would have deferred their sends (mrai_last_flush unset).
- **Fix:** Updated 3 test call sites to pass `&HashMap::new()` and initialize `mrai_last_flush` to `now - 1h` so MRAI timer is treated as elapsed.
- **Files modified:** src/rib/manager.rs
- **Verification:** All 306 tests pass
- **Committed in:** 2996f03

**2. [Rule 3 - Blocking] mrai_tests module placement**
- **Found during:** Task 1 (mrai tests outside test module scope)
- **Issue:** Initial attempt placed MRAI tests inside `route_refresh_tests` module, causing `PeerConfig`, `peer_a()`, `make_peer_info()` to be out of scope. Also `std::time::Instant` vs `tokio::time::Instant` ambiguity in scope.
- **Fix:** Created dedicated `mod mrai_tests` at file module level (parallel to `route_refresh_tests`) with explicit imports and `StdInstant` alias.
- **Files modified:** src/rib/manager.rs
- **Verification:** 9 MRAI tests compile and pass
- **Committed in:** 2996f03

---

**Total deviations:** 2 auto-fixed (1 missing critical infrastructure, 1 blocking scope error)
**Impact on plan:** Both fixes required for correctness. No scope creep — test infrastructure and module structure are necessary for implementation correctness.

## Issues Encountered

- `tokio::time::Instant` vs `std::time::Instant` name collision in Rust requires explicit aliasing (`use std::time::Instant as StdInstant`) in test modules that use both.
- Pre-existing clippy warnings (`-D warnings`) exist in `src/bgp/update.rs` and `src/bgp/codec.rs` — these are out of scope for this plan (no changes made to those files).

## Next Phase Readiness

- MRAI enforcement is in place; 12-03 (policy validation) and 12-04 (interop/containerlab) can proceed
- eBGP peers will experience 30s rate limiting on UPDATE storms; iBGP peers use 5s
- Withdrawals are sent immediately — no black-holing during MRAI windows
- BIRD must still be added to Containerlab topology (tracked blocker from STATE.md)

---
*Phase: 12-route-refresh-mrai-policy-and-interop-validation*
*Completed: 2026-03-20*
