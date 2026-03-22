---
phase: 15-gr-restarting-speaker-and-notification-gr
verified: 2026-03-21T06:00:00Z
status: gaps_found
score: 11/12 must-haves verified
re_verification: false
gaps:
  - truth: "selection_deferral_time is exposed via gRPC (GR-11)"
    status: partial
    reason: "GR-11 requires selection_deferral_time to be exposed via gRPC (GetOperationalState), but only TOML-only config was added. The proto OperationalState message has no deferral_time field; server.rs explicitly comments '// not in proto — TOML-only config'."
    artifacts:
      - path: "proto/openrouter.proto"
        issue: "OperationalState message has no selection_deferral_time field"
      - path: "src/management/server.rs"
        issue: "selection_deferral_time is set to None as a no-op placeholder, not read from proto"
    missing:
      - "Add selection_deferral_time field to OperationalState proto message"
      - "Populate selection_deferral_time from RibManager deferral state in GetOperationalState handler"
human_verification:
  - test: "Run Containerlab GR integration tests"
    expected: "sudo bash labs/run-tests-gr.sh exits 0 and prints 'ALL GR TESTS PASSED' for tests 1-11 including restart cycle (Test 7), EoR verification (Test 8), route convergence (Test 9), selection deferral (Test 10), and NOTIFICATION GR stale retention (Test 11)"
    why_human: "Containerlab environment with Docker and clab binary required. Tests involve docker stop/start cycles to simulate OpenRouter restart, FRR neighbor JSON inspection for R-bit and EoR fields, and BIRD route count assertions during CEASE stale window."
---

# Phase 15: GR Restarting Speaker and NOTIFICATION GR Verification Report

**Phase Goal:** OpenRouter itself can restart gracefully — setting the R bit, deferring route selection until GR-capable peers send EoR, and treating NOTIFICATION messages from GR-capable peers as graceful events unless Hard Reset is signaled

**Verified:** 2026-03-21T06:00:00Z
**Status:** gaps_found
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|---------|
| 1 | OpenRouter detects restart via /tmp/openrouter-gr-state and sets R bit | VERIFIED | `src/gr_state.rs`: `detect_restart()` reads and removes state file. `src/main.rs:58-59`: calls `detect_restart()`, sets `config.is_restarting`. `src/bgp/fsm.rs:494`: `restart_state: self.is_restarting` in `build_open()`. Tests: `gr_restarting_r_bit_set_when_is_restarting_true` passes. |
| 2 | Normal startup advertises restart_state=false in OPEN | VERIFIED | `src/bgp/fsm.rs:494`: `restart_state: self.is_restarting`; default is `false`. Test: `gr_normal_startup_no_r_bit` passes. |
| 3 | selection_deferral_time is configurable in TOML with 360s default | VERIFIED | `src/config/types.rs:37`: `pub selection_deferral_time: Option<u64>`. Tests: `test_selection_deferral_time_config` (Some(120)) and `test_selection_deferral_time_absent_defaults_to_none` (None) both pass. |
| 4 | selection_deferral_time is exposed via gRPC | FAILED | `proto/openrouter.proto` OperationalState has no `selection_deferral_time` field. `src/management/server.rs:163` explicitly comments "not in proto — TOML-only config". GR-11 requires gRPC exposure. |
| 5 | Hard Reset capability (code 9) is advertised in OPEN | VERIFIED | `src/bgp/capabilities.rs:18`: `HardReset` variant. `src/bgp/fsm.rs:500`: `Capability::HardReset` in `build_open()`. Test: `test_build_open_includes_hard_reset` passes. |
| 6 | NotificationMessage has hard_reset() and is_hard_reset() | VERIFIED | `src/bgp/messages.rs:216-221`: `hard_reset()` returns `{error_code:6, error_subcode:6}`. `is_hard_reset()` checks both fields. Tests: `test_notification_hard_reset` and `notification_is_hard_reset_checks_both_code_and_subcode` pass. |
| 7 | GR state file is written on clean shutdown (SIGTERM/ctrl-c) | VERIFIED | `src/main.rs:73-77`: SIGTERM and ctrl-c branches call `gr_state::write_restart_state()` before exit via `tokio::select!`. |
| 8 | Non-GR peers withheld during deferral; GR peers receive routes immediately | VERIFIED | `src/rib/manager.rs:1004-1030`: `send_outbound_updates_deferral_aware()` filters to GR-capable peers (`GrState::Normal/Converged/StaleRetention`) when `deferral_active`. Tests: `test_selection_deferral_withholds_non_gr` and `test_selection_deferral_active_on_restarting_mgr` pass. |
| 9 | Deferral ends when all GR-capable peers send EoR OR timer fires | VERIFIED | `src/rib/manager.rs:745-750`: EoR removes from `deferral_pending_peers`, calls `end_deferral()` when empty. `src/rib/manager.rs:1090-1094`: `check_deferral_timer()` calls `end_deferral()` when deadline elapsed. Tests: `test_selection_deferral_ends_on_all_eor` and `test_selection_deferral_timer_fires` pass. |
| 10 | EoR (empty UPDATE) sent to ALL peers after deferral ends | VERIFIED | `src/rib/manager.rs:1117`: `send_eor_to_all_peers()` iterates `peer_senders`. Called from `end_deferral()` at line 1113. Test: `test_eor_sent_to_all_peers_on_deferral_end` passes. |
| 11 | NOTIFICATION from GR-capable peer retains stale routes unless Hard Reset | VERIFIED | `src/session.rs:207-212`: enriches `NotificationReceived` → `NotificationReceivedGraceful` for GR peers with non-hard-reset NOTIFICATIONs. `src/rib/manager.rs:654-663`: `handle_peer_down_with_reason()` retains stale on `NotificationReceivedGraceful`. Test: `test_notification_gr_peer_retains_stale` passes. |
| 12 | Hard Reset NOTIFICATION flushes routes for GR peer | VERIFIED | `src/rib/manager.rs:663`: `is_hard_reset_flush` is true for `NotificationReceived` reason, bypasses stale retention. Test: `test_hard_reset_notification_flushes_routes` passes. |

