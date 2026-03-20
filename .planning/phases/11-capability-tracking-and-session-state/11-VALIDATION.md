---
phase: 11
slug: capability-tracking-and-session-state
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-20
---

# Phase 11 — Validation Strategy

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
| 11-01-01 | 01 | 1 | SESS-04 | unit | `cargo test peer_supports_route_refresh` | ❌ W0 | ⬜ pending |
| 11-01-02 | 01 | 1 | SESS-05 | unit | `cargo test negotiated_hold_time_in_grpc` | ❌ W0 | ⬜ pending |
| 11-02-01 | 02 | 2 | SESS-06 | unit | `cargo test connect_retry_configurable` | ❌ W0 | ⬜ pending |
| 11-02-02 | 02 | 2 | SESS-07 | unit | `cargo test always_compare_med` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test stubs for capability tracking (route refresh, 4-byte ASN)
- [ ] Test stubs for negotiated hold time in gRPC response
- [ ] Test stubs for configurable connect-retry interval
- [ ] Test stubs for always-compare-med MED comparison

*Existing cargo test infrastructure covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| gRPC response shows hold time | SESS-05 | Requires running router with gRPC client | Start router, connect peer, query GetOperationalState |
| Route Refresh not sent to incapable peer | SESS-04 | Requires Containerlab with FRR peer | Configure FRR without route-refresh, verify no ROUTE-REFRESH sent |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 15s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
