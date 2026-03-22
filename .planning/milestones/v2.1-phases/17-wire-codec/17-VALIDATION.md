---
phase: 17
slug: wire-codec
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-22
---

# Phase 17 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib bgp::attributes --lib bgp::update` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~15 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib bgp::attributes --lib bgp::update`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 15 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 17-01-01 | 01 | 1 | CODEC-01 | unit | `cargo test --lib bgp::update::tests::parse_mp_reach` | ❌ W0 | ⬜ pending |
| 17-01-02 | 01 | 1 | CODEC-02 | unit | `cargo test --lib bgp::update::tests::parse_mp_unreach` | ❌ W0 | ⬜ pending |
| 17-01-03 | 01 | 1 | CODEC-03 | unit | `cargo test --lib bgp::update::tests::encode_ipv6_nexthop` | ❌ W0 | ⬜ pending |
| 17-01-04 | 01 | 1 | CODEC-04 | unit | `cargo test --lib bgp::update::tests::encode_mp_unreach` | ❌ W0 | ⬜ pending |
| 17-01-05 | 01 | 1 | CODEC-05 | unit | `cargo test --lib bgp::update::tests::no_type3_nexthop_ipv6` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test functions for CODEC-01 through CODEC-05 in `src/bgp/update.rs` (inline tests)
- [ ] Test helper to build raw MP_REACH_NLRI/MP_UNREACH_NLRI byte sequences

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
