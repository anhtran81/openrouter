---
phase: 28
slug: origin-security
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-27
---

# Phase 28 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~30 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 28-01-01 | 01 | 1 | RPKI-01, RPKI-02 | unit | `cargo test validation_state` | ❌ W0 | ⬜ pending |
| 28-01-02 | 01 | 1 | RPKI-02 | unit | `cargo test rpki_validity` | ❌ W0 | ⬜ pending |
| 28-02-01 | 02 | 2 | RPKI-03, RPKI-04 | unit | `cargo test vrp_table` | ❌ W0 | ⬜ pending |
| 28-02-02 | 02 | 2 | RPKI-05, RPKI-06 | unit | `cargo test rtr` | ❌ W0 | ⬜ pending |
| 28-03-01 | 03 | 3 | RPKI-07 | unit | `cargo test rpki_revalidat` | ❌ W0 | ⬜ pending |
| 28-03-02 | 03 | 3 | RPKI-08 | unit | `cargo test rpki_policy` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test stubs for ValidationState type and Route field (RPKI-01, RPKI-02)
- [ ] Test stubs for VRP table and RTR client (RPKI-03 through RPKI-06)
- [ ] Test stubs for re-validation and policy enforcement (RPKI-07, RPKI-08)

*Existing test infrastructure (cargo test) covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| RTR connection to live Routinator | RPKI-03 | Requires running Routinator instance | Deploy Routinator in containerlab, configure rpki_cache, verify `show rpki` output |
| VRP stale retention on disconnect | RPKI-05 | Requires killing Routinator mid-session | Connect, populate VRPs, kill Routinator, verify routes retain validation state |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
