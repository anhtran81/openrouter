---
phase: 3
slug: policy-engine
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-19
---

# Phase 3 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in test (`cargo test`) |
| **Config file** | None — standard Rust test attributes |
| **Quick run command** | `cargo test --lib policy` |
| **Full suite command** | `cargo test --lib` |
| **Estimated runtime** | ~3 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib policy`
- **After every plan wave:** Run `cargo test --lib`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 3 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 03-01-01 | 01 | 1 | POL-01..05 | unit | `cargo test --lib config` | ❌ W0 | ⬜ pending |
| 03-01-02 | 01 | 1 | POL-01 | unit | `cargo test --lib policy::prefix_list` | ❌ W0 | ⬜ pending |
| 03-01-03 | 01 | 1 | POL-02..05 | unit | `cargo test --lib policy` | ❌ W0 | ⬜ pending |
| 03-02-01 | 02 | 2 | POL-03 | unit | `cargo test --lib rib::manager` | ❌ W0 | ⬜ pending |
| 03-02-02 | 02 | 2 | POL-03 | verify | `! grep -q "ebgp-requires-policy" labs/frr/frr.conf` | ✅ | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/policy/mod.rs` — module entry, apply_inbound/apply_outbound, PolicyDb
- [ ] `src/policy/prefix_list.rs` — entry_matches, evaluate_prefix_list
- [ ] `src/policy/route_map.rs` — evaluate_route_map, MatchClause, SetAction
- [ ] `src/config/types.rs` — PrefixListEntry, RouteMapEntry, PeerConfig policy fields
- [ ] `src/lib.rs` — add `pub mod policy;`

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
