---
phase: 27
slug: route-leak-prevention
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-24
---

# Phase 27 — Validation Strategy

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
| 27-01-01 | 01 | 1 | ROLE-01 | unit | `cargo test bgp_role` | ❌ W0 | ⬜ pending |
| 27-01-02 | 01 | 1 | ROLE-01 | unit | `cargo test otc` | ❌ W0 | ⬜ pending |
| 27-02-01 | 02 | 2 | ROLE-03, ROLE-04 | unit | `cargo test otc_ingress` | ❌ W0 | ⬜ pending |
| 27-02-02 | 02 | 2 | ROLE-03, ROLE-04 | unit | `cargo test otc_egress` | ❌ W0 | ⬜ pending |
| 27-03-01 | 03 | 2 | ROLE-02, ROLE-05, ROLE-06 | unit | `cargo test role_mismatch` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test stubs for BGP Role capability codec (ROLE-01)
- [ ] Test stubs for OTC attribute codec (ROLE-01)
- [ ] Test stubs for OTC ingress/egress enforcement (ROLE-03, ROLE-04)
- [ ] Test stubs for role mismatch NOTIFICATION (ROLE-02, ROLE-05)

*Existing test infrastructure (cargo test) covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR `neighbor X role` interop | ROLE-01 | Requires live FRR peer | Deploy in containerlab, configure BGP roles on both sides, verify OPEN exchange |
| Role Mismatch tears down session | ROLE-02 | Requires live peer interaction | Configure mismatched roles, verify NOTIFICATION sent and session drops |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
