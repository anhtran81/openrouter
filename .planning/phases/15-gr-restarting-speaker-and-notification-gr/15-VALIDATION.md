---
phase: 15
slug: gr-restarting-speaker-and-notification-gr
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-21
---

# Phase 15 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) + bash containerlab scripts |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo test && sudo bash labs/run-tests-gr.sh` |
| **Estimated runtime** | ~30 seconds (cargo test) + ~180 seconds (containerlab) |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | Status |
|---------|------|------|-------------|-----------|-------------------|--------|
| 15-01-01 | 01 | 1 | GR-08 | unit | `cargo test r_bit` | pending |
| 15-01-01 | 01 | 1 | GR-11 | unit | `cargo test selection_deferral` | pending |
| 15-01-02 | 01 | 1 | GR-12, GR-13 | unit | `cargo test hard_reset` | pending |
| 15-02-01 | 02 | 2 | GR-09 | unit | `cargo test deferral` | pending |
| 15-02-01 | 02 | 2 | GR-10 | unit | `cargo test eor_sent` | pending |
| 15-03-01 | 03 | 3 | ALL | containerlab | `sudo bash labs/run-tests-gr.sh` | pending |

*Status: pending / green / red / flaky*

---

## Wave 0 Requirements

- [ ] `is_restarting` flag threaded through FSM and build_open
- [ ] Selection Deferral Timer in RibManager
- [ ] Hard Reset subcode handling in session/NOTIFICATION dispatch
- [ ] EoR generation after initial route advertisement
- [ ] Extended `labs/run-tests-gr.sh` with restarting speaker tests

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| R bit set in OPEN after restart | GR-08 | Requires container restart cycle | Stop/start OpenRouter in Containerlab, capture OPEN |
| Route deferral during restart window | GR-09 | Requires multi-peer topology | Verify non-GR peer gets no routes until deferral ends |
| EoR sent after restart convergence | GR-10 | Requires Containerlab | Check FRR logs for EoR receipt |
| NOTIFICATION GR retains stale routes | GR-13 | Requires CEASE NOTIFICATION | Send CEASE from FRR, verify stale retention |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
