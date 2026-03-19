---
phase: 01-bgp-types-codec-and-fsm
plan: 03
subsystem: bgp
tags: [tokio, tokio-util, futures, codec, framed, fsm, peer-manager, session, bgp]

# Dependency graph
requires:
  - phase: 01-01
    provides: BgpCodec (Framed decoder/encoder), BgpMessage, OpenMessage, NotificationMessage
  - phase: 01-02
    provides: Fsm::handle() returning Vec<Action>, all State/Event/Action enums

provides:
  - peer_session_task async fn — Framed<TcpStream, BgpCodec> select! loop driving Fsm
  - PeerManager — spawns per-peer tasks, TcpListener on port 179, IP whitelist, collision detection
  - Router — thin coordinator wiring PeerManager to event channel
  - resolve_collision — RFC 4271 §6.8 higher-BGP-ID-wins logic
  - Binary entrypoint with clap --config flag and tracing initialization

affects:
  - 02-update-parsing-and-rib-pipeline
  - 05-ebgp-peering

# Tech tracking
tech-stack:
  added:
    - futures = 0.3 (StreamExt/SinkExt for Framed<TcpStream>)
  patterns:
    - Tokio actor pattern: peer_session_task owns Framed, drives FSM via select! loop
    - Timer-as-Option<Pin<Box<Sleep>>>: None means not running, avoids spurious wakeups
    - Action executor iterates Vec<Action>, defers CloseTcpConnection to end of batch
    - PeerManager retry loop: outgoing spawns reconnect every 5s after session end, 30s on connect fail

key-files:
  created:
    - src/session.rs
    - src/peer_manager.rs
    - src/router.rs
    - tests/session_isolation.rs
  modified:
    - src/main.rs
    - Cargo.toml

key-decisions:
  - "futures = 0.3 added for StreamExt/SinkExt on Framed (no tokio-stream needed)"
  - "execute_actions defers CloseTcpConnection to end of batch to preserve Notification-before-Close ordering"
  - "InitiateTcpConnect action ignored in session task — reconnect handled by PeerManager retry loop"
  - "StartKeepaliveTimer does NOT consume the immediate first tick to prevent double-fire in select!"
  - "PeerManager port 179 bind failure is non-fatal for outgoing sessions (logs error, continues)"

patterns-established:
  - "Timer pattern: Option<Pin<Box<Sleep>>> — None means disabled, Some means running"
  - "Session isolation: each FSM is fully independent in-memory; hold timer on A cannot affect B"
  - "Action executor: process all actions in order, CloseTcpConnection is last"

requirements-completed:
  - SES-08
  - SES-10

# Metrics
duration: 6min
completed: 2026-03-19
---

# Phase 1 Plan 03: Session Task and Peer Manager Summary

**Tokio actor peer_session_task with Framed<TcpStream, BgpCodec> select! loop + PeerManager with IP whitelist, RFC 4271 §6.8 collision detection, and TDD-verified peer FSM isolation**

## Performance

- **Duration:** 6 min
- **Started:** 2026-03-19T06:21:31Z
- **Completed:** 2026-03-19T06:27:53Z
- **Tasks:** 2 (Task 1: session task; Task 2: peer manager + TDD)
- **Files modified:** 6

## Accomplishments
- peer_session_task drives BGP FSM via cancel-safe Framed<TcpStream, BgpCodec> select! loop — all TCP reads go through Framed, no direct TcpStream::read calls
- PeerManager spawns per-peer outgoing tasks with retry, accepts incoming on port 179 with IP whitelist enforcement before any BGP exchange
- resolve_collision correctly implements RFC 4271 §6.8: higher BGP Identifier wins; outgoing kept if local wins, incoming kept if peer wins
- TDD: RED phase (2 of 4 collision tests fail), GREEN phase (all 4 pass), plus isolation integration test confirms FSM state independence

## Task Commits

Each task was committed atomically:

1. **Task 1: Peer session task** - `c4e0ae2` (feat)
2. **Task 2 RED: Failing collision tests + isolation test** - `d818add` (test)
3. **Task 2 GREEN: Full PeerManager + Router implementation** - `d88fece` (feat)

**Plan metadata:** (docs commit — created after summary)

_Note: Task 2 used TDD — separate test (RED) and implementation (GREEN) commits_

## Files Created/Modified
- `src/session.rs` - peer_session_task with Framed + select! + execute_actions for all Action variants
- `src/peer_manager.rs` - PeerManager struct, resolve_collision, IP whitelist, 4 collision unit tests
- `src/router.rs` - Router thin coordinator spawning PeerManager and routing PeerEvents
- `src/main.rs` - Updated with clap CLI (--config flag), mod declarations, tracing init
- `tests/session_isolation.rs` - Integration test: hold timer on FSM-A does not affect FSM-B state
- `Cargo.toml` - Added futures = 0.3, [lib] and [[bin]] sections

## Decisions Made
- Added `futures = 0.3` crate for `StreamExt`/`SinkExt` traits — `tokio-util 0.7`'s Framed implements `Stream` via `futures-core` but `.next()` requires `StreamExt` from the `futures` crate
- `execute_actions` defers `CloseTcpConnection` to end of action batch — FSM already emits `SendMessage(Notification)` before `CloseTcpConnection` in its action vec; deferred close guarantees the ordering is preserved even if Notification send is async
- `InitiateTcpConnect` action is a no-op in `peer_session_task` — PeerManager's retry loop owns reconnect logic; the session task does not self-reconnect
- `StartKeepaliveTimer` does not consume the first interval tick — the immediate first tick is consumed to avoid double-fire on the initial keepalive

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added futures = 0.3 dependency for StreamExt/SinkExt**
- **Found during:** Task 1 (peer_session_task implementation)
- **Issue:** `framed.next()` and `framed.send()` require `StreamExt`/`SinkExt` traits; `tokio-util` does not re-export these — build failed with E0599
- **Fix:** Added `futures = "0.3"` to `[dependencies]` in Cargo.toml
- **Files modified:** Cargo.toml
- **Verification:** `cargo build` exits 0
- **Committed in:** c4e0ae2 (Task 1 commit)

**2. [Rule 3 - Blocking] Fixed keepalive timer async block type mismatch**
- **Found during:** Task 1 (select! loop compilation)
- **Issue:** `if/else` arms in select! keepalive branch had incompatible types: `()` vs `Instant`
- **Fix:** Changed to `match keepalive_timer.as_mut()` with explicit unit return in both arms
- **Files modified:** src/session.rs
- **Verification:** `cargo build` exits 0
- **Committed in:** c4e0ae2 (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (both Rule 3 - Blocking)
**Impact on plan:** Both fixes were required for compilation. No scope creep. All planned features implemented.

## Issues Encountered
- tokio-util 0.7 Framed does not expose `.next()` or `.send()` without importing external `StreamExt`/`SinkExt` — resolved by adding `futures` dependency
- keepalive timer `if/else` type mismatch in `tokio::select!` required refactor to `match` pattern

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- Phase 1 complete: BGP types (Plan 01), FSM (Plan 02), and session/peering (Plan 03) all done
- Phase 2 can begin: UPDATE message parsing and RIB pipeline
- The peer_session_task PeerEvent::UpdateReceived currently carries opaque Vec<u8> — Phase 2 will parse UPDATE path attributes
- PeerManager collision detection is structurally in place; full collision resolution (sending CEASE on the loser) needs Phase 2 integration

---
*Phase: 01-bgp-types-codec-and-fsm*
*Completed: 2026-03-19*
