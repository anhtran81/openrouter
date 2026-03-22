---
phase: 16-gr-and-auth-observability
verified: 2026-03-21T23:30:00Z
status: passed
score: 6/6 must-haves verified
re_verification: false
---

# Phase 16: GR and Auth Observability Verification Report

**Phase Goal:** Per-peer GR state and TCP-MD5 authentication status are visible in gRPC GetOperationalState so operational behavior can be verified without inspecting internal state
**Verified:** 2026-03-21T23:30:00Z
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

| #   | Truth                                                                              | Status     | Evidence                                                                          |
| --- | ---------------------------------------------------------------------------------- | ---------- | --------------------------------------------------------------------------------- |
| 1   | GetOperationalState returns stale_route_count > 0 for a peer in stale retention   | VERIFIED | `handle_get_gr_state()` calls `adj_rib_in.stale_count_for_peer()` — test_get_gr_state_stale_retention asserts stale_count=2 |
| 2   | GetOperationalState returns stalepath_timer_remaining > 0 for peer with active timer | VERIFIED | `checked_duration_since(Instant::now()).as_secs() as u32` in handle_get_gr_state() — test asserts >0 |
| 3   | GetOperationalState returns gr_state string matching peer's current GR state        | VERIFIED | GrState variants mapped to strings in handle_get_gr_state(); 3 tests cover NotCapable, StaleRetention, Converged |
| 4   | GetOperationalState returns tcp_md5_enabled=true for a peer with password configured | VERIFIED | `tcp_md5_enabled: p.password.is_some()` in router.rs GetOperationalState handler |
| 5   | GetOperationalState returns tcp_md5_enabled=false for a peer without password      | VERIFIED | Same expression: `p.password.is_some()` returns false when None |
| 6   | GetOperationalState returns selection_deferral_time from router config             | VERIFIED | `selection_deferral_time: current_config.selection_deferral_time.unwrap_or(360)` in router.rs |

**Score:** 6/6 truths verified

### Required Artifacts

| Artifact                        | Expected                                      | Status     | Details                                                                 |
| ------------------------------- | --------------------------------------------- | ---------- | ----------------------------------------------------------------------- |
| `proto/openrouter.proto`        | BgpNeighborSummary with GR and auth fields    | VERIFIED | Fields 5-8 (stale_route_count, stalepath_timer_remaining, gr_state, tcp_md5_enabled) present; selection_deferral_time field 3 on OperationalState |
| `src/management/commands.rs`    | Extended OperationalState with per-peer GR info | VERIFIED | NeighborState struct with gr_state, stale_route_count, stalepath_timer_remaining, tcp_md5_enabled; OperationalState.selection_deferral_time |
| `src/rib/manager.rs`            | GetGrState RibCommand returning per-peer GR data | VERIFIED | RibCommand::GetGrState variant defined; handle_get_gr_state() method iterates config.peers; dispatch arm in run() |
| `src/router.rs`                 | GetOperationalState handler populating GR and auth fields | VERIFIED | RibCommand::GetGrState query wired after GetLocRib; NeighborState constructed with tcp_md5_enabled, gr_state, stale counts |

### Key Link Verification

| From                          | To                       | Via                                              | Status   | Details                                                                                    |
| ----------------------------- | ------------------------ | ------------------------------------------------ | -------- | ------------------------------------------------------------------------------------------ |
| `src/router.rs`               | `src/rib/manager.rs`     | `RibCommand::GetGrState`                         | WIRED   | `rib_tx_for_grpc.send(RibCommand::GetGrState { reply_tx: gr_tx }).await` at line 153; result used in NeighborState construction |
| `src/management/server.rs`    | `proto/openrouter.proto` | `ops_state_to_proto_response` populates new fields | WIRED   | All four BgpNeighborSummary fields (stale_route_count, stalepath_timer_remaining, gr_state, tcp_md5_enabled) mapped from NeighborState; selection_deferral_time mapped on OperationalState |

### Requirements Coverage

| Requirement | Source Plan | Description                                                          | Status     | Evidence                                                                    |
| ----------- | ----------- | -------------------------------------------------------------------- | ---------- | --------------------------------------------------------------------------- |
| OBS-01      | 16-01-PLAN  | gRPC GetOperationalState includes GR state per peer (restart timer remaining, stale route count) | SATISFIED | gr_state string, stalepath_timer_remaining (u32 seconds), and stale_route_count all present in proto and populated in handler |
| OBS-02      | 16-01-PLAN  | gRPC GetOperationalState includes TCP-MD5 auth status per peer (enabled/disabled) | SATISFIED | tcp_md5_enabled bool (field 8 of BgpNeighborSummary) derived from PeerConfig.password.is_some() |

No orphaned requirements: REQUIREMENTS.md maps only OBS-01 and OBS-02 to Phase 16, both covered.

### Anti-Patterns Found

None. No TODO/FIXME/placeholder comments in any of the five modified files. All new fields have real implementations, not stubs.

### Human Verification Required

None required for automated checks. The following are informational only:

**End-to-end gRPC smoke test (optional manual check)**

Test: Deploy with a GR-capable peer, drop the peer session, call `grpcurl ... ManagementService.Get`, and inspect the response.
Expected: BgpNeighborSummary for the dropped peer shows gr_state="stale_retention", stale_route_count>0, stalepath_timer_remaining>0, and tcp_md5_enabled matching whether a password is configured.
Why human: Requires live Containerlab topology with an FRR or BIRD peer; cannot verify with unit tests alone.

### Gaps Summary

No gaps. All six observable truths are verified. Both requirement IDs are satisfied. The build compiles cleanly and 361/361 unit tests pass (including all 3 new GR state tests: test_get_gr_state_not_capable, test_get_gr_state_stale_retention, test_get_gr_state_converged).

---

_Verified: 2026-03-21T23:30:00Z_
_Verifier: Claude (gsd-verifier)_