**Score:** 11/12 truths verified

---

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/gr_state.rs` | `detect_restart()` and `write_restart_state()` | VERIFIED | Created new module; both functions present with tests |
| `src/config/types.rs` | `selection_deferral_time` and `is_restarting` fields | VERIFIED | Both fields present; `is_restarting` has `#[serde(skip)]` |
| `src/main.rs` | Restart detection and state file write on shutdown | VERIFIED | `detect_restart()` called at startup; `tokio::select!` with SIGTERM/ctrl-c branches calling `write_restart_state()` |
| `src/bgp/capabilities.rs` | `HardReset` variant (code 9) | VERIFIED | Variant at line 18; parse arm at line 91; encode arm at line 152 |
| `src/bgp/messages.rs` | `hard_reset()` and `is_hard_reset()` | VERIFIED | Both methods present and tested |
| `src/bgp/fsm.rs` | R bit via `is_restarting`; `NotificationReceivedGraceful` variant | VERIFIED | `restart_state: self.is_restarting` at line 494; `NotificationReceivedGraceful` at line 56 |
| `src/session.rs` | `last_notification`/`peer_supports_gr` state; NOTIFICATION enrichment | VERIFIED | Both fields in `SessionState`; enrichment logic in `execute_actions` at lines 207-212 |
| `src/router.rs` | `reason` threaded to `RibCommand::PeerDown` | VERIFIED | Line 103: `RibCommand::PeerDown { peer: peer_addr, reason }` |
| `src/rib/manager.rs` | Deferral state machine; `handle_peer_down_with_reason`; EoR broadcast | VERIFIED | `deferral_active`, `deferral_deadline`, `deferral_pending_peers` fields; `send_eor_to_all_peers()`; `end_deferral()`; `check_deferral_timer()` all present |
| `proto/openrouter.proto` | `selection_deferral_time` in OperationalState | MISSING | GR-11 requires gRPC exposure; `OperationalState` has only `neighbors` and `loc_rib` |
| `labs/run-tests-gr.sh` | Integration tests for restart, EoR, NOTIFICATION GR | VERIFIED | Tests 7-11 added; bash -n syntax check passes |
| `labs/openrouter-gr.toml` | `selection_deferral_time = 15` | VERIFIED | Line 3: `selection_deferral_time = 15` |

