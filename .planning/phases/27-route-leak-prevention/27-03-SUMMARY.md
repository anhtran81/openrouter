---
phase: 27-route-leak-prevention
plan: "03"
subsystem: bgp
tags: [bgp, rfc9234, grpc, proto, cli, observability]

# Dependency graph
requires:
  - phase: 27-route-leak-prevention-01
    provides: BgpRole enum in config::types, BgpRole capability advertisement in OPEN
  - phase: 27-route-leak-prevention-02
    provides: PeerInfo::peer_bgp_role populated from OPEN, OTC ingress/egress enforcement

provides:
  - bgp_role and peer_bgp_role string fields in BgpNeighborSummary gRPC proto (fields 10 and 11)
  - bgp_role and peer_bgp_role in NeighborState struct (management/commands.rs)
  - peer_bgp_role extracted from SessionEstablished into PeerRuntimeState in router.rs
  - show bgp neighbors CLI output includes "BGP Role:" and "Peer BGP Role:" lines when roles present
affects: [28-rpki-rov, 29-add-path, future-observability]

# Tech tracking
tech-stack:
  added: []
  patterns: [optional-display-pattern — lines omitted from CLI when string is empty]

key-files:
  created: []
  modified:
    - proto/openrouter.proto
    - src/management/commands.rs
    - src/management/server.rs
    - src/router.rs
    - src/bin/cli/display.rs

key-decisions:
  - "BGP Role stored as lowercase string in NeighborState and proto (not enum) — format!(\"{:?}\", r).to_lowercase() matches RFC 9234 role names used in show commands"
  - "peer_bgp_role cleared to None on SessionDown — role is negotiated per session, not persisted across reconnects"
  - "CLI display uses conditional lines (skip if empty) consistent with last_shutdown_reason pattern in this codebase"

patterns-established:
  - "Role-to-string: format!(\"{:?}\", r).to_lowercase() converts BgpRole enum to wire-level string (provider/customer/peer/rs/rs_client)"
  - "Conditional CLI field display: if !field.is_empty() { push line } — established for last_shutdown_reason, now also bgp_role and peer_bgp_role"

requirements-completed: [ROLE-01, ROLE-05, ROLE-06]

# Metrics
duration: 5min
completed: 2026-03-24
---

# Phase 27 Plan 03: Route Leak Prevention — gRPC/CLI Observability Summary

**BGP Role and Peer BGP Role wired from RFC 9234 negotiation into gRPC proto fields and show bgp neighbors CLI display**

## Performance

- **Duration:** 5 min
- **Started:** 2026-03-24T03:20:49Z
- **Completed:** 2026-03-24T03:25:49Z
- **Tasks:** 2
- **Files modified:** 5

## Accomplishments

- Added `bgp_role` (field 10) and `peer_bgp_role` (field 11) string fields to `BgpNeighborSummary` protobuf message
- Wired locally configured BGP Role from `PeerConfig.bgp_role` and negotiated peer role from `PeerRuntimeState.peer_bgp_role` into `NeighborState` in the `GetOperationalState` handler
- Extracted peer's advertised BGP Role from `SessionEstablished.peer_open.capabilities` into `PeerRuntimeState` in router.rs event loop
- CLI `show bgp neighbors` now displays "BGP Role: provider" and "Peer BGP Role: customer" when roles are negotiated; lines omitted when no role configured

## Task Commits

1. **Task 1: gRPC proto fields and NeighborState wiring for BGP Role** - `55d15ba8` (feat)
2. **Task 2: CLI display of BGP Role in show bgp neighbors** - `11b576b3` (feat)

## Files Created/Modified

- `proto/openrouter.proto` - Added `bgp_role = 10` and `peer_bgp_role = 11` to `BgpNeighborSummary`
- `src/management/commands.rs` - Added `bgp_role: String` and `peer_bgp_role: String` to `NeighborState` struct
- `src/management/server.rs` - Wired new fields into `ops_state_to_proto_response`; TDD tests for proto round-trip
- `src/router.rs` - Added `peer_bgp_role: Option<BgpRole>` to `PeerRuntimeState`; extract from `SessionEstablished.peer_open`; populate into `NeighborState` construction
- `src/bin/cli/display.rs` - Added conditional BGP Role display lines in `format_neighbor_detail`; TDD tests for display behavior

## Decisions Made

- BGP Role stored as lowercase string (`"provider"`, `"customer"`, etc.) in NeighborState and proto rather than a proto enum. Uses `format!("{:?}", r).to_lowercase()`. Simpler and matches the string values operators expect in show commands.
- `peer_bgp_role` cleared to `None` on `SessionDown` — role is negotiated per session, not persistent. Fresh session will re-populate from the peer's OPEN.
- CLI display uses conditional lines consistent with `last_shutdown_reason` pattern already established in `format_neighbor_detail`.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

Phase 27 (Route Leak Prevention) is complete: BGP Role capability negotiation, OTC attribute enforcement, and observability are all shipped.

Phase 28 (RPKI ROV) can begin. Note the existing blocker: RPKI re-validation trigger on VRP delta (batch vs delta-driven design) needs resolution before RpkiManager implementation starts.

## Self-Check: PASSED

All files confirmed present:
- SUMMARY.md at .planning/phases/27-route-leak-prevention/27-03-SUMMARY.md
- proto/openrouter.proto (modified)
- src/management/commands.rs (modified)
- src/bin/cli/display.rs (modified)

All commits confirmed:
- 55d15ba8: feat(27-03): gRPC proto fields and NeighborState wiring for BGP Role
- 11b576b3: feat(27-03): CLI display of BGP Role in show bgp neighbors

---
*Phase: 27-route-leak-prevention*
*Completed: 2026-03-24*
