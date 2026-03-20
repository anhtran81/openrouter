---
phase: 10
slug: attribute-completeness
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-20
---

# Phase 10 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib bgp::update --lib bgp::attributes` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~15 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib bgp::update --lib bgp::attributes`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 15 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 10-01-01 | 01 | 1 | ATTR-01 | unit | `cargo test unknown_optional_transitive_forwarded` | ❌ W0 | ⬜ pending |
| 10-01-02 | 01 | 1 | ATTR-08 | unit | `cargo test partial_bit_set_on_forwarded` | ❌ W0 | ⬜ pending |
| 10-02-01 | 02 | 1 | ATTR-02 | unit | `cargo test parse_extended_community` | ❌ W0 | ⬜ pending |
| 10-02-02 | 02 | 1 | ATTR-03 | unit | `cargo test encode_extended_community_round_trip` | ❌ W0 | ⬜ pending |
| 10-02-03 | 02 | 1 | ATTR-04 | unit | `cargo test parse_large_community` | ❌ W0 | ⬜ pending |
| 10-02-04 | 02 | 1 | ATTR-05 | unit | `cargo test encode_large_community_round_trip` | ❌ W0 | ⬜ pending |
| 10-03-01 | 03 | 1 | ATTR-06 | unit | `cargo test atomic_aggregate_readvertised` | ❌ W0 | ⬜ pending |
| 10-03-02 | 03 | 1 | ATTR-07 | unit | `cargo test aggregator_readvertised` | ❌ W0 | ⬜ pending |
| 10-04-01 | 04 | 2 | SESS-01 | unit | `cargo test as4_path_reconstruction` | ❌ W0 | ⬜ pending |
| 10-04-02 | 04 | 2 | SESS-02 | unit | `cargo test as4_aggregator_reconstruction` | ❌ W0 | ⬜ pending |
| 10-04-03 | 04 | 2 | SESS-03 | unit | `cargo test as4_stripped_for_4byte_peers` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Test stubs for Extended Community parse/encode round-trip
- [ ] Test stubs for Large Community parse/encode round-trip
- [ ] Test stubs for unknown optional-transitive forwarding with PARTIAL bit
- [ ] Test stubs for AS4_PATH reconstruction per RFC 6793 §4.2.3
- [ ] Test stubs for ATOMIC_AGGREGATE/AGGREGATOR pass-through

*Existing cargo test infrastructure covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR Extended Community pass-through | ATTR-02/03 | Requires Containerlab topology | Deploy lab, configure FRR with ext-community, verify re-advertisement |
| FRR Large Community pass-through | ATTR-04/05 | Requires Containerlab topology | Deploy lab, configure FRR with large-community, verify re-advertisement |
| AS4 2-byte peer interop | SESS-01/02/03 | Requires FRR with `no bgp capability as4` | Deploy lab with 2-byte-only peer, verify AS_PATH reconstruction |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 15s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
