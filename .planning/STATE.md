---
gsd_state_version: 1.0
milestone: v2.0
milestone_name: Graceful Restart & Session Hardening
status: defining_requirements
stopped_at: null
last_updated: "2026-03-20"
progress:
  total_phases: 0
  completed_phases: 0
  total_plans: 0
  completed_plans: 0
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Milestone v2.0 — Graceful Restart & Session Hardening

## Current Position

Phase: Not started (defining requirements)
Plan: —
Status: Defining requirements
Last activity: 2026-03-20 — Milestone v2.0 started

## Accumulated Context

### Decisions

- 2026-03-20: GR + TCP auth before MP-BGP — GR for IPv4-only is simpler, extends naturally when MP-BGP lands in v2.1
- 2026-03-20: Split v2 into three milestones — v2.0 GR+auth, v2.1 MP-BGP, v2.2 CLI+BFD — keeps milestones shippable
- [v1.1]: Do NOT advertise GR capability (code 64) or Enhanced Route Refresh capability (code 70) in v1.1 — GR without full EoR causes 120s+ stale route retention; code 70 hits FRR bug #16126
- [v1.1]: End-of-RIB sent as empty ParsedUpdate via encode_update — consistent with RFC 4724 section 2

### Pending Todos

None.

### Blockers/Concerns

None.

## Session Continuity

Last session: 2026-03-20
Stopped at: Milestone v2.0 started — defining requirements
Resume file: None