---

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/main.rs` | `src/bgp/fsm.rs` | `is_restarting` threaded through `RouterConfig` | WIRED | `main.rs:59` sets `config.is_restarting`; `session.rs:311` passes `router_config.is_restarting` to `Fsm::new()` |
| `src/bgp/fsm.rs` | `src/bgp/capabilities.rs` | `build_open` includes `Capability::HardReset` | WIRED | `fsm.rs:500`: `Capability::HardReset` in capabilities vec |
| `src/session.rs` | `src/router.rs` | `PeerEvent::SessionDown` carries enriched `SessionDownReason` | WIRED | `session.rs:207-215`: enrichment to `NotificationReceivedGraceful`; `router.rs:103`: passes `reason` to `RibCommand::PeerDown` |
| `src/router.rs` | `src/rib/manager.rs` | `RibCommand::PeerDown` carries reason | WIRED | `router.rs:103`: `RibCommand::PeerDown { peer, reason }`; `rib/manager.rs:306-307`: matches and calls `handle_peer_down_with_reason(peer, reason)` |
| `src/rib/manager.rs` | sessions (all peers) | `send_eor_to_all_peers` via `peer_senders` | WIRED | `rib/manager.rs:1117-1125`: iterates `peer_senders`, sends `PeerCommand::SendUpdate` |

---

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|---------|
| GR-08 | 15-01, 15-03 | Router sets R bit in GR capability when restarting | SATISFIED | `fsm.rs:494`: `restart_state: self.is_restarting`; state file detection; test `gr_restarting_r_bit_set_when_is_restarting_true` passes |
| GR-09 | 15-02, 15-03 | Router defers best-path selection until all GR peers send EoR or timer expires | SATISFIED | `rib/manager.rs`: `deferral_active`, `deferral_pending_peers`, `check_deferral_timer()`, `end_deferral()`; all 3 deferral tests pass |
| GR-10 | 15-02, 15-03 | Router sends EoR to all peers after completing initial route advertisement on restart | SATISFIED | `rib/manager.rs:1117`: `send_eor_to_all_peers()` called from `end_deferral()`; test `test_eor_sent_to_all_peers_on_deferral_end` passes |
| GR-11 | 15-01 | Selection_Deferral_Timer is configurable (default 360s) and exposed via gRPC | PARTIAL | Configurable via TOML (SATISFIED): `src/config/types.rs:37`. gRPC exposure (MISSING): `proto/openrouter.proto` OperationalState lacks `selection_deferral_time` field; server.rs comments "not in proto" |
| GR-12 | 15-01, 15-03 | Router supports Hard Reset subcode (cease/6) to signal non-graceful session termination | SATISFIED | `NotificationMessage::hard_reset()` (6,6); `Capability::HardReset` code 9; advertised in `build_open()`; tests pass |
| GR-13 | 15-02, 15-03 | Router treats NOTIFICATION from GR-capable peer as graceful event (retain routes) unless Hard Reset | SATISFIED | `session.rs` enriches to `NotificationReceivedGraceful`; `rib/manager.rs:handle_peer_down_with_reason()` retains stale; tests `test_notification_gr_peer_retains_stale` and `test_hard_reset_notification_flushes_routes` pass |

**Note on GR-11 scope:** The plan's must_haves only required "selection_deferral_time is configurable in TOML with 360s default" — it did not include gRPC exposure in the plan tasks. The requirement text in REQUIREMENTS.md and the RESEARCH.md both say "exposed via gRPC", but the plan's task 6 only added default values to the gRPC-to-config converter for compatibility, not proto/gRPC exposure. This is a genuine gap against the requirement.

---

### Anti-Patterns Found

No blocking anti-patterns detected. Scan of key modified files:

| File | Pattern | Severity | Impact |
|------|---------|----------|--------|
| `src/management/server.rs:163` | `selection_deferral_time: None, // not in proto` | Info | Intentional placeholder — expected, but reveals the GR-11 gap |

---

### Human Verification Required

#### 1. Containerlab GR Integration Tests (Tests 7-11)

**Test:** Build OpenRouter binary, copy to labs/, run `sudo bash labs/run-tests-gr.sh`

**Expected:**
- Test 7 (GR-08): FRR `show bgp neighbor json` shows `restartBitReceived: true` after OpenRouter restart via `docker stop/start`
- Test 8 (GR-09): FRR neighbor JSON shows `endOfRibReceived` after post-restart convergence
- Test 9 (GR-10): FRR and BIRD route tables intact after OpenRouter restart (no route loss)
- Test 10 (GR-12): Both GR peers converge within `selection_deferral_time=15s` window
- Test 11 (GR-13): BIRD retains FRR routes as stale after FRR sends CEASE (`clear bgp`); routes restored after FRR reconnects and sends EoR
- Final output: "ALL GR TESTS PASSED"

**Why human:** Requires Containerlab environment (clab binary + Docker). Tests involve docker stop/start cycles, FRR vtysh JSON inspection, BIRD route count assertions. Not automatable without Containerlab.

**Setup:**
```bash
which clab                             # verify Containerlab installed
cargo build --release
cp target/release/openrouter labs/openrouter-binary
sudo bash labs/run-tests-gr.sh
```

---

### Gaps Summary

**1 automated gap (GR-11 partial):** The `selection_deferral_time` configuration field is fully implemented in TOML and deserializes correctly (TOML part of GR-11 satisfied). However, GR-11 also requires the value to be "exposed via gRPC". The `proto/openrouter.proto` OperationalState message has no `selection_deferral_time` field, and `src/management/server.rs` explicitly sets it to `None` with a comment "not in proto — TOML-only config". This was a planning gap: the 15-01 PLAN's must_haves and tasks did not include gRPC proto changes, so the executor correctly followed the plan but missed the full requirement. The fix requires: (1) adding `uint64 selection_deferral_time = N` to OperationalState in the proto, (2) regenerating bindings, (3) populating it from `RibManager.deferral_deadline` remaining time or from config.

**1 human-verification-needed item:** Containerlab integration tests (Tests 7-11 in `labs/run-tests-gr.sh`) are written and syntax-valid but cannot be executed without the Containerlab environment. This was deferred by the user as expected.

---

_Verified: 2026-03-21T06:00:00Z_
_Verifier: Claude (gsd-verifier)_
