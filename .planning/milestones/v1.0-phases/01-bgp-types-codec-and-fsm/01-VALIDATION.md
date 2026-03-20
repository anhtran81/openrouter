---
phase: 1
slug: bgp-types-codec-and-fsm
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-19
---

# Phase 1 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in test + `#[tokio::test]` for async |
| **Config file** | None — `cargo test` discovers all `#[test]` automatically |
| **Quick run command** | `cargo test -p openrouter --lib 2>&1 \| tail -20` |
| **Full suite command** | `cargo test -p openrouter 2>&1` |
| **Estimated runtime** | ~5 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test -p openrouter --lib 2>&1 | tail -20`
- **After every plan wave:** Run `cargo test -p openrouter 2>&1`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 5 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 01-01-01 | 01 | 1 | SES-02 | unit | `cargo test bgp::codec:: -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-01-02 | 01 | 1 | SES-11 | unit | `cargo test bgp::codec::cancel_safety -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-02-01 | 02 | 1 | SES-03 | unit | `cargo test bgp::capabilities:: -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-02-02 | 02 | 1 | SES-04 | unit | `cargo test bgp::capabilities::four_octet -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-03-01 | 03 | 2 | SES-01 | unit | `cargo test fsm:: -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-03-02 | 03 | 2 | SES-05 | unit | `cargo test fsm::hold_timer_negotiation -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-03-03 | 03 | 2 | SES-06 | unit | `cargo test fsm::keepalive_interval -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-03-04 | 03 | 2 | SES-07 | unit | `cargo test fsm::hold_timer_expired -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-03-05 | 03 | 2 | SES-09 | unit | `cargo test fsm::send_hold_timer -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-03-06 | 03 | 2 | TST-01 | unit | `cargo test fsm:: -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-04-01 | 04 | 3 | SES-08 | unit | `cargo test peer_manager::collision -p openrouter --lib` | ❌ W0 | ⬜ pending |
| 01-04-02 | 04 | 3 | SES-10 | integration | `cargo test session::peer_isolation -p openrouter` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/bgp/codec.rs` — unit tests for BgpCodec::decode with good/truncated/malformed frames; covers SES-02, SES-11
- [ ] `src/bgp/capabilities.rs` — unit tests for known caps parsed, unknown caps ignored, 4-byte ASN round-trip; covers SES-03, SES-04
- [ ] `src/bgp/fsm.rs` — unit tests for all 6 states × key events, hold timer negotiation/expiry, keepalive interval, SendHoldTimer; covers SES-01, SES-05..07, SES-09, TST-01
- [ ] `src/peer_manager.rs` — unit tests for collision detection; covers SES-08
- [ ] `tests/session_isolation.rs` — integration test with two mock peers; covers SES-10
- [ ] Framework: none needed — Rust built-in test is zero-config

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR session reaches Established | SES-01 | Requires Containerlab + FRR Docker | Run `containerlab deploy`, check `vtysh -c 'show bgp summary'` on FRR node |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 5s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
