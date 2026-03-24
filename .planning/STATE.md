---
gsd_state_version: 1.0
milestone: v2.3
milestone_name: BGP Security & Path Diversity
status: Phase complete — ready for verification
stopped_at: Completed 26-02-PLAN.md
last_updated: "2026-03-24T02:19:54.179Z"
progress:
  total_phases: 4
  completed_phases: 1
  total_plans: 2
  completed_plans: 2
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-23)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 26 — Session Hardening

## Current Position

Phase: 26 (Session Hardening) — EXECUTING
Plan: 2 of 2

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
| Phase 26-session-hardening P01 | 10 | 2 tasks | 7 files |
| Phase 26 P02 | 35 | 2 tasks | 10 files |

## Accumulated Context

### Decisions

Key decisions logged in PROJECT.md.
Recent decisions affecting v2.3:

- [v2.3 roadmap]: Build order lowest blast-radius first: GTSM/Shutdown → Roles/OTC → RPKI → Add-Path
- [v2.3 roadmap]: Add-Path path IDs are per-session not global; Loc-RIB key must include peer_addr
- [v2.3 roadmap]: Define ValidationState + Route::rpki_validity + decision-process tiebreaker BEFORE implementing RTR client
- [v2.3 roadmap]: RPKI VRP table lifetime independent of RTR connection state (stale retention per RFC 8210)
- [v2.3 roadmap]: OTC attribute (type 35) must NOT flow through unknown-transitive passthrough path
- [Phase 26-session-hardening]: GTSM branch placed before non-GTSM connect branches; socket2 required for setsockopt before connect()
- [Phase 26-session-hardening]: mod gtsm added to main.rs separately (binary crate needs explicit module declarations like mod tcp_md5 and mod bfd)
- [Phase 26]: RFC 9003 shutdown reason carried in PeerEvent::SessionDown field (not separate event) for minimal change to existing propagation path
- [Phase 26]: BgpNeighborSummary last_shutdown_reason as empty string (not proto optional) — consistent with other nullable string fields in this codebase

### Pending Todos

None.

### Blockers/Concerns

- [Phase 28 start]: RPKI re-validation trigger on VRP delta — batch vs. delta-driven design decision needed before RpkiManager implementation
- [Phase 29 start]: GR stale-route tracking (gr_state.rs) must extend stale key to include path_id; not in architecture research — confirm scope

## Session Continuity

Last session: 2026-03-24T02:19:54.172Z
Stopped at: Completed 26-02-PLAN.md
Resume file: None
