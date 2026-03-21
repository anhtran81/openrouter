---
gsd_state_version: 1.0
milestone: v2.0
milestone_name: Graceful Restart & Session Hardening
status: unknown
stopped_at: Completed 14-02-PLAN.md (GR helper state machine and EoR detection)
last_updated: "2026-03-21T02:53:05.365Z"
progress:
  total_phases: 4
  completed_phases: 1
  total_plans: 5
  completed_plans: 4
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 14 — gr-capability-helper-role-and-enhanced-route-refresh

## Current Position

Phase: 14 (gr-capability-helper-role-and-enhanced-route-refresh) — EXECUTING
Plan: 2 of 3

## Performance Metrics

**Velocity:**

- Total plans completed: 1 (v2.0)
- Average duration: 26min
- Total execution time: 26min

**By Phase:**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| 13-tcp-md5-authentication | 1/2 | 26min | 26min |

*Updated after each plan completion*
| Phase 13-tcp-md5-authentication P02 | 7 | 2 tasks | 10 files |
| Phase 14-gr-capability-helper-role-and-enhanced-route-refresh P01 | 25min | 2 tasks | 14 files |
| Phase 14-gr-capability-helper-role-and-enhanced-route-refresh P02 | 35min | 2 tasks | 2 files |

## Accumulated Context

### Decisions

- 2026-03-20: TCP-MD5 before GR — validates socket2 listener infrastructure with a simpler, independent feature first
- 2026-03-20: GR capability + helper role ship atomically in Phase 14 — advertising code 64 without retention causes 120s+ stale routes on every session drop
- 2026-03-20: Enhanced Route Refresh (code 70) added in Phase 14 alongside code 64 — FRR bug #16126 breaks code 70 without code 64 in same OPEN
- 2026-03-20: GR + TCP auth before MP-BGP — GR for IPv4-only is simpler, extends naturally when MP-BGP lands in v2.1
- 2026-03-20: TCP-AO deferred to v2.1 — FRR interop status (issue #7240) unverified; inline FFI struct adds complexity
- [Phase 13-tcp-md5-authentication]: TcpMd5Sig struct defined locally in src/tcp_md5.rs — libc 0.2 has TCP_MD5SIG constant but no struct binding
- [Phase 13-tcp-md5-authentication]: connect_with_md5 test uses sync setsockopt-only pattern to avoid TCP-MD5 SYN-drop timeout on unlistened ports
- [Phase 13-tcp-md5-authentication]: Separate auth topology avoids contaminating 306-test baseline — topology-auth.clab.yml is independent from topology.clab.yml
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: restart_time=120s hardcoded in build_open for Plan 14-01 helper role; Plan 15 reads from config for restarting speaker
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: Code 64 before code 70 ordering enforced in build_open to mitigate FRR bug #16126
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: Stalepath deadline stored as std::time::Instant (not tokio::time::Sleep) to allow sync unit test construction without Tokio runtime
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: GrState::StaleRetention holds only peer_afis; timer deadline lives in separate stalepath_timers HashMap to avoid state drift
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: EoR does not emit PeerEvent::UpdateReceived — EoR is a GR-internal marker, not a route update for observers

### Pending Todos

None.

### Blockers/Concerns

- Phase 16 (TCP-AO stretch goal) research needed before planning: verify FRR TCP-AO support (issue #7240) and BIRD 2.14+ image availability in Containerlab
- FRR bug #20995: routes removed on first GR failure — document in Phase 14 test plan; validate on second session drop; cross-validate with BIRD

## Session Continuity

Last session: 2026-03-21T02:53:05.360Z
Stopped at: Completed 14-02-PLAN.md (GR helper state machine and EoR detection)
Resume file: None
