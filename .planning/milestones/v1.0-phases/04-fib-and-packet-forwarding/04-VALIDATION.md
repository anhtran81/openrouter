---
phase: 4
slug: fib-and-packet-forwarding
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-19
---

# Phase 4 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in test + tokio::test |
| **Config file** | None |
| **Quick run command** | `cargo test --lib fib` |
| **Full suite command** | `cargo test --lib` |
| **Estimated runtime** | ~5 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib fib`
- **After every plan wave:** Run `cargo test --lib`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 5 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 04-01-01 | 01 | 1 | FWD-01,02,03,05 | unit | `cargo test --lib fib` | ❌ W0 | ⬜ pending |
| 04-02-01 | 02 | 2 | FWD-01,02 | unit | `cargo test --lib rib::manager` | ❌ W0 | ⬜ pending |
| 04-02-02 | 02 | 2 | FWD-04 | manual | Containerlab ping test | ❌ manual | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/fib/mod.rs` — FibSink trait
- [ ] `src/fib/task.rs` — FibSyncTask, FibCommand, reconcile() with MockFibSink tests
- [ ] `src/fib/netlink.rs` — NetlinkFib implementing FibSink
- [ ] `rtnetlink = "0.20"` in Cargo.toml
- [ ] `mockall = "0.12"` in Cargo.toml (dev-dependencies)

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| End-to-end packet forwarding | FWD-04 | Requires Containerlab + kernel | Deploy topology, check `ip route show`, run `ping` |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 5s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
