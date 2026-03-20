---
gsd_state_version: 1.0
milestone: v1.1
milestone_name: BGP Production Readiness
status: unknown
stopped_at: "Completed 11-02-PLAN.md: Configurable connect-retry interval and always-compare-med"
last_updated: "2026-03-20T02:59:27.438Z"
progress:
  total_phases: 3
  completed_phases: 2
  total_plans: 5
  completed_plans: 5
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 11 — capability-tracking-and-session-state

## Current Position

Phase: 11 (capability-tracking-and-session-state) — EXECUTING
Plan: 1 of 2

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

### Pending Todos

None.

### Blockers/Concerns

- Phase 10: 2-byte ASN lab scenario missing — current Containerlab uses ASNs < 65535, making AS4_PATH bugs invisible. Need ASN > 65535 or simulated 2-byte intermediate peer to validate Phase 10 AS4 work.
- Phase 12: BIRD not yet in Containerlab topology — must be added as Phase 12 acceptance criterion; BIRD rejects attribute encoding errors that FRR silently tolerates.

## Session Continuity

Last session: 2026-03-20T02:59:27.430Z
Stopped at: Completed 11-02-PLAN.md: Configurable connect-retry interval and always-compare-med
Resume file: None
