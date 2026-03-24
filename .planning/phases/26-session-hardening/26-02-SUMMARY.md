---
phase: 26-session-hardening
plan: 02
subsystem: bgp
tags: [rfc9003, bgp, cease-notification, shutdown-communication, grpc, cli]

# Dependency graph
requires:
  - phase: 25-bfd-bgp-integration
    provides: PeerCommand channel pattern and BfdShutdown handler (model for ShutdownWithReason)
  - phase: 24-cli
    provides: CLI dispatch_exec token matching, help_for_context, completer infrastructure
  - phase: 23-config-persistence
    provides: gRPC management server and ManagementCommand dispatch pattern
provides:
  - RFC 9003 Shutdown Communication encoder/decoder in NotificationMessage
  - PeerCommand::ShutdownWithReason dispatching Cease NOTIFICATION with UTF-8 reason
  - ClearPeer gRPC RPC routing operator-initiated shutdown with optional reason through management stack
  - last_shutdown_reason stored in SessionState, carried via PeerEvent::SessionDown, and exposed in NeighborState
  - CLI command: clear bgp peer X shutdown reason Y
  - show bgp neighbors X displays Last Shutdown Reason when present
affects: [26-01-gtsm, future-bgp-hardening]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - RFC 9003 length-prefixed UTF-8 data encoding in NOTIFICATION data field
    - Shutdown reason propagated through PeerEvent::SessionDown field (not a separate event)
    - PeerRuntimeState carries last_shutdown_reason with fallback preservation on reconnect

key-files:
  created: []
  modified:
    - src/bgp/messages.rs
    - src/session.rs
    - src/management/commands.rs
    - src/management/server.rs
    - src/router.rs
    - src/bin/cli/commands.rs
    - src/bin/cli/completer.rs
    - src/bin/cli/display.rs
    - proto/openrouter.proto
    - src/peer_manager.rs

key-decisions:
  - "last_shutdown_reason carried in PeerEvent::SessionDown (not separate event) — minimal change, existing propagation path"
  - "PeerRuntimeState preserves last_shutdown_reason across session reconnects (or(prev_shutdown_reason)) — persists until new session sends different reason"
  - "BgpNeighborSummary proto field 9 last_shutdown_reason as empty string (not optional) — consistent with other proto string fields in this codebase"

patterns-established:
  - "RFC 9003 1-byte length prefix + UTF-8 bytes in NOTIFICATION data, truncated at valid char boundary"
  - "Shutdown reason flows: session -> PeerEvent::SessionDown -> PeerRuntimeState -> NeighborState -> proto -> CLI display"

requirements-completed: [SHUT-01, SHUT-02, SHUT-03]

# Metrics
duration: 35min
completed: 2026-03-24
---

# Phase 26 Plan 02: Session Hardening — Shutdown Communication Summary

**RFC 9003 Shutdown Communication with `clear bgp peer X shutdown reason "text"` CLI, ClearPeer gRPC RPC, and received-reason logging + display in `show bgp neighbors`**

## Performance

- **Duration:** ~35 min
- **Started:** 2026-03-24T01:43:00Z
- **Completed:** 2026-03-24T02:18:30Z
- **Tasks:** 2
- **Files modified:** 10

## Accomplishments
- RFC 9003 encoder/decoder: `administrative_shutdown_with_reason()`, `administrative_reset_with_reason()`, `shutdown_reason()` with safe UTF-8 truncation at char boundary
- Full command chain: CLI `clear bgp peer X shutdown reason Y` → ClearPeer gRPC → ManagementCommand::ShutdownPeerWithReason → PeerCommand::ShutdownWithReason → Cease NOTIFICATION with 1-byte length + UTF-8 data
- Received shutdown reasons logged, stored in SessionState, propagated through PeerEvent::SessionDown to PeerRuntimeState and NeighborState, displayed in `show bgp neighbors`
- 8 tests for RFC 9003 encoder/decoder; 5 tests for CLI token parsing, display, and help completions
- Zero regressions: 528 lib tests + 50 CLI tests all passing

## Task Commits

1. **Task 1: RFC 9003 encoder/decoder and received-reason logging** - `dfbe8aa5` (feat)
2. **Task 2: ClearPeer gRPC RPC, CLI command, and NeighborState wiring** - `9c82171e` (feat)

## Files Created/Modified
- `src/bgp/messages.rs` - Added administrative_shutdown_with_reason/reset_with_reason constructors and shutdown_reason decoder; 8 unit tests
- `src/session.rs` - Added ShutdownWithReason PeerCommand variant, handler, last_shutdown_reason in SessionState, shutdown_reason field in PeerEvent::SessionDown
- `src/management/commands.rs` - Added ShutdownPeerWithReason ManagementCommand variant, last_shutdown_reason to NeighborState
- `src/management/server.rs` - Implemented clear_peer gRPC handler, wired last_shutdown_reason into BgpNeighborSummary proto
- `src/router.rs` - Added ShutdownPeerWithReason handler, last_shutdown_reason in PeerRuntimeState, wired into NeighborState construction
- `src/bin/cli/commands.rs` - clear bgp peer commands, ClearPeerRequest import, help entries, unit tests
- `src/bin/cli/completer.rs` - Added clear/bgp/peer/shutdown/reason sub-paths to exec completions
- `src/bin/cli/display.rs` - Show Last Shutdown Reason line in format_neighbor_detail when present; 2 tests
- `proto/openrouter.proto` - Added ClearPeer RPC + messages, last_shutdown_reason field to BgpNeighborSummary
- `src/peer_manager.rs` - Updated SessionDown pattern match to forward shutdown_reason field

## Decisions Made
- Carried `last_shutdown_reason` in `PeerEvent::SessionDown` as a new field rather than a separate event — the existing propagation path already forwarded SessionDown from session to PeerManager to Router, minimizing changes.
- `PeerRuntimeState.last_shutdown_reason` uses `or(prev_shutdown_reason)` — if the session reconnects and goes down without a reason, preserves the last known reason until a new one arrives.
- `BgpNeighborSummary.last_shutdown_reason` uses empty string (not proto optional) — consistent with how other nullable string fields are handled throughout this proto file.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Added last_shutdown_reason to PeerEvent::SessionDown**
- **Found during:** Task 1 (received-reason logging)
- **Issue:** SessionState.last_shutdown_reason is local to the session task; router.rs only receives PeerEvent messages and has no access to SessionState directly. Without threading it through PeerEvent, last_shutdown_reason could never reach NeighborState.
- **Fix:** Added `shutdown_reason: Option<String>` field to `PeerEvent::SessionDown`; updated all three SessionDown construction sites in session.rs and the forwarding site in peer_manager.rs.
- **Files modified:** src/session.rs, src/peer_manager.rs
- **Verification:** cargo test passes, SessionDown pattern matches updated in router.rs and peer_manager.rs
- **Committed in:** dfbe8aa5 (Task 1 commit)

---

**Total deviations:** 1 auto-fixed (Rule 1 - structural fix for data propagation)
**Impact on plan:** Required for SHUT-02 correctness ("visible in show bgp neighbors"). No scope creep.

## Issues Encountered
None — plan executed cleanly after the propagation fix.

## Next Phase Readiness
- RFC 9003 shutdown communication fully operational; ready for 26-01 GTSM if parallel
- shutdown_reason wiring complete end-to-end; no further state plumbing needed for v2.3 hardening
- 528 lib + 50 CLI tests passing; no regressions

---
*Phase: 26-session-hardening*
*Completed: 2026-03-24*
