---
phase: 01-bgp-types-codec-and-fsm
plan: 02
subsystem: bgp
tags: [rust, bgp, fsm, rfc4271, rfc6608, rfc9687]

# Dependency graph
requires:
  - phase: 01-bgp-types-codec-and-fsm plan 01
    provides: BgpMessage, OpenMessage, NotificationMessage, Capability types used in Event and Action enums
provides:
  - Pure BGP FSM (State/Event/Action enums, Fsm struct with handle() method)
  - Exhaustive (State, Event) match covering all 6 RFC 4271 states
  - Hold time negotiation logic (min of local and peer)
  - SendHoldTimer duration computation (max(480s, 2*negotiated))
  - RFC 6608 FSM error subcodes (1/2/3 for unexpected events in OpenSent/OpenConfirm/Established)
  - 21 unit tests covering happy path, timer expiry, hold time negotiation, error paths
affects:
  - 01-03 (Session task will drive this FSM; Peer Manager will instantiate Fsm per peer)
  - 02 (Phase 2 UPDATE parsing will add UpdateMsgBody event when parsing is complete)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Pure FSM pattern: handle() clones current state to avoid borrow conflicts, returns Vec<Action> with no I/O"
    - "Action enum as command pattern: callers execute I/O, FSM only computes what should happen"
    - "Catch-all arms for each state return RFC 6608 subcodes (1/2/3) rather than panicking"
    - "ManualStop handled before state-specific arms: Idle returns empty, all others send Cease + cleanup"

key-files:
  created:
    - src/bgp/fsm.rs
  modified:
    - src/bgp/mod.rs

key-decisions:
  - "Clone state at top of handle() to avoid Rust borrow conflicts in exhaustive match"
  - "ManualStop in Idle is a no-op (no TCP connection to close) — explicit separate arm before catch-all"
  - "hold_time negotiation: if either side is 0, treat as infinite (no keepalives) per RFC 4271"
  - "OpenSent TcpConnectionFails → Active (not Idle) to allow retry without resetting everything"

patterns-established:
  - "FSM::handle() returns Vec<Action> — callers are responsible for executing timers, I/O, and reporting"
  - "RFC 6608 subcodes encode which state produced the FSM error (1=OpenSent, 2=OpenConfirm, 3=Established)"
  - "compute_send_hold_timer() is a pure function — max(8min, 2*negotiated) per RFC 9687"

requirements-completed: [SES-01, SES-05, SES-06, SES-07, SES-09, TST-01]

# Metrics
duration: 2min
completed: 2026-03-19
---

# Phase 1 Plan 02: BGP FSM Summary

**Pure Rust BGP FSM with exhaustive (State, Event) match covering all 6 RFC 4271 states, hold time negotiation, RFC 6608 error subcodes, and RFC 9687 SendHoldTimer, with 21 unit tests all passing**

## Performance

- **Duration:** 2 min
- **Started:** 2026-03-19T06:16:57Z
- **Completed:** 2026-03-19T06:19:15Z
- **Tasks:** 1
- **Files modified:** 2

## Accomplishments

- Complete BGP FSM implementation: State (6), Event (18 variants), Action (16 variants), Fsm struct
- Exhaustive match on (State, Event) — compiler enforces no missing transitions
- Hold time negotiated to `min(configured, peer)` with hold_time=0 disabling keepalives
- SendHoldTimer = `max(480s, 2 * negotiated_hold_time)` per RFC 9687 §4.3
- RFC 6608 subcodes correctly applied: subcode 1 (OpenSent), 2 (OpenConfirm), 3 (Established)
- ManualStop from Idle is a no-op; from any other state sends Cease Notification + cleanup
- 21 unit tests covering happy path, hold time negotiation, all timer expiry paths, all error paths

## Task Commits

Each task was committed atomically:

1. **Task 1: BGP FSM — State, Event, Action enums and Fsm struct** - `c33875b` (feat)

**Plan metadata:** (docs commit follows)

## Files Created/Modified

- `src/bgp/fsm.rs` - State/Event/Action enums, Fsm struct, handle() exhaustive match, 21 unit tests
- `src/bgp/mod.rs` - Added `pub mod fsm;`

## Decisions Made

- Cloned `self.state` at the top of `handle()` to avoid borrow conflicts in the exhaustive match — Rust cannot move out of `self.state` while `self` is mutably borrowed
- ManualStop in Idle gets an explicit arm returning `vec![]` (no TCP connection exists, so no messages or cleanup needed)
- Hold time of 0 from either party is treated as "no keepalives" rather than negotiating to 0 — if local is 0 and peer is non-zero, uses peer hold time (no local keepalive constraint); if both are 0, no keepalive timer is started
- `TcpConnectionFails` in OpenSent transitions to Active (not Idle) — this preserves the retry possibility per RFC 4271

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- FSM is complete and all 39 library tests pass (21 new FSM + 18 prior)
- Plan 03 (Session task + Peer Manager) can now drive the FSM by calling `fsm.handle(event)` and executing the returned `Vec<Action>` in async Tokio tasks
- The FSM has no I/O coupling — it computes what should happen, callers do the actual work

---
*Phase: 01-bgp-types-codec-and-fsm*
*Completed: 2026-03-19*
