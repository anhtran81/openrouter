---
phase: 14
slug: gr-capability-helper-role-and-enhanced-route-refresh
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-21
---

# Phase 14 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) + bash containerlab scripts |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo test && sudo bash labs/run-tests-gr.sh` |
| **Estimated runtime** | ~30 seconds (cargo test) + ~180 seconds (containerlab GR cycles) |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green + containerlab GR tests green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | Status |
|---------|------|------|-------------|-----------|-------------------|--------|
| 14-01-01 | 01 | 1 | GR-01 | unit | `cargo test graceful_restart` | pending |
| 14-01-01 | 01 | 1 | GR-14 | unit | `cargo test enhanced_route_refresh` | pending |
| 14-01-01 | 01 | 1 | GR-02 | unit | `cargo test end_of_rib` | pending |
| 14-02-01 | 02 | 1 | GR-03, GR-04 | unit | `cargo test stale` | pending |
| 14-02-01 | 02 | 1 | GR-05 | unit | `cargo test stalepath_timer` | pending |
| 14-02-01 | 02 | 1 | GR-06 | unit | `cargo test eor_clears_stale` | pending |
| 14-02-01 | 02 | 1 | GR-07 | unit | `cargo test gr_afi_validation` | pending |
| 14-03-01 | 03 | 2 | GR-15 | unit | `cargo test borr_eorr` | pending |
| 14-04-01 | 04 | 3 | ALL | containerlab | `sudo bash labs/run-tests-gr.sh` | pending |

*Status: pending / green / red / flaky*

---

## Wave 0 Requirements

- [ ] GR capability parsing/encoding in `src/bgp/capabilities.rs`
- [ ] `GrState` enum and stalepath timer integration in peer/RIB management
- [ ] EoR detection in `src/session.rs`
- [ ] `is_stale` flag on route entries in `src/rib/types.rs`
- [ ] `labs/topology-gr.clab.yml` — GR-specific Containerlab topology
- [ ] `labs/run-tests-gr.sh` — GR integration test script

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR peer restart: routes retained as stale | GR-03, GR-06 | Requires Containerlab + pkill bgpd | Deploy GR topology, kill FRR bgpd, verify routes still in RIB |
| Stalepath timer expiry: routes flushed | GR-05 | Requires Containerlab with short timer | Kill bgpd, wait beyond stalepath, verify withdrawals sent |
| BIRD restart cycle: stale routes correct | GR-07 | Requires Containerlab with BIRD | Kill BIRD, verify stale retention through restart |
| FRR bug #20995: second restart cycle | GR-03 | FRR-specific bug workaround | Run two restart cycles, verify correctness on cycle 2 |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
