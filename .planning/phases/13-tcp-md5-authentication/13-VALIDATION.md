---
phase: 13
slug: tcp-md5-authentication
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-03-20
---

# Phase 13 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo test` |
| **Estimated runtime** | ~30 seconds |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 13-01-01 | 01 | 1 | AUTH-01 | unit | `cargo test config::types::tests` | ❌ W0 | ⬜ pending |
| 13-01-02 | 01 | 1 | AUTH-02 | unit | `cargo test tcp_md5::tests` | ❌ W0 | ⬜ pending |
| 13-01-03 | 01 | 1 | AUTH-03 | unit | `cargo test tcp_md5::tests` | ❌ W0 | ⬜ pending |
| 13-02-01 | 02 | 2 | AUTH-02 | integration | `cargo test --test md5_session` | ❌ W0 | ⬜ pending |
| 13-02-02 | 02 | 2 | AUTH-03 | integration | `cargo test --test md5_session` | ❌ W0 | ⬜ pending |
| 13-03-01 | 03 | 3 | AUTH-04 | manual | Containerlab FRR+BIRD interop | N/A | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/tcp_md5.rs` — TCP-MD5 module with unit tests for struct layout and setsockopt
- [ ] `tests/md5_session.rs` — integration test stubs for authenticated session establishment

*Existing cargo test infrastructure covers framework needs.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR peer with `neighbor X password Y` establishes session | AUTH-04 | Requires Containerlab VM with FRR | Deploy auth topology, verify session UP in both sides' logs |
| BIRD peer with `password "Y"` establishes session | AUTH-04 | Requires Containerlab VM with BIRD | Deploy auth topology, verify session UP in both sides' logs |
| Wrong password rejected at TCP level | AUTH-02, AUTH-03 | Requires mismatched config | Configure wrong password on one side, verify TCP RST / timeout |

*If none: "All phase behaviors have automated verification."*

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
