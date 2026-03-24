---
phase: 26
slug: session-hardening
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-24
---

# Phase 26 — Validation Strategy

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
| 26-01-01 | 01 | 1 | GTSM-01 | unit | `cargo test gtsm` | ❌ W0 | ⬜ pending |
| 26-01-02 | 01 | 1 | GTSM-02 | unit | `cargo test gtsm` | ❌ W0 | ⬜ pending |
| 26-01-03 | 01 | 1 | GTSM-03 | unit | `cargo test gtsm` | ❌ W0 | ⬜ pending |
| 26-01-04 | 01 | 1 | GTSM-04 | unit | `cargo test gtsm` | ❌ W0 | ⬜ pending |
| 26-02-01 | 02 | 1 | SHUT-01 | unit | `cargo test shutdown` | ❌ W0 | ⬜ pending |
| 26-02-02 | 02 | 1 | SHUT-02 | unit | `cargo test shutdown` | ❌ W0 | ⬜ pending |
| 26-02-03 | 02 | 1 | SHUT-03 | unit | `cargo test shutdown` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test stubs for GTSM socket options (GTSM-01 through GTSM-04)
- [ ] Test stubs for shutdown communication encoding/decoding (SHUT-01 through SHUT-03)

*Existing test infrastructure (cargo test) covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| GTSM drops TTL<255 packets | GTSM-01 | Requires real kernel socket with multi-hop topology | Deploy in containerlab, send BGP from 2-hop peer, verify rejection |
| IPv6 MINHOPCOUNT enforcement | GTSM-02 | Requires IPv6 kernel socket | Deploy in containerlab with IPv6 peers, verify socket option |
| FRR interop with shutdown reason | SHUT-03 | Requires live FRR peer | Deploy in containerlab, trigger admin shutdown with reason, check FRR logs |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
