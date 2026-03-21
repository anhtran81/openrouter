---
gsd_state_version: 1.0
milestone: v2.0
milestone_name: Graceful Restart & Session Hardening
status: unknown
stopped_at: Completed 16-01-PLAN.md (GR and auth observability via gRPC GetOperationalState)
last_updated: "2026-03-21T23:14:32.372Z"
progress:
  total_phases: 4
  completed_phases: 4
  total_plans: 9
  completed_plans: 9
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-20)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 16 — gr-and-auth-observability

## Current Position

Phase: 16 (gr-and-auth-observability) — EXECUTING
Plan: 1 of 1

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
| Phase 15-gr-restarting-speaker-and-notification-gr P01 | 6min | 2 tasks | 11 files |
| Phase 15-gr-restarting-speaker-and-notification-gr P02 | 8min | 2 tasks | 4 files |
| Phase 15-gr-restarting-speaker-and-notification-gr P03 | 10min | 1 tasks | 2 files |
| Phase 16-gr-and-auth-observability P01 | 4min | 2 tasks | 5 files |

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
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: GR Containerlab human verification deferred — topology and test script complete, run when Containerlab environment available
- [Phase 14-gr-capability-helper-role-and-enhanced-route-refresh]: FRR bug #20995 documented in run-tests-gr.sh — first restart may lose routes on FRR RIB side; second restart cycle is authoritative
- [Phase 15-gr-restarting-speaker-and-notification-gr]: gr_state module instead of inline in main.rs: allows unit testing detect_restart() without tokio::main complexity
- [Phase 15-gr-restarting-speaker-and-notification-gr]: is_restarting uses serde(skip): not deserialized from TOML, set programmatically after detect_restart() call in main
- [Phase 15-gr-restarting-speaker-and-notification-gr]: HardReset capability advertised after EnhancedRouteRefresh in build_open: extends existing ordering without disrupting code-64-before-code-70 invariant
- [Phase 15-gr-restarting-speaker-and-notification-gr]: handle_peer_down_with_reason() wraps handle_peer_down() — Hard Reset intercepts before GR stale retention path; cleaner than modifying handle_peer_down() directly
- [Phase 15-gr-restarting-speaker-and-notification-gr]: deferral_pending_peers populated from PeerUp events only (not from config) — per RESEARCH.md Pitfall 6: prevents non-reconnecting peers from blocking deferral indefinitely
- [Phase 15-gr-restarting-speaker-and-notification-gr]: send_outbound_updates_deferral_aware() delegates to send_outbound_updates() when inactive — zero overhead on non-restarting path
- [Phase 15-gr-restarting-speaker-and-notification-gr]: Containerlab GR integration test verification (Task 2) deferred by user — tests written and syntax-valid, execution requires Containerlab environment
- [Phase 16-gr-and-auth-observability]: NeighborState struct replaces tuple in OperationalState — named fields are extensible without further refactoring
- [Phase 16-gr-and-auth-observability]: selection_deferral_time defaults to 360s (RFC 4724) when not configured — avoids zero in proto response
- [Phase 16-gr-and-auth-observability]: GetGrState iterates config.peers (not gr_states keys) — ensures all configured peers appear in response before first session

### Pending Todos

None.

### Blockers/Concerns

- Phase 16 (TCP-AO stretch goal) research needed before planning: verify FRR TCP-AO support (issue #7240) and BIRD 2.14+ image availability in Containerlab
- Containerlab GR integration test run deferred — run `sudo bash labs/run-tests-gr.sh` before or during Phase 15 to validate end-to-end GR behavior

## Session Continuity

Last session: 2026-03-21T23:14:32.366Z
Stopped at: Completed 16-01-PLAN.md (GR and auth observability via gRPC GetOperationalState)
Resume file: None
