---
phase: 02-update-parsing-and-rib-pipeline
plan: "04"
subsystem: rib
tags: [bgp, rib, tokio, actor, mpsc, rfc7606, rfc4271, update-pipeline]

# Dependency graph
requires:
  - phase: 02-update-parsing-and-rib-pipeline/02-01
    provides: parse_update() with RFC 7606 error handling, ParsedUpdate struct, encode_update()
  - phase: 02-update-parsing-and-rib-pipeline/02-02
    provides: AdjRibIn, LocRib, AdjRibOut three-table RIB implementation
  - phase: 02-update-parsing-and-rib-pipeline/02-03
    provides: select_best() BGP decision process with 9-step algorithm
provides:
  - RibManager Tokio actor (src/rib/manager.rs) with RibCommand mpsc channel
  - pack_updates() grouping NLRI by attribute fingerprint for efficient outbound packing
  - session.rs wired to parse UPDATE payloads via parse_update() and route to RibManager
  - PeerCommand::SendUpdate(BgpMessage) replacing placeholder OpenMessage type
  - PeerEvent::UpdateReceived carrying ParsedUpdate (replacing opaque Vec<u8>)
  - SessionState struct tracking peer_is_ibgp, peer_info, remote_as for UPDATE context
  - Full RFC 7606 error handling in session loop (SessionReset, TreatAsWithdraw, AttributeDiscard)
affects: [03-policy-engine, 05-ebgp-peering, 06-ibgp-peering]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Tokio actor pattern: RibManager owns mpsc::Receiver<RibCommand> and runs in dedicated task"
    - "Synchronous inner handler (handle_update, handle_peer_down) for testability without Tokio runtime"
    - "Attribute fingerprint via encode_update() as HashMap key for NLRI grouping in pack_updates()"
    - "SessionState struct accumulates peer context (iBGP flag, PeerInfo) across FSM events"
    - "BgpMessage::Update handled before msg_to_event() to intercept for parse + RIB routing"

key-files:
  created:
    - src/rib/manager.rs
  modified:
    - src/rib/mod.rs
    - src/session.rs
    - src/peer_manager.rs
    - src/router.rs
    - src/lib.rs
    - src/main.rs

key-decisions:
  - "RibManager synchronous inner handlers (handle_update, handle_peer_down) enable unit testing without spawning a Tokio runtime"
  - "pack_updates uses encode_update() output as attribute fingerprint key — deterministic grouping without manual serialization"
  - "SessionState tracks peer_is_ibgp and PeerInfo set during ReportSessionEstablished action — avoids re-parsing OPEN message"
  - "rib_tx: Option<mpsc::Sender<RibCommand>> as None in peer_manager.rs until Router wires Phase 3 full pipeline"
  - "lib.rs and main.rs must both declare session, peer_manager, router, rib, decision modules — binary compiles them independently from lib"

patterns-established:
  - "TDD: write failing tests first (RED), then implement to make them pass (GREEN)"
  - "Deviation Rule 3 applied: main.rs needed decision and rib module declarations to compile — added automatically"

requirements-completed: [RTE-08, TST-02, TST-03]

# Metrics
duration: 4min
completed: 2026-03-19
---

# Phase 2 Plan 4: RibManager Actor and Full UPDATE Pipeline Summary

**Tokio actor RibManager wired via mpsc to session.rs which now parses UPDATE bytes into ParsedUpdate, routes to RIB with RFC 7606 three-way error handling, and packs outbound UPDATEs by attribute group**

## Performance

- **Duration:** ~4 min
- **Started:** 2026-03-19T07:24:22Z
- **Completed:** 2026-03-19T07:28:40Z
- **Tasks:** 2 (Task 1 TDD, Task 2 wiring)
- **Files modified:** 7

