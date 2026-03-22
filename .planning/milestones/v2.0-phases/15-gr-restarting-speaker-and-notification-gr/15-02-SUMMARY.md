---
phase: 15-gr-restarting-speaker-and-notification-gr
plan: "02"
subsystem: bgp-graceful-restart
tags: [gr, graceful-restart, rfc-4724, rfc-8538, selection-deferral, notification-gr, restarting-speaker]
dependency_graph:
  requires:
    - phase: 15-01
      provides: [gr-restarting-speaker-foundation, hard-reset-capability, selection-deferral-config, NotificationMessage.is_hard_reset]
  provides:
    - selection-deferral-state-machine
    - eor-to-all-peers-on-restart
    - notification-gr-classification
    - peer-down-reason-threading
  affects: [bgp-session-teardown, rib-outbound-advertisement, gr-convergence-flow]
tech-stack:
  added: []
  patterns: [tdd-red-green, reason-threading-pattern, deferral-aware-dispatch]
key-files:
  created: []
  modified:
    - src/bgp/fsm.rs
    - src/session.rs
    - src/router.rs
    - src/rib/manager.rs
key-decisions:
  - "handle_peer_down_with_reason() wraps handle_peer_down() — Hard Reset intercepts before GR stale retention path; cleaner than modifying handle_peer_down() directly"
  - "send_outbound_updates_deferral_aware() delegates to send_outbound_updates() when deferral is inactive — zero overhead on non-restarting path"
  - "deferral_pending_peers populated from PeerUp events only (not from config) — per RESEARCH.md Pitfall 6: peers that don't reconnect should not block deferral indefinitely"
  - "EoR sent via encode_update on empty ParsedUpdate — reuses existing encoding path instead of raw [0,0,0,0] bytes"

patterns-established:
  - "Reason threading pattern: SessionDownReason flows session → router → RibManager, enabling downstream behavioral dispatch without cross-layer knowledge"
  - "Deferral-aware dispatch: check deferral_active at send time, not at PeerUp — allows retroactive deferral without state migration"

requirements-completed: [GR-09, GR-10, GR-13]

# Metrics
duration: 8min
completed: "2026-03-21"
tasks: 2
files: 4
---

# Phase 15 Plan 02: Selection Deferral Timer, EoR-to-all-peers, and NOTIFICATION GR Summary

**Selection Deferral Timer state machine + non-hard-reset NOTIFICATION retains stale routes + EoR broadcast to all peers on convergence**

## Performance

- **Duration:** 8 min
- **Started:** 2026-03-21T05:21:01Z
- **Completed:** 2026-03-21T05:29:00Z
- **Tasks:** 2
- **Files modified:** 4

## Accomplishments

- RFC 8538 NOTIFICATION GR: session.rs captures `last_notification`, detects `is_hard_reset()`, enriches `NotificationReceived` → `NotificationReceivedGraceful` for GR peers with non-hard-reset subcodes
- RFC 4724 §4.1 Selection Deferral Timer: `deferral_active`/`deferral_deadline`/`deferral_pending_peers` fields; non-GR peers withheld from advertisements during restart window; GR-capable peers receive routes immediately
- Deferral ends on all-GR-peers-EoR OR timer expiry; `end_deferral()` sweeps all withheld peers and broadcasts EoR (empty UPDATE) to ALL connected peers
- `RibCommand::PeerDown` gains `reason: SessionDownReason` field threaded from session → router → RibManager; hard-reset on GR peer triggers immediate flush instead of stale retention

## Task Commits

Each task was committed atomically:

1. **Task 1: NOTIFICATION GR enrichment and PeerDown reason threading** - `99cf5b5` (feat)
2. **Task 2: Selection Deferral Timer and EoR-to-all-peers on restart** - `ea01737` (feat)

**Plan metadata:** (docs commit below)

## Files Created/Modified

- `src/bgp/fsm.rs` - Added `SessionDownReason::NotificationReceivedGraceful` variant
- `src/session.rs` - Added `last_notification`/`peer_supports_gr` to `SessionState`; enriches `ReportSessionDown` reason in `execute_actions`
- `src/router.rs` - Threads `reason` from `PeerEvent::SessionDown` to `RibCommand::PeerDown`
- `src/rib/manager.rs` - `RibCommand::PeerDown` reason field; `handle_peer_down_with_reason()`; deferral fields + state machine; `send_outbound_updates_deferral_aware()`; `check_deferral_timer()`; `end_deferral()`; `send_eor_to_all_peers()`; 8 new tests

## Decisions Made

- `handle_peer_down_with_reason()` wraps `handle_peer_down()` — Hard Reset intercepts before GR stale retention path; cleaner than modifying `handle_peer_down()` directly
- `send_outbound_updates_deferral_aware()` delegates to `send_outbound_updates()` when deferral is inactive — zero overhead on non-restarting path
- `deferral_pending_peers` populated from PeerUp events only (not from config) — per RESEARCH.md Pitfall 6: peers that don't reconnect should not block deferral indefinitely
- EoR sent via `encode_update` on empty `ParsedUpdate` — reuses existing encoding path instead of raw `[0,0,0,0]` bytes

## Deviations from Plan

None — plan executed exactly as written.

## Issues Encountered

**Structural issue: extra closing brace** — My initial edit to add new methods to `impl RibManager` inadvertently left a duplicate `}` that prematurely closed the impl block. This caused a compile error "unexpected closing delimiter". Fixed by removing the extra `}` during the GREEN phase — no behavior impact.

## Next Phase Readiness

- Phase 15 Plan 03 (integration test / Containerlab human verification) can proceed
- All RFC 4724 §4.1 restarting speaker logic is in place: R bit, Hard Reset, selection deferral, EoR broadcast, NOTIFICATION classification
- `cargo test` passes: 358 lib tests + 1 integration test

---
*Phase: 15-gr-restarting-speaker-and-notification-gr*
*Completed: 2026-03-21*
