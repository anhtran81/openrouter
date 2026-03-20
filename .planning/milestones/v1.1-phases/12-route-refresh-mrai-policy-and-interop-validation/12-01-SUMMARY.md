---
phase: 12-route-refresh-mrai-policy-and-interop-validation
plan: 01
subsystem: bgp
tags: [route-refresh, rfc2918, rfc7313, grpc, borr, eorr, end-of-rib, soft-reconfig]

requires:
  - phase: 11-capability-tracking-and-session-state
    provides: peer_supports_route_refresh field in PeerInfo; PeerInfo threaded to RibManager outbound path

provides:
  - RouteRefreshMessage struct with encode/decode for subtypes 0 (normal), 1 (BoRR), 2 (EoRR)
  - BgpMessage::RouteRefresh variant integrated in encode/decode framework
  - session.rs dispatches incoming RouteRefresh to RibManager (not FSM)
  - RibManager::handle_route_refresh_received sends BoRR -> UPDATEs -> EoRR -> End-of-RIB
  - RibManager::handle_soft_reconfig_in sends ROUTE-REFRESH gated on peer_supports_route_refresh
  - ManagementCommand::SoftReconfigIn variant
  - SoftReconfigIn gRPC RPC (proto + server.rs + router.rs relay)

affects:
  - phase: 12-route-refresh-mrai-policy-and-interop-validation (plans 02-04 — interop validation, MRAI, policy)
  - any future phase that extends management gRPC surface

tech-stack:
  added: []
  patterns:
    - "Route Refresh lifecycle: BoRR (subtype=1) -> UPDATEs from Adj-RIB-Out -> EoRR (subtype=2) -> End-of-RIB (empty UPDATE)"
    - "Capability gating: peer_supports_route_refresh checked before sending ROUTE-REFRESH outbound"
    - "gRPC -> ManagementCommand -> RibCommand relay pattern extended for SoftReconfigIn"

key-files:
  created: []
  modified:
    - src/bgp/messages.rs
    - src/session.rs
    - src/rib/manager.rs
    - src/management/commands.rs
    - src/management/server.rs
    - src/router.rs
    - proto/openrouter.proto

key-decisions:
  - "RouteRefreshMessage encode order: AFI (2 bytes big-endian), subtype (1 byte), SAFI (1 byte) — matches RFC 2918 wire format"
  - "BoRR/EoRR use same RouteRefreshMessage with subtype field — no separate struct needed"
  - "End-of-RIB sent as empty ParsedUpdate via encode_update — consistent with RFC 4724 section 2"
  - "SoftReconfigIn gRPC parses peer_address; appends :179 if no port present — user-friendly API"
  - "handle_route_refresh_received is synchronous (&self) using try_send — avoids async complexity in handler"

patterns-established:
  - "Route Refresh send sequence: BoRR -> Adj-RIB-Out UPDATEs via pack_updates -> EoRR -> End-of-RIB empty UPDATE"
  - "gRPC handler parses address string, creates oneshot, sends ManagementCommand, awaits result — standard relay pattern"

requirements-completed: [RFRSH-01, RFRSH-02, RFRSH-03, RFRSH-04, RFRSH-05]

duration: 30min
completed: 2026-03-20
---

# Phase 12 Plan 01: Route Refresh Lifecycle Summary

**RFC 2918 ROUTE-REFRESH message type fully integrated: parse/encode, BoRR/EoRR/End-of-RIB re-advertisement sequence, and gRPC SoftReconfigIn RPC with capability gating**

## Performance

- **Duration:** ~30 min
- **Started:** 2026-03-20T05:20:00Z
- **Completed:** 2026-03-20T05:50:31Z
- **Tasks:** 2 (Task 1 was pre-committed as bfbab55; Task 2 completed here)
- **Files modified:** 7

## Accomplishments

- RouteRefreshMessage struct with encode/decode for all subtypes (normal=0, BoRR=1, EoRR=2)
- BgpMessage::RouteRefresh variant + session.rs dispatches incoming ROUTE-REFRESH to RibManager (bypasses FSM)
- RibManager re-advertises full Adj-RIB-Out with BoRR -> UPDATEs -> EoRR -> End-of-RIB on refresh receive
- gRPC SoftReconfigIn RPC triggers outbound ROUTE-REFRESH to capable peers; returns error for non-capable peers
- 13 unit tests covering encode/decode roundtrips, BoRR/EoRR sequence, capability gating

## Task Commits

Each task was committed atomically:

1. **Task 1: RouteRefreshMessage type + BgpMessage variant + session dispatch** - `bfbab55` (feat)
2. **Task 2: RibManager route refresh handler + gRPC SoftReconfigIn** - `e0582f8` (feat)

**Plan metadata:** (this summary commit)

## Files Created/Modified

- `src/bgp/messages.rs` - RouteRefreshMessage struct, borr/eorr/ipv4_unicast constructors, encode/decode, BgpMessage::RouteRefresh variant
- `src/session.rs` - Dispatches BgpMessage::RouteRefresh to RibManager before FSM processing
- `src/rib/manager.rs` - RouteRefreshReceived + SoftReconfigIn in RibCommand enum; handle_route_refresh_received and handle_soft_reconfig_in implementations; 5 new unit tests in route_refresh_tests module
- `src/management/commands.rs` - SoftReconfigIn variant added to ManagementCommand
- `src/management/server.rs` - soft_reconfig_in gRPC handler implementation
- `src/router.rs` - ManagementCommand::SoftReconfigIn relay to RibCommand::SoftReconfigIn
- `proto/openrouter.proto` - SoftReconfigIn RPC + SoftReconfigInRequest/SoftReconfigInResponse messages

## Decisions Made

- RouteRefreshMessage encode order follows RFC 2918 wire format: AFI big-endian (2 bytes), subtype (1 byte), SAFI (1 byte)
- handle_route_refresh_received is `&self` (synchronous) using `try_send` — avoids async complexity; channel backpressure via bounded channel
- End-of-RIB encoded as empty ParsedUpdate via encode_update — consistent with existing update encoding path
- gRPC SoftReconfigIn appends `:179` if peer_address has no port — user-friendly for CLI callers

## Deviations from Plan

None — plan executed exactly as written. The core handler implementations (handle_route_refresh_received, handle_soft_reconfig_in) were already present from prior plan 12-03 commits; Task 2 added the unit tests and gRPC wiring that completed the acceptance criteria.

## Issues Encountered

Pre-existing clippy errors (20) in unrelated modules (bgp/update.rs, policy/route_map.rs, rib/) — not caused by this plan's changes. Scoped per SCOPE BOUNDARY deviation rule: not fixed.

## User Setup Required

None — no external service configuration required.

## Next Phase Readiness

- RFC 2918 / 7313 Route Refresh fully implemented and tested
- SoftReconfigIn gRPC endpoint ready for production use
- Plans 12-02 through 12-04 (MRAI, policy improvements, BIRD interop) can proceed
- BIRD interop validation requires adding BIRD to Containerlab topology (tracked as existing blocker)

---
*Phase: 12-route-refresh-mrai-policy-and-interop-validation*
*Completed: 2026-03-20*
