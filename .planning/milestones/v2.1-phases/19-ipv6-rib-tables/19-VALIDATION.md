---
phase: 19
slug: ipv6-rib-tables
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-22
---

# Phase 19 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib rib --lib session --lib decision` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~15 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib rib --lib session`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 15 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 19-01-01 | 01 | 1 | RIB-01 | unit | `cargo test --lib rib::adj_rib_in_v6` | ❌ W0 | ⬜ pending |
| 19-01-02 | 01 | 1 | RIB-02 | unit | `cargo test --lib decision::select` | ❌ W0 | ⬜ pending |
| 19-02-01 | 02 | 2 | RIB-03 | unit | `cargo test --lib session::tests::ipv6_eor` | ❌ W0 | ⬜ pending |
| 19-02-02 | 02 | 2 | RIB-04 | unit | `cargo test --lib rib::manager::tests::ipv6_outbound_gating` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test functions for RIB-01 through RIB-04 (inline tests in respective modules)

*Existing cargo test infrastructure covers framework needs.*

---

## Manual-Only Verifications

*All phase behaviors have automated verification.*

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 15s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
