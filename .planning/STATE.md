---
gsd_state_version: 1.0
milestone: v1.1
milestone_name: BGP Production Readiness
status: unknown
stopped_at: "Completed 12-02-PLAN.md: MRAI per-peer timer enforcement"
last_updated: "2026-03-20T06:10:23.679Z"
progress:
  total_phases: 3
  completed_phases: 3
  total_plans: 9
  completed_plans: 9
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 12 — route-refresh-mrai-policy-and-interop-validation

## Current Position

Phase: 12 (route-refresh-mrai-policy-and-interop-validation) — EXECUTING
Plan: 1 of 4

## Performance Metrics

**Velocity (v1.0 baseline):**

- Total plans completed (v1.0): 24
- Average duration: tracked per phase

**v1.1 By Phase:**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| 10. Attribute Completeness | TBD | - | - |
| 11. Capability Tracking | TBD | - | - |
| 12. Route Refresh + Interop | TBD | - | - |
| Phase 10 P02 | 131 | 1 tasks | 2 files |
| Phase 10 P03 | 8 | 2 tasks | 11 files |
| Phase 11 P01 | 20min | 2 tasks | 14 files |
| Phase 11 P02 | 7min | 2 tasks | 7 files |
| Phase 12 P01 | 30min | 2 tasks | 7 files |
| Phase 12 P04 | 10min | 2 tasks | 4 files |
| Phase 12 P02 | 14min | 1 tasks | 3 files |

## Accumulated Context

### Decisions

- 2026-03-20: Harden BGP before new protocols — missing attributes/features limit interop with FRR/BIRD
- 2026-03-20: Used Option<PathAttribute> match arm pattern in parse_update TLV loop to support silent discard of unknown optional-non-transitive attrs without early return
- 2026-03-20: ATTR-06/ATTR-07 (AtomicAggregate/Aggregator) were already correctly implemented — plan 10-01 added test coverage only, no production code changes needed
- 2026-03-20: SESS-01..03 (AS4_PATH/AS4_AGGREGATOR) placed in Phase 10 — they are attribute-level changes, not session-layer changes; parsing must precede capability gating
- 2026-03-20: Do NOT advertise GR capability (code 64) or Enhanced Route Refresh capability (code 70) in v1.1 — GR without full EoR causes 120s+ stale route retention; code 70 hits FRR bug #16126
- [Phase 10]: ExtCommunity stored as Vec<[u8; 8]> opaque bytes — type field interpretation deferred to Phase 12 policy matching
- [Phase 10]: Empty ExtCommunity (0 bytes) is valid per RFC 4360 — returns ExtCommunity(vec![])
- [Phase 10]: Phase 10 scope: peer_is_4byte populated from session capabilities in PeerInfo, but outbound pipeline hardcodes true — Phase 11 threads PeerInfo to RibManager outbound path
- [Phase 10]: reconstruct_as4_path rebuilds AS_PATH as single AS_SEQUENCE (RFC 6793 simplification — correct for interop)
- [Phase 11]: peer_capabilities in RibManager is strictly for outbound encoding — NOT Route Refresh gating (Phase 12)
- [Phase 11]: PeerRuntimeState struct replaces bare String in router coordinator for hold time tracking alongside session state
- [Phase 11]: connect_retry_interval threaded as Duration to execute_actions — computed once at peer_session_task top, avoids repeated conversion
- [Phase 11]: always_compare_med stored as bool on RouterConfig — single router-level toggle matching RFC 4271 section 9.1.2.2 step d semantics; management/server.rs uses hardcoded defaults (30s, false) as these fields are TOML-only for v1
- [Phase 12]: RouteRefreshMessage encode order: AFI (2 bytes big-endian), subtype (1 byte), SAFI (1 byte) — matches RFC 2918 wire format
- [Phase 12]: End-of-RIB sent as empty ParsedUpdate via encode_update — consistent with RFC 4724 section 2
- [Phase 12]: SoftReconfigIn gRPC parses peer_address and appends :179 if no port — user-friendly API convention
- [Phase 12]: BIRD 2.x (ghcr.io/srl-labs/bird:2.13) added to Containerlab on eth5/10.0.0.16-17 as AS65005 eBGP peer for strict RFC attribute validation
- [Phase 12]: BIRD exports only 10.105.0.0/24 (blackhole static) to isolate BIRD-originated routes in INTOP integration tests
- [Phase 12]: mrai_interval: Option<u64> on PeerConfig — None uses RFC 4271 defaults (30s eBGP, 5s iBGP), Some(v) overrides
- [Phase 12]: Withdrawal bypass MRAI via prev_prefixes snapshot: callers snapshot adj_rib_out before populate, diff determines removed prefixes, send withdrawal UPDATE immediately

### Pending Todos

None.

### Blockers/Concerns

- Phase 10: 2-byte ASN lab scenario missing — current Containerlab uses ASNs < 65535, making AS4_PATH bugs invisible. Need ASN > 65535 or simulated 2-byte intermediate peer to validate Phase 10 AS4 work.
- Phase 12: BIRD not yet in Containerlab topology — must be added as Phase 12 acceptance criterion; BIRD rejects attribute encoding errors that FRR silently tolerates.

## Session Continuity

Last session: 2026-03-20T06:10:23.673Z
Stopped at: Completed 12-02-PLAN.md: MRAI per-peer timer enforcement
Resume file: None
