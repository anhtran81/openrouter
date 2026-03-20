---
phase: 11-capability-tracking-and-session-state
plan: "01"
subsystem: rib, session, management
tags: [capability-tracking, peer-info, session-state, grpc, route-refresh, 4byte-asn]
dependency_graph:
  requires: []
  provides:
    - PeerInfo.peer_supports_route_refresh (derived from OPEN capabilities)
    - RibManager.peer_capabilities HashMap (per-peer encoding info)
    - GetOperationalState.negotiated_hold_time (gRPC response)
  affects:
    - src/rib/types.rs
    - src/session.rs
    - src/rib/manager.rs
    - src/peer_manager.rs
    - src/router.rs
    - src/management/commands.rs
    - src/management/server.rs
    - proto/openrouter.proto
tech_stack:
  added: []
  patterns:
    - "per-peer capability HashMap keyed by SocketAddr"
    - "PeerRuntimeState struct replacing bare String in router coordinator"
key_files:
  created: []
  modified:
    - src/rib/types.rs
    - src/session.rs
    - src/rib/manager.rs
    - src/peer_manager.rs
    - src/decision/select.rs
    - src/rib/adj_rib_in.rs
    - src/rib/adj_rib_out.rs
    - src/rib/loc_rib.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs
    - src/router.rs
    - src/management/commands.rs
    - src/management/server.rs
    - proto/openrouter.proto
decisions:
  - "peer_capabilities in RibManager is strictly for outbound encoding (peer_is_4byte lookup) — NOT for Route Refresh gating, which belongs in PeerManager (Phase 12)"
  - "PeerRuntimeState struct replaces bare String in router coordinator — enables hold time tracking alongside session state without separate HashMap"
  - "negotiated_hold_time defaults to 0 for non-Established sessions — clean sentinel value distinguishable from actual 0-second hold time (which is an error in practice)"
metrics:
  duration: "~20 minutes"
  completed: "2026-03-20"
  tasks_completed: 2
  files_modified: 14
requirements: [SESS-04, SESS-05]
---

# Phase 11 Plan 01: Capability Tracking and Session State Summary

**One-liner:** Per-peer negotiated capability tracking in PeerInfo (route refresh, 4-byte ASN) with per-peer capability HashMap in RibManager replacing hardcoded peer_is_4byte=true, plus negotiated_hold_time exposed via gRPC GetOperationalState.

## What Was Built

### Task 1: Expand PeerInfo and Track Capabilities from OPEN

Added `peer_supports_route_refresh: bool` field to `PeerInfo` in `src/rib/types.rs`. The field is populated in `src/session.rs` `Action::ReportSessionEstablished` handler by scanning the OPEN capabilities for `Capability::RouteRefresh`.

Extended `RibCommand::PeerUp` to carry `peer_info: PeerInfo`. Added `peer_capabilities: HashMap<SocketAddr, PeerInfo>` to `RibManager` — populated on `PeerUp`, cleared on `PeerDown`.

Fixed Phase 10's deferred hardcoded `peer_is_4byte=true` in `populate_adj_rib_out`: replaced with a lookup:
```rust
let outbound_peer_is_4byte = self.peer_capabilities
    .get(&peer_addr)
    .map(|info| info.peer_is_4byte)
    .unwrap_or(true); // fallback: assume 4-byte if unknown
```

Updated `src/peer_manager.rs` to construct `PeerInfo` from `peer_open` data when sending `RibCommand::PeerUp` — so capabilities flow from OPEN negotiation into the RibManager outbound pipeline.

Updated 10 test files to add `peer_supports_route_refresh: true` to all `PeerInfo` construction sites.

### Task 2: Expose Negotiated Hold Time via gRPC

Added `negotiated_hold_time = 4` (uint32, seconds) to `BgpNeighborSummary` in `proto/openrouter.proto`.

Extended `OperationalState.neighbors` tuple from `(String, String, u64)` to `(String, String, u64, u32)` (adding `negotiated_hold_time_secs`).

Replaced `peer_states: HashMap<Ipv4Addr, String>` in the Router coordinator event loop with `PeerRuntimeState { session_state, negotiated_hold_time_secs }`. The `PeerEvent::SessionEstablished` handler now stores the actual negotiated hold time; `SessionDown` resets it to 0.

Updated `ops_state_to_proto_response` in `server.rs` to populate `BgpNeighborSummary.negotiated_hold_time`.

## Deviations from Plan

None — plan executed exactly as written.

## Commits

| Task | Commit | Description |
|------|--------|-------------|
| 1 | 3b63c7e | feat(11-01): expand PeerInfo with peer_supports_route_refresh and per-peer capability tracking |
| 2 | a3b13a2 | feat(11-01): expose negotiated hold time via gRPC GetOperationalState |

## Self-Check: PASSED

- src/rib/types.rs: FOUND
- proto/openrouter.proto: FOUND
- 11-01-SUMMARY.md: FOUND
- commit 3b63c7e: FOUND
- commit a3b13a2: FOUND
