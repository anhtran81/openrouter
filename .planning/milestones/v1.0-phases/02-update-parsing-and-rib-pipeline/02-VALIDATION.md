---
phase: 2
slug: update-parsing-and-rib-pipeline
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-19
---

# Phase 2 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in (`cargo test`) |
| **Config file** | None — built-in |
| **Quick run command** | `cargo test --lib 2>&1` |
| **Full suite command** | `cargo test 2>&1` |
| **Estimated runtime** | ~5 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib 2>&1`
- **After every plan wave:** Run `cargo test 2>&1`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 5 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 02-01-01 | 01 | 1 | RTE-01 | unit | `cargo test --lib bgp::update` | ❌ W0 | ⬜ pending |
| 02-01-02 | 01 | 1 | RTE-02,RTE-03 | unit | `cargo test --lib bgp::update::tests::discretionary_attrs bgp::update::tests::optional_attrs` | ❌ W0 | ⬜ pending |
| 02-01-03 | 01 | 1 | RTE-04 | unit | `cargo test --lib bgp::update::tests::rfc7606` | ❌ W0 | ⬜ pending |
| 02-01-04 | 01 | 1 | RTE-09 | unit | `cargo test --lib bgp::update::tests::community` | ❌ W0 | ⬜ pending |
| 02-01-05 | 01 | 1 | TST-03 | unit | `cargo test --lib bgp::update::tests::truncated bgp::update::tests::zero_len` | ❌ W0 | ⬜ pending |
| 02-02-01 | 02 | 2 | RTE-05 | unit | `cargo test --lib rib::` | ❌ W0 | ⬜ pending |
| 02-03-01 | 03 | 3 | RTE-06,RTE-07 | unit | `cargo test --lib decision::` | ❌ W0 | ⬜ pending |
| 02-03-02 | 03 | 3 | TST-02 | unit | `cargo test --lib decision::tests` | ❌ W0 | ⬜ pending |
| 02-04-01 | 04 | 4 | RTE-08 | unit | `cargo test --lib rib::manager::tests::update_packing` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/bgp/update.rs` — UPDATE wire parser + RFC 7606 error handling (new file)
- [ ] `src/bgp/attributes.rs` — PathAttribute enum + typed structs (new file)
- [ ] `src/rib/mod.rs`, `src/rib/types.rs` — RIB type definitions (new module)
- [ ] `src/rib/adj_rib_in.rs` — Adj-RIB-In (new file)
- [ ] `src/rib/loc_rib.rs` — Loc-RIB (new file)
- [ ] `src/rib/adj_rib_out.rs` — Adj-RIB-Out (new file)
- [ ] `src/rib/manager.rs` — RibManager Tokio actor (new file)
- [ ] `src/decision/mod.rs`, `src/decision/select.rs` — 9-step comparator (new module)
- [ ] Add `iptrie = "0.11"` and `ipnetwork = "0.20"` to Cargo.toml

---

## Manual-Only Verifications

*All phase behaviors have automated verification.*

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 5s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
