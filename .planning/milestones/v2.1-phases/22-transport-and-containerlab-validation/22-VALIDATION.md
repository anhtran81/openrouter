---
phase: 22
slug: transport-and-containerlab-validation
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-22
---

# Phase 22 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) + Containerlab integration |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib peer_manager --lib session --lib config` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~15 seconds (unit), ~60 seconds (containerlab) |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib peer_manager --lib session`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 15 seconds (unit tests)

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 22-01-01 | 01 | 1 | XPORT-01 | unit | `cargo test --lib peer_manager::tests::ipv6_peer` | ❌ W0 | ⬜ pending |
| 22-01-02 | 01 | 1 | XPORT-02 | unit | `cargo test --lib peer_manager::tests::dual_stack` | ❌ W0 | ⬜ pending |
| 22-02-01 | 02 | 2 | XPORT-03 | manual | Containerlab FRR IPv6 exchange | N/A | ⬜ pending |
| 22-02-02 | 02 | 2 | XPORT-04 | manual | Containerlab BIRD IPv6 exchange | N/A | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Unit test stubs for XPORT-01 and XPORT-02

*Existing cargo test infrastructure covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR IPv6 route exchange | XPORT-03 | Requires live Containerlab | Deploy topology, check `ip -6 route` |
| BIRD IPv6 route exchange | XPORT-04 | Requires live Containerlab | Deploy topology, check `ip -6 route` |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 15s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
