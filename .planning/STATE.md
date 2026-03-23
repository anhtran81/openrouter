---
gsd_state_version: 1.0
milestone: v2.2
milestone_name: CLI & Operational Tooling
status: Ready to plan
stopped_at: Completed 24-03-PLAN.md
last_updated: "2026-03-23T03:54:57.010Z"
progress:
  total_phases: 3
  completed_phases: 0
  total_plans: 6
  completed_plans: 4
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-23)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 24 — interactive-cli

## Current Position

Phase: 25
Plan: Not started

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
- [Phase 23]: RouterConfig::Default returns unconfigured 0.0.0.0/AS0 state; validate_config only runs when file is found
- [Phase 23]: similar crate used for config_diff unified diff output; atomic save uses write-tmp+fsync+rename pattern
- [Phase 23-02]: EditConfig does NOT update saved_config — only SaveConfig/ReloadConfig do, preserving correct diff semantics between startup and running config
- [Phase 23-02]: ReloadConfig reuses existing SoftReconfig RibCommand path for applying delta without BGP session teardown
- [Phase 24-03]: dispatch_command uses &[&str] slice pattern matching on tokenized input — no regex needed
- [Phase 24-03]: CliMode unified from completer.rs local copy into prompt::CliMode after parallel plan development
- [Phase 24-03]: exit in exec mode handled by REPL loop break, not dispatch_command — spawn_blocking closure needs direct break

### Pending Todos

None.

### Blockers/Concerns

- Phase 25: BFD TTL receive validation may require `socket2` for `IP_RECVTTL` ancillary data — spike at Phase 25 start
- Phase 24: `reedline` ExternalPrinter wiring for async BGP/BFD events needs prototype (low risk; fallback is no inline events in v2.2)
- Phase 23: Confirm no `HashMap` fields in `RouterConfig` that would cause non-deterministic TOML diff output

## Session Continuity

Last session: 2026-03-23T02:52:40Z
Stopped at: Completed 24-03-PLAN.md
Resume file: None
