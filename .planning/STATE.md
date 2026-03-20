---
gsd_state_version: 1.0
milestone: v2.0
milestone_name: Graceful Restart & Session Hardening
status: ready_to_plan
stopped_at: null
last_updated: "2026-03-20"
progress:
  total_phases: 4
  completed_phases: 0
  total_plans: 0
  completed_plans: 0
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 13 — TCP-MD5 Authentication

## Current Position

Phase: 13 of 16 (TCP-MD5 Authentication)
Plan: — (not started)
Status: Ready to plan
Last activity: 2026-03-20 — v2.0 roadmap created; 4 phases mapped, 21/21 requirements covered

Progress: [░░░░░░░░░░] 0%

## Performance Metrics

**Velocity:**
- Total plans completed: 0 (v2.0)
- Average duration: — (v2.0 not started)
- Total execution time: — (v2.0 not started)

**By Phase:**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| - | - | - | - |

*Updated after each plan completion*

## Accumulated Context

### Decisions

- 2026-03-20: TCP-MD5 before GR — validates socket2 listener infrastructure with a simpler, independent feature first
- 2026-03-20: GR capability + helper role ship atomically in Phase 14 — advertising code 64 without retention causes 120s+ stale routes on every session drop
- 2026-03-20: Enhanced Route Refresh (code 70) added in Phase 14 alongside code 64 — FRR bug #16126 breaks code 70 without code 64 in same OPEN
- 2026-03-20: GR + TCP auth before MP-BGP — GR for IPv4-only is simpler, extends naturally when MP-BGP lands in v2.1
- 2026-03-20: TCP-AO deferred to v2.1 — FRR interop status (issue #7240) unverified; inline FFI struct adds complexity

### Pending Todos

None.

### Blockers/Concerns

- Phase 16 (TCP-AO stretch goal) research needed before planning: verify FRR TCP-AO support (issue #7240) and BIRD 2.14+ image availability in Containerlab
- FRR bug #20995: routes removed on first GR failure — document in Phase 14 test plan; validate on second session drop; cross-validate with BIRD

## Session Continuity

Last session: 2026-03-20
Stopped at: Roadmap created — Phase 13 ready to plan
Resume file: None
