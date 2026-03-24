---
phase: 27-route-leak-prevention
plan: 02
subsystem: bgp
tags: [rfc9234, bgp-role, otc, route-leak-prevention, fsm, rib-manager]

# Dependency graph
requires:
  - phase: 27-route-leak-prevention
    plan: 01
    provides: Capability::BgpRole codec, PathAttribute::OnlyToCustomer, NotificationMessage::role_mismatch(), PeerConfig::bgp_role/strict_mode

provides:
  - Fsm::new() with bgp_role + strict_mode params
  - build_open() includes Capability::BgpRole when configured
  - validate_open() role pair validation with is_compatible_role_pair()
  - validate_open() opportunistic (default) and strict mode
  - PeerInfo::peer_bgp_role field extracted from peer OPEN
  - should_reject_otc_ingress() — ingress OTC check (IPv4 + IPv6)
  - apply_otc_egress() / apply_otc_egress_v6() — egress OTC insertion
  - local_bgp_role_for_peer() helper for peer role lookup

affects:
  - 27-03-PLAN (test plan for BGP Roles end-to-end)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "OTC ingress early return: when should_reject_otc_ingress fires, skip all NLRI and rebuild Adj-RIB-Out immediately"
    - "apply_otc_egress called only for eBGP peers in populate_adj_rib_out() and populate_adj_rib_out_v6()"
    - "PeerInfo::peer_bgp_role populated from OPEN in both session.rs and peer_manager.rs"

key-files:
  created: []
  modified:
    - src/bgp/fsm.rs
    - src/rib/types.rs
    - src/session.rs
    - src/peer_manager.rs
    - src/rib/manager.rs
    - src/decision/select.rs
    - src/policy/route_map.rs
    - src/policy/mod.rs
    - src/rib/adj_rib_in.rs
    - src/rib/loc_rib.rs
    - src/rib/adj_rib_out.rs
    - src/rib/adj_rib_in_v6.rs
    - src/rib/loc_rib_v6.rs
    - src/rib/adj_rib_out_v6.rs
    - tests/session_isolation.rs

key-decisions:
  - "OTC ingress check fires on entire update (not per-prefix) — if any NLRI in update carries OTC from downlink, reject all NLRI"
  - "apply_otc_egress applied only for eBGP peers (iBGP path does not add OTC)"
  - "PeerInfo::peer_bgp_role set in both session.rs and peer_manager.rs to maintain consistency (PeerManager builds its own PeerInfo for RibCommand::PeerUp)"

patterns-established:
  - "Fsm::new() extended with bgp_role + strict_mode — follow same pattern for future per-peer FSM features"
  - "All PeerInfo struct literals updated codebase-wide using Python pattern substitution (14 files)"

requirements-completed: [ROLE-02, ROLE-03, ROLE-05, ROLE-06]

# Metrics
duration: 13min
completed: 2026-03-24
---

# Phase 27 Plan 02: BGP Role FSM Negotiation and OTC Enforcement Summary

**FSM role negotiation (build_open/validate_open) and OTC ingress rejection + egress insertion in RibManager — 26 new tests, zero regressions**

## Performance

- **Duration:** 13 min
- **Started:** 2026-03-24T03:05:41Z
- **Completed:** 2026-03-24T03:18:54Z
- **Tasks:** 2
- **Files modified:** 15

## Accomplishments

- Fsm::new() extended with bgp_role and strict_mode params; build_open() includes Capability::BgpRole when configured
- validate_open() validates role pairs via is_compatible_role_pair() — 5 valid pairs (Provider-Customer, Peer-Peer, RS-RSClient and reverses)
- validate_open() returns role_mismatch NOTIFICATION for incompatible pairs or missing peer Role cap in strict mode
- Opportunistic mode (strict_mode=false): allows peers without Role capability
- PeerInfo::peer_bgp_role extracted from peer OPEN in both session.rs and peer_manager.rs
- should_reject_otc_ingress(): rejects routes with OTC from Customer/RS-Client peers at ingress (IPv4 + IPv6)
- apply_otc_egress() / apply_otc_egress_v6(): adds OTC=local_as for routes sent to Customer/Peer/RS-Client, no OTC for Provider/RS-Client/no-role
- Both IPv4 and IPv6 paths enforce OTC in handle_update() and populate_adj_rib_out*()

## Task Commits

1. **Task 1: FSM role negotiation** - `73dbcec8` (feat)
2. **Task 2: OTC ingress rejection and egress insertion** - `9e86f1f3` (feat)

## Files Created/Modified

- `src/bgp/fsm.rs` — Added bgp_role/strict_mode fields, is_compatible_role_pair(), build_open BgpRole cap, validate_open role check, 13 new tests; updated 6 Fsm::new() call sites
- `src/rib/types.rs` — Added peer_bgp_role field to PeerInfo
- `src/session.rs` — Extract peer_bgp_role from OPEN capabilities; pass bgp_role/strict_mode to Fsm::new()
- `src/peer_manager.rs` — Extract peer_bgp_role from OPEN; pass bgp_role/strict_mode to Fsm::new()
- `src/rib/manager.rs` — should_reject_otc_ingress(), apply_otc_egress(), apply_otc_egress_v6(), local_bgp_role_for_peer(), wired into IPv4/IPv6 ingress/egress paths, 13 new OTC tests
- `src/decision/select.rs`, `src/policy/route_map.rs`, `src/policy/mod.rs`, `src/rib/adj_rib_in.rs`, `src/rib/loc_rib.rs`, `src/rib/adj_rib_out.rs`, `src/rib/adj_rib_in_v6.rs`, `src/rib/loc_rib_v6.rs` — Added peer_bgp_role: None to all PeerInfo struct literals
- `tests/session_isolation.rs` — Updated Fsm::new() call site with new params

## Decisions Made

- OTC ingress check fires on the entire UPDATE: if any NLRI carries OTC from a downlink peer, reject the entire IPv4 NLRI block and skip IPv6 MP_REACH_NLRI
- apply_otc_egress called only for eBGP peers (iBGP path does not add OTC per RFC 9234)
- PeerInfo::peer_bgp_role populated in both session.rs and peer_manager.rs — RibManager builds its own PeerInfo in PeerUp command

## Deviations from Plan

None — plan executed exactly as written.

## Self-Check

- [x] `should_reject_otc_ingress` exists in src/rib/manager.rs
- [x] `apply_otc_egress` exists in src/rib/manager.rs
- [x] `OnlyToCustomer` referenced in src/rib/manager.rs
- [x] "route leak" log message in src/rib/manager.rs
- [x] `bgp_role` in src/bgp/fsm.rs
- [x] `strict_mode` in src/bgp/fsm.rs
- [x] `is_compatible_role_pair` in src/bgp/fsm.rs
- [x] `role_mismatch` in src/bgp/fsm.rs
- [x] `peer_bgp_role` in src/rib/types.rs
- [x] `peer_bgp_role` in src/session.rs
- [x] cargo test: 579 + 50 + 1 = 630 tests passing, 0 failed

## Self-Check: PASSED

## Next Phase Readiness

- FSM negotiation complete: role capability exchanged in OPEN, incompatible pairs rejected, opportunistic/strict mode enforced
- OTC enforcement active: ingress rejection detects route leaks, egress insertion marks routes for downstream detection
- Both IPv4 and IPv6 paths enforce OTC
- Plan 03 (test/validation plan) can validate end-to-end with FRR peers

---
*Phase: 27-route-leak-prevention*
*Completed: 2026-03-24*