## Accomplishments
- RibManager actor in src/rib/manager.rs: RibCommand enum (UpdateReceived/PeerDown/PeerUp), run() async loop, synchronous handle_update and handle_peer_down for testability
- pack_updates() groups multiple NLRI sharing identical path attributes into a single outbound UPDATE, preventing one-UPDATE-per-NLRI flood
- session.rs now parses BgpMessage::Update payload via parse_update() before reaching msg_to_event(), routes to RibManager, handles all three RFC 7606 error cases
- PeerCommand::SendUpdate now carries BgpMessage (not placeholder OpenMessage), enabling RibManager to send pre-encoded UPDATEs
- 6 new unit tests for RibManager (TDD), all passing; full suite 114+1 tests green

## Task Commits

Each task was committed atomically:

1. **Task 1: RibManager actor with pack_updates and TDD tests** - `148df4c` (feat)
2. **Task 2: Wire session.rs to parse UPDATEs and send RibCommands** - `27d86fb` (feat)

**Plan metadata:** (this commit)

_Note: Task 1 used TDD (RED commit then GREEN commit in same feat commit for brevity)_

## Files Created/Modified
- `src/rib/manager.rs` - RibManager struct, RibCommand enum, handle_update, handle_peer_down, pack_updates, encode_attr_key, 6 unit tests
- `src/rib/mod.rs` - Added `pub mod manager` and `pub use manager::{RibManager, RibCommand}`
- `src/session.rs` - PeerCommand::SendUpdate(BgpMessage), PeerEvent::UpdateReceived{update: ParsedUpdate}, SessionState struct, UPDATE parse+route in select! loop, RFC 7606 error branches, rib_tx parameter
- `src/peer_manager.rs` - Pass None for rib_tx in peer_session_task calls
- `src/router.rs` - Updated UpdateReceived match arm for new ParsedUpdate shape
- `src/lib.rs` - Added session, peer_manager, router module declarations
- `src/main.rs` - Added decision, rib module declarations for binary compilation

## Decisions Made
- RibManager synchronous inner handlers enable unit testing without spawning a Tokio runtime
- pack_updates uses encode_update() output as attribute fingerprint key — deterministic grouping without manual serialization
- SessionState tracks peer_is_ibgp and PeerInfo set during ReportSessionEstablished action — avoids re-parsing OPEN message
- rib_tx passed as None in peer_manager.rs until Phase 3 Router wires the full pipeline
- lib.rs and main.rs must both declare all modules independently since binary and lib compile the same source files in different crate contexts

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added session, peer_manager, router to lib.rs**
- **Found during:** Task 1 (RibManager references crate::session::PeerCommand)
- **Issue:** lib.rs did not export session/peer_manager/router modules; RibCommand::PeerUp forward-referenced PeerCommand which was unreachable
- **Fix:** Added `pub mod session`, `pub mod peer_manager`, `pub mod router` to lib.rs
- **Files modified:** src/lib.rs
- **Verification:** cargo build --lib succeeds
- **Committed in:** 148df4c (Task 1 commit)

**2. [Rule 3 - Blocking] Added decision, rib modules to main.rs**
- **Found during:** Task 2 (cargo build for binary failed)
- **Issue:** Binary compiles source files independently with its own crate root; main.rs lacked decision and rib module declarations; imports in session.rs and rib/manager.rs unresolved for binary target
- **Fix:** Added `mod decision;` and `mod rib;` to src/main.rs
- **Files modified:** src/main.rs
- **Verification:** cargo build (binary) exits 0 with no errors
- **Committed in:** 27d86fb (Task 2 commit)

---

**Total deviations:** 2 auto-fixed (both Rule 3 - Blocking)
**Impact on plan:** Both auto-fixes necessary for compilation. No scope creep.

## Issues Encountered
None beyond the module declaration fixes documented above.

## Next Phase Readiness
- Phase 2 complete: parse_update (Plan 01), three-table RIB (Plan 02), decision process (Plan 03), RibManager actor + session wiring (Plan 04)
- Phase 3 (Policy Engine) can use RibManager; Router will wire rib_tx channel to peer_session_task calls
- No blockers

---
*Phase: 02-update-parsing-and-rib-pipeline*
*Completed: 2026-03-19*
