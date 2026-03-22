---
phase: 19-ipv6-rib-tables
plan: "02"
subsystem: rib
tags: [bgp, ipv6, mp-bgp, rfc4760, rfc4724, rib, adj-rib-in, loc-rib, adj-rib-out, graceful-restart]

# Dependency graph
requires:
  - phase: 19-01
    provides: RouteV6, AdjRibInV6, LocRibV6, AdjRibOutV6, select_best_v6 — the V6 RIB data structures and decision function

provides:
  - RibCommand::EorReceived with afi/safi fields (AFI-aware EoR dispatch)
  - session.rs IPv6 EoR detection from empty MpUnreachNlri (AFI=2/SAFI=1)
  - handle_eor_received dispatches stale clearing to adj_rib_in (afi=1) or adj_rib_in_v6 (afi=2)
  - handle_update processes MpReachNlri (AFI=2/SAFI=1) into adj_rib_in_v6 with select_best_v6
  - handle_update processes MpUnreachNlri (AFI=2/SAFI=1) withdrawals from adj_rib_in_v6
  - populate_adj_rib_out_v6 builds outbound V6 routes gated on peer_supports_ipv6_unicast
  - send_outbound_updates dispatches V6 routes as MpReachNlri to IPv6-capable peers
  - GR stale marking/clearing mirrored for V6 tables in handle_peer_down/handle_peer_down_non_gr

affects:
  - phase 20 (IPv6 inbound policy)
  - phase 21 (IPv6 FIB sync)
  - phase 22 (dual-stack Containerlab validation)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Parallel V6 processing blocks in handle_update — additive, not generic"
    - "AFI dispatch at RibManager boundary — session stays AFI-agnostic"
    - "EoR afi/safi carried in RibCommand for correct stale-table routing"
    - "populate_adj_rib_out_v6 mirrors populate_adj_rib_out pattern with IPv6 peer gating"
    - "V6 outbound bypasses IPv4 MRAI (sent immediately alongside MRAI-deferred IPv4)"

key-files:
  created: []
  modified:
    - src/rib/manager.rs
    - src/session.rs

key-decisions:
  - "V6 outbound bypasses IPv4 MRAI in Phase 19 — V6 MRAI is a Phase 23+ concern"
  - "Phase 19 populates adj_rib_out_v6 and calls populate_adj_rib_out_v6 alongside populate_adj_rib_out in handle_update"
  - "split-horizon in populate_adj_rib_out_v6: don't advertise routes back to originating peer"
  - "V6 routes built per-route in send_outbound_updates (one UPDATE per route) — batching deferred to Phase 23"

patterns-established:
  - "MpReachNlri block in handle_update: for attr in &update.attributes { if let PathAttribute::MpReachNlri { afi: 2, .. } }"
  - "populate_adj_rib_out_v6: gated on peer_capabilities.get(peer).peer_supports_ipv6_unicast"

requirements-completed: [RIB-02, RIB-03, RIB-04]

# Metrics
duration: 20min
completed: 2026-03-22
---

# Phase 19 Plan 02: IPv6 RIB Pipeline Summary

**IPv6 full RIB pipeline wired: MpReachNlri/MpUnreachNlri into V6 RIBs with best-path selection, AFI-aware EoR/GR stale handling, and per-peer IPv6 outbound gating**

## Performance

- **Duration:** ~20 min
- **Started:** 2026-03-22T06:10:00Z
- **Completed:** 2026-03-22T06:18:49Z
- **Tasks:** 2 (both TDD with RED/GREEN cycles)
- **Files modified:** 2

## Accomplishments
- RibCommand::EorReceived now carries afi/safi; session.rs detects IPv6 EoR from empty MpUnreachNlri (AFI=2/SAFI=1)
- handle_eor_received dispatches stale clearing to adj_rib_in (afi=1) or adj_rib_in_v6 (afi=2)
- handle_update processes MpReachNlri/MpUnreachNlri for AFI=2/SAFI=1 into V6 RIB tables with select_best_v6
- populate_adj_rib_out_v6 builds outbound V6 routes from loc_rib_v6 only for IPv6-capable peers
- GR peer-down mirrors stale marking to adj_rib_in_v6; non-GR peer-down cleans adj_rib_in_v6 and adj_rib_out_v6
- All 433 tests pass (was 428 before plan 02; 5 new IPv6 pipeline tests + 2 new EoR tests)

## Task Commits

Each task was committed atomically:

1. **Task 1: Add afi/safi to EorReceived, IPv6 EoR detection, AFI-aware stale clearing** - `fc5fd0c` (feat)
2. **Task 2: IPv6 inbound dispatch, best-path selection, and outbound gating** - `465dc97` (feat)

**Plan metadata:** (docs commit follows)

## Files Created/Modified
- `src/rib/manager.rs` - EorReceived variant extended, handle_eor_received AFI dispatch, V6 processing in handle_update, populate_adj_rib_out_v6, V6 outbound in send_outbound_updates, V6 stale mirroring in peer down handlers, 7 new tests
- `src/session.rs` - IPv4 and IPv6 EoR detection with is_ipv4_eor/ipv6_eor_attr, AFI-specific EorReceived dispatch

## Decisions Made
- V6 outbound bypasses IPv4 MRAI in Phase 19 — V6 MRAI is a Phase 23+ concern (keep scope clean)
- populate_adj_rib_out_v6 called alongside populate_adj_rib_out in handle_update (not a separate timer event)
- Split-horizon in populate_adj_rib_out_v6: routes not advertised back to originating peer
- One UPDATE per V6 route in send_outbound_updates (no V6 pack_updates batching) — Phase 23 optimization

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## Next Phase Readiness

- IPv6 RIB data flow complete: routes from MpReachNlri arrive in adj_rib_in_v6, best path selected into loc_rib_v6, outbound routes built in adj_rib_out_v6, dispatched to IPv6-capable peers
- Phase 20 (IPv6 inbound policy) can insert apply_inbound_v6 at the stub comment in handle_update
- Phase 21 (IPv6 FIB sync) can use loc_rib_v6.all_routes() for kernel netlink sync
- Phase 22 (Containerlab validation) can start IPv6 peering tests

## Self-Check: PASSED

- SUMMARY.md exists at .planning/phases/19-ipv6-rib-tables/19-02-SUMMARY.md
- Task 1 commit fc5fd0c exists
- Task 2 commit 465dc97 exists
- All 433 tests pass (cargo test --lib)
- 0 build errors (cargo build)

---
*Phase: 19-ipv6-rib-tables*
*Completed: 2026-03-22*
