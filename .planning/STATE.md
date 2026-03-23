---
gsd_state_version: 1.0
milestone: v2.3
milestone_name: BGP Security & Path Diversity
status: Ready to plan
stopped_at: null
last_updated: "2026-03-23T12:00:00.000Z"
progress:
  total_phases: 4
  completed_phases: 0
  total_plans: 11
  completed_plans: 0
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-23)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 26 — Session Hardening (GTSM + Shutdown Communication)

## Current Position

Phase: 26 of 29 (Session Hardening)
Plan: 0 of 2 in current phase
Status: Ready to plan
Last activity: 2026-03-23 — v2.3 roadmap created; 27 requirements mapped across 4 phases

Progress: [░░░░░░░░░░] 0% (v2.3 not started; phases 1-25 complete across prior milestones)

## Performance Metrics

**Velocity (v2.2 reference):**
- Total plans completed: 61 (across v1.0–v2.2)
- Average duration: ~45 min/plan
- v2.2: 7 plans, ~1 day total

**By Phase (v2.3 — not started):**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| 26 | 2 | - | - |
| 27 | 3 | - | - |
| 28 | 3 | - | - |
| 29 | 3 | - | - |

## Accumulated Context

### Decisions

Key decisions logged in PROJECT.md.
Recent decisions affecting v2.3:

- [v2.3 roadmap]: Build order lowest blast-radius first: GTSM/Shutdown → Roles/OTC → RPKI → Add-Path
- [v2.3 roadmap]: Add-Path path IDs are per-session not global; Loc-RIB key must include peer_addr
- [v2.3 roadmap]: Define ValidationState + Route::rpki_validity + decision-process tiebreaker BEFORE implementing RTR client
- [v2.3 roadmap]: RPKI VRP table lifetime independent of RTR connection state (stale retention per RFC 8210)
- [v2.3 roadmap]: OTC attribute (type 35) must NOT flow through unknown-transitive passthrough path

### Pending Todos

None.

### Blockers/Concerns

- [Phase 28 start]: RPKI re-validation trigger on VRP delta — batch vs. delta-driven design decision needed before RpkiManager implementation
- [Phase 29 start]: GR stale-route tracking (gr_state.rs) must extend stale key to include path_id; not in architecture research — confirm scope

## Session Continuity

Last session: 2026-03-23
Stopped at: Roadmap created for v2.3; 4 phases defined, 27/27 requirements mapped
Resume file: None
