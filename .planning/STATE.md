---
gsd_state_version: 1.0
milestone: v1.1
milestone_name: BGP Production Readiness
status: unknown
stopped_at: "Completed 10-02-PLAN.md: ExtCommunity and LargeCommunity parse/encode"
last_updated: "2026-03-20T02:08:38.304Z"
progress:
  total_phases: 3
  completed_phases: 0
  total_plans: 3
  completed_plans: 2
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 10 — attribute-completeness

## Current Position

Phase: 10 (attribute-completeness) — EXECUTING
Plan: 2 of 3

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

## Accumulated Context

### Decisions

- 2026-03-20: Harden BGP before new protocols — missing attributes/features limit interop with FRR/BIRD
- 2026-03-20: Used Option<PathAttribute> match arm pattern in parse_update TLV loop to support silent discard of unknown optional-non-transitive attrs without early return
- 2026-03-20: ATTR-06/ATTR-07 (AtomicAggregate/Aggregator) were already correctly implemented — plan 10-01 added test coverage only, no production code changes needed
- 2026-03-20: SESS-01..03 (AS4_PATH/AS4_AGGREGATOR) placed in Phase 10 — they are attribute-level changes, not session-layer changes; parsing must precede capability gating
- 2026-03-20: Do NOT advertise GR capability (code 64) or Enhanced Route Refresh capability (code 70) in v1.1 — GR without full EoR causes 120s+ stale route retention; code 70 hits FRR bug #16126
- [Phase 10]: ExtCommunity stored as Vec<[u8; 8]> opaque bytes — type field interpretation deferred to Phase 12 policy matching
- [Phase 10]: Empty ExtCommunity (0 bytes) is valid per RFC 4360 — returns ExtCommunity(vec![])

### Pending Todos

None.

### Blockers/Concerns

- Phase 10: 2-byte ASN lab scenario missing — current Containerlab uses ASNs < 65535, making AS4_PATH bugs invisible. Need ASN > 65535 or simulated 2-byte intermediate peer to validate Phase 10 AS4 work.
- Phase 12: BIRD not yet in Containerlab topology — must be added as Phase 12 acceptance criterion; BIRD rejects attribute encoding errors that FRR silently tolerates.

## Session Continuity

Last session: 2026-03-20T02:08:38.298Z
Stopped at: Completed 10-02-PLAN.md: ExtCommunity and LargeCommunity parse/encode
Resume file: None
