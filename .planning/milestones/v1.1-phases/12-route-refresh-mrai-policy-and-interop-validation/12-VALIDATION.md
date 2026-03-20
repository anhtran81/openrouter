---
phase: 12
slug: route-refresh-mrai-policy-and-interop-validation
status: draft
nyquist_compliant: true
wave_0_complete: true
created: 2026-03-20
---

# Phase 12 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~15 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 15 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 12-01-01 | 01 | 1 | RFRSH-01 | unit | `cargo test route_refresh_readvertise` | TDD inline | pending |
| 12-01-02 | 01 | 1 | RFRSH-02 | unit | `cargo test end_of_rib_after_refresh` | TDD inline | pending |
| 12-01-03 | 01 | 1 | RFRSH-03 | unit | `cargo test route_refresh_gated_on_capability` | TDD inline | pending |
| 12-01-04 | 01 | 1 | RFRSH-04 | unit | `cargo test grpc_soft_reconfig_in` | TDD inline | pending |
| 12-01-05 | 01 | 1 | RFRSH-05 | unit | `cargo test enhanced_route_refresh_borr_eorr` | TDD inline | pending |
| 12-02-01 | 02 | 1 | RFRSH-06 | unit | `cargo test mrai_timer` | TDD inline | pending |
| 12-02-02 | 02 | 1 | RFRSH-07 | unit | `cargo test mrai_batch_flush` | TDD inline | pending |
| 12-03-01 | 03 | 2 | POL-01,02 | unit | `cargo test match_set_ext_community` | TDD inline | pending |
| 12-03-02 | 03 | 2 | POL-03,04 | unit | `cargo test match_set_large_community` | TDD inline | pending |
| 12-04-01 | 04 | 3 | INTOP-01,02,03 | integration | manual (Containerlab) | N/A | pending |

*Status: pending / green / red / flaky*

---

## Wave 0 Requirements

- [x] All unit tests created via TDD inline (`tdd="true"` with `<behavior>` blocks)
- [x] Existing cargo test infrastructure covers framework needs
- [x] Integration tests (INTOP) are manual Containerlab validations

*TDD inline satisfies Wave 0 for all automated tasks.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR Route Refresh interop | RFRSH-01/02 | Requires Containerlab with FRR peer | Deploy lab, `clear bgp soft in` on FRR, verify full re-advertisement |
| BIRD peer Established | INTOP-01 | Requires Containerlab with BIRD | Deploy lab with BIRD peer, verify session comes up |
| BIRD attribute pass-through | INTOP-02 | Requires Containerlab | Send routes through BIRD, verify attributes preserved |
| FRR+BIRD route refresh | INTOP-03 | Requires Containerlab | Trigger refresh on both peers, verify behavior |

---

## Validation Sign-Off

- [x] All tasks have `<automated>` verify or Wave 0 dependencies
- [x] Sampling continuity: no 3 consecutive tasks without automated verify
- [x] Wave 0 covers all MISSING references
- [x] No watch-mode flags
- [x] Feedback latency < 15s
- [x] `nyquist_compliant: true` set in frontmatter

**Approval:** approved — TDD inline for unit tests, manual for Containerlab integration
