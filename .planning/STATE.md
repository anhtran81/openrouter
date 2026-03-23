---
gsd_state_version: 1.0
milestone: v2.3
milestone_name: BGP Security & Path Diversity
status: Defining requirements
stopped_at: null
last_updated: "2026-03-23T12:00:00.000Z"
progress:
  total_phases: 0
  completed_phases: 0
  total_plans: 0
  completed_plans: 0
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-23)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Defining requirements for v2.3

## Current Position

Phase: Not started (defining requirements)
Plan: —
Status: Defining requirements
Last activity: 2026-03-23 — Milestone v2.3 started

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
- [Phase 25-bfd-bgp-integration]: socket2 set_ttl_v4() used for TTL=255 in BFD manager (not set_ttl — renamed in v0.6)
- [Phase 25-bfd-bgp-integration]: BFD recv_from used for basic RX; recvmsg IP_RECVTTL ancillary data parsing deferred — setsockopt still called for future use
- [Phase 25]: BfdShutdown sends NOTIFICATION Cease subcode 10 then reports ManualStop reason (no new FSM variant needed)
- [Phase 25]: peer_cmd_txs HashMap in Router tracks active session command senders for BFD-triggered teardowns
- [Phase 25]: mod bfd added to src/main.rs (binary crate needs explicit module declaration separate from lib.rs)

### Pending Todos

None.

### Blockers/Concerns

- Phase 25: BFD TTL receive validation may require `socket2` for `IP_RECVTTL` ancillary data — spike at Phase 25 start
- Phase 24: `reedline` ExternalPrinter wiring for async BGP/BFD events needs prototype (low risk; fallback is no inline events in v2.2)
- Phase 23: Confirm no `HashMap` fields in `RouterConfig` that would cause non-deterministic TOML diff output

## Session Continuity

Last session: 2026-03-23T06:32:40.939Z
Stopped at: Checkpoint: 25-02 Task 2 Containerlab BFD validation awaiting human verification
Resume file: None
