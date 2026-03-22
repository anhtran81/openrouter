---
phase: 13
slug: tcp-md5-authentication
status: draft
nyquist_compliant: true
wave_0_complete: false
created: 2026-03-20
---

# Phase 13 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | cargo test (Rust built-in) + bash containerlab scripts |
| **Config file** | Cargo.toml |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo test && sudo bash labs/run-tests-auth.sh` |
| **Estimated runtime** | ~30 seconds (cargo test) + ~120 seconds (containerlab) |

---

## Sampling Rate

- **After every task commit:** Run `cargo test --lib`
- **After every plan wave:** Run `cargo test`
- **Before `/gsd:verify-work`:** Full suite must be green + containerlab auth tests green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|-----------|-------------------|-------------|--------|
| 13-01-01 | 01 | 1 | AUTH-01 | unit | `cargo test peer_password` | No W0 | pending |
| 13-01-01 | 01 | 1 | AUTH-01 | unit | `cargo test password_validation` | No W0 | pending |
| 13-01-01 | 01 | 1 | AUTH-02 | unit | `cargo test tcp_md5sig_struct_size` | No W0 | pending |
| 13-01-01 | 01 | 1 | AUTH-02, AUTH-03 | unit (ignored) | `cargo test tcp_md5 -- --include-ignored` | No W0 | pending |
| 13-01-02 | 01 | 1 | AUTH-02, AUTH-03 | build | `cargo build` | N/A | pending |
| 13-02-01 | 02 | 2 | AUTH-04 | containerlab | `sudo bash labs/run-tests-auth.sh` (AUTH-04a through AUTH-04f) | No W0 | pending |

*Status: pending / green / red / flaky*

---

## Wave 0 Requirements

- [ ] `src/tcp_md5.rs` — TCP-MD5 module with unit tests for struct layout, loopback setsockopt, and listener-with-key
- [ ] `labs/topology-auth.clab.yml` — Separate topology with auth-configured peers + frr-badauth
- [ ] `labs/frr-auth/frr.conf` — FRR config with `neighbor X password Y`
- [ ] `labs/bird-auth/bird.conf` — BIRD config with `password "Y"`
- [ ] `labs/frr-badauth/frr.conf` — FRR config with WRONG password for negative test
- [ ] `labs/run-tests-auth.sh` — Auth-specific integration test script (AUTH-04a through AUTH-04f)
- [ ] `socket2` version 0.6 added to `Cargo.toml` dependencies

*No `tests/md5_session.rs` integration test needed — kernel setsockopt is exercised by `#[ignore]` unit tests run with `--include-ignored`, and full auth validation is done via Containerlab.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| FRR peer with `neighbor X password Y` establishes session | AUTH-04 | Requires Containerlab VM with FRR | Deploy auth topology, run `labs/run-tests-auth.sh`, check AUTH-04a |
| BIRD peer with `password "Y"` establishes session | AUTH-04 | Requires Containerlab VM with BIRD | Deploy auth topology, run `labs/run-tests-auth.sh`, check AUTH-04b |
| Wrong password rejected at TCP level | AUTH-04 | Requires mismatched config in Containerlab | Deploy auth topology, run `labs/run-tests-auth.sh`, check AUTH-04f (frr-badauth must NOT reach Established) |

---

## Validation Sign-Off

- [x] All tasks have `<automated>` verify or Wave 0 dependencies
- [x] Sampling continuity: no 3 consecutive tasks without automated verify
- [x] Wave 0 covers all MISSING references
- [x] No watch-mode flags
- [x] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
