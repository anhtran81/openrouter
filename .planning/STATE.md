---
gsd_state_version: 1.0
milestone: v2.2
milestone_name: CLI & Operational Tooling
status: roadmap_ready
stopped_at: Roadmap created — ready to plan Phase 23
last_updated: "2026-03-23T00:00:00.000Z"
progress:
  total_phases: 3
  completed_phases: 0
  total_plans: 0
  completed_plans: 0
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-23)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 23 — Config Persistence

## Current Position

Phase: 23 of 25 (Config Persistence)
Plan: — (not yet planned)
Status: Ready to plan
Last activity: 2026-03-23 — Roadmap created for v2.2 (3 phases, 18 requirements mapped)

Progress: [░░░░░░░░░░] 0%

## Performance Metrics

**Velocity (v2.1 reference):**

- Total plans completed: 12
- Total execution time: ~1 day

## Accumulated Context

### Decisions

Key decisions logged in PROJECT.md.
Recent decisions affecting v2.2:
- Config Persistence first: `Serialize` derives in Phase 23 are required by both CLI (Phase 24) and BFD config fields (Phase 25) — strict dependency chain
- BFD as independent actor: `BfdManager` in `src/bfd/`, not owned by PeerManager — prevents tight coupling
- Phases skip research (standard patterns): Phase 23 (serde+toml+atomic-write) and Phase 24 (reedline+spawn_blocking) have no unknown unknowns; Phase 25 uses PITFALLS.md checklist as acceptance gate

### Pending Todos

None.

### Blockers/Concerns

- Phase 25: BFD TTL receive validation may require `socket2` for `IP_RECVTTL` ancillary data — spike at Phase 25 start
- Phase 24: `reedline` ExternalPrinter wiring for async BGP/BFD events needs prototype (low risk; fallback is no inline events in v2.2)
- Phase 23: Confirm no `HashMap` fields in `RouterConfig` that would cause non-deterministic TOML diff output

## Session Continuity

Last session: 2026-03-23
Stopped at: Roadmap v2.2 created — Phase 23 ready to plan
Resume file: None
