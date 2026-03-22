---
phase: 14-gr-capability-helper-role-and-enhanced-route-refresh
plan: 02
subsystem: bgp
tags: [graceful-restart, rfc4724, rfc7313, rib-manager, session, eor, stalepath-timer, stale-routes]

# Dependency graph
requires:
  - phase: 14-gr-capability-helper-role-and-enhanced-route-refresh
    plan: 01
    provides: Route.is_stale field, AdjRibIn stale marking methods, PeerInfo.peer_supports_gr, stalepath_time config

provides:
  - GrState enum (NotCapable, Normal, StaleRetention, Converged) in RibManager
  - RibCommand::EorReceived variant
  - handle_peer_down GR branch: retains stale routes for GR-capable peers
  - handle_peer_down_non_gr: extracted non-GR teardown path
  - handle_eor_received: clears stale marks, cancels timer, transitions to Converged
  - stalepath_timers HashMap: per-peer deadline tracking
  - flush_expired_stalepath_timers: flushes stale routes on timer expiry
  - run() select! loop merging MRAI + stalepath deadlines
  - EoR detection in session.rs UPDATE dispatch (empty UPDATE -> EorReceived)

affects:
  - phase 14 plan 03 (Containerlab GR validation: consumes GR helper behavior)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "GrState stored in RibManager::gr_states HashMap; stalepath deadline stored separately in stalepath_timers HashMap"
    - "Stalepath timer deadline stored as std::time::Instant (not tokio Sleep) to allow sync test construction without runtime"
    - "EoR detected in session.rs UPDATE dispatch: withdrawn.is_empty() && attributes.is_empty() && nlri.is_empty()"
    - "FSM UpdateMsg always fired for EoR (hold timer reset) per RFC 4724 §2"

key-files:
  created: []
  modified:
    - src/rib/manager.rs
    - src/session.rs

key-decisions:
  - "Stalepath deadline stored as std::time::Instant (not tokio::time::Sleep) so handle_peer_down can be called in sync tests without a Tokio runtime"
  - "GrState::StaleRetention holds only peer_afis; timer info lives in stalepath_timers HashMap"
  - "EoR does not send PeerEvent::UpdateReceived — observers only see real route updates, not internal GR markers"
  - "AFI mismatch on reconnect: if new session supports GR, treat as valid (both sides IPv4 unicast); if new session drops GR, flush stale routes"

patterns-established:
  - "GR peer down: mark_peer_stale -> insert stalepath deadline -> update gr_states to StaleRetention; NO adj_rib_in.remove_peer"
  - "Non-GR peer down: handle_peer_down_non_gr removes all routes and sends withdrawals (existing behavior)"
  - "EoR path: clear_peer_stale -> remove deadline -> transition gr_states to Converged"
  - "Stalepath expiry: flush_expired_stalepath_timers called from run() timer branch after each select! wake"

requirements-completed: [GR-02, GR-03, GR-04, GR-05, GR-06, GR-07, GR-15]

# Metrics
duration: 35min
completed: 2026-03-21
---

# Phase 14 Plan 02: GR Helper State Machine Summary

**RFC 4724 GR helper state machine in RibManager with per-peer GrState tracking, stalepath timers, stale route retention on peer drop, EoR detection and clearance, and timer-expiry route flushing**

## Performance

- **Duration:** ~35 min
- **Started:** 2026-03-21T03:00:00Z
- **Completed:** 2026-03-21T03:35:00Z
- **Tasks:** 2
- **Files modified:** 2

## Accomplishments

- GrState enum (NotCapable, Normal, StaleRetention, Converged) added with per-peer tracking in RibManager
- handle_peer_down now branches on GR capability: GR peers retain stale routes and start stalepath timer; non-GR peers continue with existing teardown (no withdrawals for GR peers per RFC 4724 §4.2)
- Stalepath timer expiry flushes stale routes and sends withdrawals to remaining peers
- EoR detection in session.rs: empty UPDATE sends RibCommand::EorReceived instead of UpdateReceived; clears stale marks in RibManager
- PeerUp during StaleRetention cancels timer for valid GR reconnects; flushes routes if reconnecting peer lost GR support
- 12 new unit tests covering all GR state machine behaviors; full test suite 340/340 passing

## Task Commits

1. **Task 1: GR state machine in RibManager** - `415d5d6` (feat)
2. **Task 2: EoR detection in session.rs UPDATE dispatch** - `5d166e8` (feat)

## Files Created/Modified

- `src/rib/manager.rs` - Added GrState enum, EorReceived command, gr_states/stalepath_timers fields, handle_peer_down_non_gr, handle_eor_received, next_stalepath_deadline, flush_expired_stalepath_timers, updated run() select! loop, 12 new unit tests in gr_tests module
- `src/session.rs` - Added EoR detection in UPDATE dispatch Ok(parsed) branch; sends EorReceived vs UpdateReceived based on empty UPDATE check

## Decisions Made

- Stalepath deadline stored as `std::time::Instant` (not `tokio::time::Sleep`) — `tokio::time::sleep()` panics without a runtime, which would break synchronous unit tests. The deadline is converted to `tokio::time::Instant` only inside `next_stalepath_deadline()` which runs in the async context.
- `GrState::StaleRetention` stores only `peer_afis: Vec<(u16, u8)>` — timer info lives in the separate `stalepath_timers` HashMap. Simpler and avoids duplicating timing state.
- EoR does not emit `PeerEvent::UpdateReceived` — EoR is a GR-internal marker, not a meaningful route update for observers.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Changed stalepath timer storage from Pin<Box<Sleep>> to std::time::Instant**
- **Found during:** Task 1 (test execution)
- **Issue:** The plan specified `HashMap<SocketAddr, Option<Pin<Box<tokio::time::Sleep>>>>` but `tokio::time::sleep()` panics when called without a Tokio runtime, making synchronous unit tests impossible
- **Fix:** Stored `std::time::Instant` deadline instead; converted to `tokio::time::Instant` only in `next_stalepath_deadline()` (async context)
- **Files modified:** src/rib/manager.rs
- **Verification:** All 12 GR tests pass without runtime; timer logic verified through `flush_expired_stalepath_timers` test
- **Committed in:** 415d5d6 (Task 1 commit)

**2. [Rule 1 - Bug] Simplified GrState::StaleRetention struct fields**
- **Found during:** Task 1 (design)
- **Issue:** Plan specified `timer_started_at` and `stalepath_secs` fields in StaleRetention but timer info is redundant with `stalepath_timers` HashMap. Having two sources of truth for timer state would cause drift bugs.
- **Fix:** Removed `timer_started_at` and `stalepath_secs` from StaleRetention; deadline stored only in `stalepath_timers`
- **Files modified:** src/rib/manager.rs
- **Committed in:** 415d5d6 (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (both Rule 1 — design bugs that would have caused test failures or state drift)
**Impact on plan:** Both fixes necessary for correctness and testability. No scope creep.

## Issues Encountered

None beyond the deviations above.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- Plan 03 (Containerlab GR validation) can now validate the GR helper behavior end-to-end with FRR/BIRD peers
- GR-02 through GR-07 and GR-15 requirements completed
- 340 tests passing, 0 failures

---
*Phase: 14-gr-capability-helper-role-and-enhanced-route-refresh*
*Completed: 2026-03-21*
