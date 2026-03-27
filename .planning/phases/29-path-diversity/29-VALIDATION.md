---
phase: 29
slug: path-diversity
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-27
---

# Phase 29 — Validation Strategy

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
| 29-01-01 | 01 | 1 | APATH-01 | unit | `cargo test add_path` | ❌ W0 | ⬜ pending |
| 29-01-02 | 01 | 1 | APATH-01 | unit | `cargo test negotiated` | ❌ W0 | ⬜ pending |
| 29-02-01 | 02 | 2 | APATH-03, APATH-04 | unit | `cargo test adj_rib_in` | ❌ W0 | ⬜ pending |
| 29-02-02 | 02 | 2 | APATH-03 | unit | `cargo test add_path_nlri` | ❌ W0 | ⬜ pending |
| 29-03-01 | 03 | 3 | APATH-02, APATH-05 | unit | `cargo test adj_rib_out` | ❌ W0 | ⬜ pending |
| 29-03-02 | 03 | 3 | APATH-06 | unit | `cargo test path_id_alloc` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test stubs for Add-Path capability codec (APATH-01)
- [ ] Test stubs for AdjRibIn multi-path storage (APATH-03, APATH-04)
- [ ] Test stubs for AdjRibOut path ID assignment (APATH-02, APATH-05)

*Existing test infrastructure (cargo test) covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR addpath-tx-all-paths interop | APATH-01 | Requires live FRR peer with Add-Path | Deploy in containerlab, configure addpath, verify OPEN exchange and multi-path UPDATEs |
| Best path always in advertised set | APATH-05 | Requires multi-peer topology | Deploy 3-peer lab, inject multiple paths, verify best path present in Add-Path UPDATEs |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
