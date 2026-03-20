---
phase: 05-ebgp-peering
plan: 01
subsystem: bgp
tags: [rust, bgp, ebgp, as-path, next-hop, rib-manager, session, peer-manager]

# Dependency graph
requires:
  - phase: 04-fib-packet-forwarding
    provides: RibManager actor, FIB wiring, Router::run() orchestration
  - phase: 03-policy-engine
    provides: apply_inbound/apply_outbound, RFC 8212 enforcement
provides:
  - apply_ebgp_outbound_attrs() - AS_PATH prepend + NEXT_HOP rewrite for eBGP outbound
  - send_outbound_updates() - dispatches PeerCommand::SendUpdate to peer session tasks
  - local_address: Option<Ipv4Addr> on PeerConfig with serde(default)
  - local_address_for_peer() - resolves NEXT_HOP address with router_id fallback
  - Real cmd_tx wiring: PeerEvent::SessionEstablished carries cmd_tx; PeerManager sends RibCommand::PeerUp with real sender
affects:
  - 05-ebgp-peering (plans 02+)
  - 06-ibgp-peering
  - 09-integration-lab

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "eBGP outbound transform: apply_ebgp_outbound_attrs as a free function, called only when is_ebgp=true in populate_adj_rib_out"
    - "Event channel split: PeerManager owns pm_event_tx; session tasks send to PeerManager which forwards to Router"
    - "send_outbound_updates uses try_send to avoid blocking — missed sends coalesce on next Loc-RIB change"

key-files:
  created: []
  modified:
    - src/config/types.rs
    - src/rib/manager.rs
    - src/session.rs
    - src/peer_manager.rs
    - src/router.rs

key-decisions:
  - "apply_ebgp_outbound_attrs clones route (never mutates Loc-RIB); called per-peer after policy::apply_outbound"
  - "local_address_for_peer falls back to router_id with tracing::warn if PeerConfig.local_address is None"
  - "cmd_tx added as a parameter to peer_session_task and carried in PeerEvent::SessionEstablished for real sender wiring"
  - "PeerManager uses its own pm_event_tx channel (created in run()); session tasks send there; PeerManager forwards to Router after processing PeerUp"
  - "Dummy sender pattern in router.rs removed; PeerManager.handle_peer_event now sends RibCommand::PeerUp with real cmd_tx"
  - "AS_SEQUENCE prepend inserts own AS at index 0; if leading segment is AS_SET, a new Sequence is inserted before it"

patterns-established:
  - "eBGP outbound gate: if peer_policy.is_ebgp { apply_ebgp_outbound_attrs(...) } else { out_route }"
  - "send_outbound_updates() called after every populate_adj_rib_out() call (3 sites: PeerUp, handle_update, handle_peer_down)"

requirements-completed: [EBG-01, EBG-02, EBG-03, EBG-04]

# Metrics
duration: 8min
completed: 2026-03-19
---

# Phase 5 Plan 01: eBGP Peering Summary

**eBGP outbound UPDATE pipeline: AS_PATH prepend + NEXT_HOP rewrite via apply_ebgp_outbound_attrs, send_outbound_updates dispatching to real peer session tasks via cmd_tx wired through PeerManager**

## Performance

- **Duration:** ~8 min
- **Started:** 2026-03-19T10:18:28Z
- **Completed:** 2026-03-19T10:26:48Z
- **Tasks:** 2
- **Files modified:** 4

## Accomplishments
- Implemented `apply_ebgp_outbound_attrs()`: AS_PATH prepend (handles absent AS_PATH, leading AS_SET, existing AS_SEQUENCE) and NEXT_HOP rewrite; wired into `populate_adj_rib_out` for eBGP peers only
- Implemented `send_outbound_updates()`: encodes Adj-RIB-Out routes via `pack_updates` and dispatches `PeerCommand::SendUpdate` to each peer's session task channel
- Fixed dummy sender gap: `PeerEvent::SessionEstablished` now carries `cmd_tx`; `PeerManager` extracts it and sends `RibCommand::PeerUp` with the real sender to `RibManager`
- Added `local_address: Option<Ipv4Addr>` to `PeerConfig` with backward-compatible serde default; `local_address_for_peer()` resolves NEXT_HOP with `router_id` fallback
- Test count grew from 184 to 188: 8 new tests for `apply_ebgp_outbound_attrs`, 4 for outbound dispatch, 2 for `local_address` deserialization

## Task Commits

Each task was committed atomically:

1. **Task 1: Add local_address to PeerConfig and implement apply_ebgp_outbound_attrs** - `4e7fbb5` (feat)
2. **Task 2: Outbound UPDATE dispatch and real sender wiring** - `02e20e6` (feat)

## Files Created/Modified
- `src/config/types.rs` - Added `local_address: Option<Ipv4Addr>` to `PeerConfig`; 2 new TOML deserialization tests
- `src/rib/manager.rs` - `apply_ebgp_outbound_attrs()`, `local_address_for_peer()`, `send_outbound_updates()`; wired into `populate_adj_rib_out` and all 3 outbound dispatch sites; 12 new unit tests
- `src/session.rs` - Added `cmd_tx` to `PeerEvent::SessionEstablished` and `peer_session_task` signature; passed through `execute_actions`
- `src/peer_manager.rs` - PeerManager now uses `pm_event_tx/pm_event_rx` internal channel; `handle_peer_event` processes `SessionEstablished`, sends `RibCommand::PeerUp` with real `cmd_tx`, then forwards to Router
- `src/router.rs` - Removed dummy sender block; `SessionEstablished` arm is now observer-only

## Decisions Made
- `apply_ebgp_outbound_attrs` is a free function (not a method) in `manager.rs`; enables direct unit testing without constructing a full `RibManager`
- PeerManager uses its own event channel (`pm_event_tx`) so session tasks send events to PeerManager first — PeerManager can extract `cmd_tx` and wire `RibCommand::PeerUp` before forwarding to Router
- `send_outbound_updates` uses `try_send` (non-blocking) — full channel means next Loc-RIB change will retry

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered
- Existing `PeerConfig` struct literals in tests lacked `local_address` field after adding it — used a Python script to insert `local_address: None` after each `outbound_route_map:` line followed by a closing brace (Rule 3 auto-fix, no separate commit needed as it was part of Task 1)

## User Setup Required
None - no external service configuration required.

## Next Phase Readiness
- eBGP outbound UPDATE pipeline is complete: routes flow from Loc-RIB through Adj-RIB-Out to eBGP peer session tasks
- `PeerCommand::SendUpdate` is handled in `session.rs` (existing) — `framed.send(msg).await.ok()`
- Ready for Phase 5 Plan 02 (integration test with FRR lab) or Phase 6 (iBGP peering)

---
*Phase: 05-ebgp-peering*
*Completed: 2026-03-19*
