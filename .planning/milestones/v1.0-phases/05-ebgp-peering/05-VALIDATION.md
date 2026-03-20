---
phase: 5
slug: ebgp-peering
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-19
---

# Phase 5 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in test + tokio::test |
| **Config file** | None |
| **Quick run command** | `cargo test --lib rib::manager` |
| **Full suite command** | `cargo test --lib` |
| **Estimated runtime** | ~5 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib rib::manager`
- **After every plan wave:** Run `cargo test --lib`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 5 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 05-01-01 | 01 | 1 | EBG-02,03 | unit | `cargo test --lib rib::manager` | ❌ W0 | ⬜ pending |
| 05-02-01 | 02 | 2 | EBG-01,04 | unit | `cargo test --lib rib::manager` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] eBGP outbound transform tests (AS_PATH prepend, NEXT_HOP rewrite)
- [ ] Outbound UPDATE sending tests (PeerCommand::SendUpdate)
- [ ] Multi-peer route exchange tests

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Multi-peer eBGP exchange in Containerlab | EBG-04 | Requires 2 FRR peers + Containerlab | Deploy 2-peer topology, check routes exchanged |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity
- [ ] Wave 0 covers all MISSING references
- [ ] Feedback latency < 5s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
