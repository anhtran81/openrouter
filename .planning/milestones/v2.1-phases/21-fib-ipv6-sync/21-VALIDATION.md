---
phase: 21
slug: fib-ipv6-sync
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-22
---

# Phase 21 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib fib --lib rib::manager` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~15 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib fib --lib rib::manager`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 15 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 21-01-01 | 01 | 1 | FIB-01 | unit | `cargo test --lib fib::task_v6` | ❌ W0 | ⬜ pending |
| 21-01-02 | 01 | 1 | FIB-02 | unit | `cargo test --lib fib::task_v6::tests::reconcile_del` | ❌ W0 | ⬜ pending |
| 21-01-03 | 01 | 1 | FIB-03 | unit | `cargo test --lib fib::task_v6::tests::link_local_oif` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test functions for FIB-01 through FIB-03 in fib module

*Existing cargo test infrastructure covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| `ip -6 route show` confirms route installed | FIB-01 | Requires kernel netlink | Run in Containerlab (Phase 22) |
| `ip -6 route show` confirms route removed | FIB-02 | Requires kernel netlink | Run in Containerlab (Phase 22) |
| Link-local route with RTA_OIF resolves | FIB-03 | Requires kernel netlink | Run in Containerlab (Phase 22) |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 15s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
