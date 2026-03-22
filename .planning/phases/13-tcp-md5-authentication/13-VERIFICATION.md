---
phase: 13-tcp-md5-authentication
verified: 2026-03-21T01:00:00Z
status: passed
score: 8/8 must-haves verified
re_verification: false
---

# Phase 13: TCP-MD5 Authentication Verification Report

**Phase Goal:** BGP sessions can be authenticated with TCP-MD5, making OpenRouter usable for ISP peering topologies that require session authentication
**Verified:** 2026-03-21
**Status:** PASSED
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths (from ROADMAP success_criteria)

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | A peer config with a `password` field causes outgoing TCP to carry TCP-MD5 signatures before BGP OPEN | VERIFIED | `src/peer_manager.rs:243` — `match (config.password.as_deref(), local_address)` dispatches to `connect_with_md5` when `Some(pw)`, which calls `set_tcp_md5sig` before `connect()` |
| 2 | The listener socket applies TCP-MD5 validation before accepting connections, rejecting unauthenticated TCP handshakes from configured peers | VERIFIED | `src/peer_manager.rs:103-133` — `build_listener_with_md5` called when `!auth_peers.is_empty()`, sets per-peer keys before `listen()` |
| 3 | An FRR peer configured with `neighbor X password Y` establishes and holds a BGP session with OpenRouter | VERIFIED (human-confirmed) | `labs/frr-auth/frr.conf` has `neighbor 10.0.1.2 password secretpassword`; `labs/openrouter-auth.toml` has matching `password = "secretpassword"`; Plan 02 SUMMARY documents human checkpoint confirmed AUTH-04a passed |
| 4 | A BIRD peer configured with `password "Y"` establishes and holds a BGP session with OpenRouter | VERIFIED (human-confirmed) | `labs/bird-auth/bird.conf` has `password "secretpassword"`; Plan 02 SUMMARY documents human checkpoint confirmed AUTH-04b passed |

**Score:** 4/4 success-criteria truths verified

### Must-Have Truths (from PLAN frontmatter — Plan 01 + Plan 02)

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | A peer config with a password field causes outgoing TCP to carry TCP-MD5 signatures before BGP OPEN | VERIFIED | Dispatch at `peer_manager.rs:243-247` confirmed |
| 2 | The listener socket applies TCP-MD5 validation before accepting connections | VERIFIED | Conditional listener at `peer_manager.rs:109-132` confirmed |
| 3 | Peers without a password field continue using plain TCP unchanged | VERIFIED | `(None, Some(local_ip))` and `(None, None)` arms of match at `peer_manager.rs:249-265` use pre-existing tokio path; `cargo test` 312 pass / 0 fail confirms no regressions |
| 4 | Passwords longer than 80 bytes or empty strings are rejected at config load time | VERIFIED | `src/main.rs:38-48` — `pw.is_empty()` and `pw.as_bytes().len() > 80` checks with `anyhow::bail!`; tests `password_validation_rejects_empty` and `password_validation_rejects_oversized` both pass |
| 5 | FRR peer with matching password establishes and holds a BGP session | VERIFIED (human-confirmed) | AUTH-04a human checkpoint passed per Plan 02 SUMMARY |
| 6 | BIRD peer with matching password establishes and holds a BGP session | VERIFIED (human-confirmed) | AUTH-04b human checkpoint passed per Plan 02 SUMMARY |
| 7 | A peer with mismatched password fails to establish a TCP connection | VERIFIED (human-confirmed) | AUTH-04f: `frr-badauth` uses `wrongpassword` vs OpenRouter's `secretpassword`; Plan 02 SUMMARY confirms NOT Established |
| 8 | An unauthenticated peer alongside authenticated peers connects normally | VERIFIED (human-confirmed) | AUTH-04d: `frr-noauth` (no password) coexists in same topology; Plan 02 SUMMARY confirms Established |

**Score:** 8/8 must-have truths verified

---

## Required Artifacts

### Plan 01 Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/tcp_md5.rs` | TcpMd5Sig repr-C struct and helper functions | VERIFIED | 231 lines; exports `TcpMd5Sig`, `set_tcp_md5sig`, `connect_with_md5`, `build_listener_with_md5`; struct size test asserts `size_of::<TcpMd5Sig>() == 216` |
| `src/config/types.rs` | `password: Option<String>` on PeerConfig | VERIFIED | Line 61: `pub password: Option<String>` with `#[serde(default)]`; deserialization tests pass |
| `src/peer_manager.rs` | Conditional socket2 dispatch for listener and outgoing | VERIFIED | Lines 10, 103-133, 243-247 — import and both dispatch paths present and substantive |
| `Cargo.toml` | socket2 and libc dependencies | VERIFIED | Line 33: `socket2 = { version = "0.6", features = ["all"] }`; Line 34: `libc = "0.2"` |

### Plan 02 Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `labs/topology-auth.clab.yml` | Containerlab topology with auth+badauth peers | VERIFIED | 59 lines; includes `frr-badauth` node (4 occurrences); 4 peer nodes + openrouter |
| `labs/openrouter-auth.toml` | OpenRouter config with password fields on peers | VERIFIED | `password = "secretpassword"` appears 3 times (frr-auth, bird-auth, frr-badauth peers); frr-noauth has no password |
| `labs/frr-auth/frr.conf` | FRR config with `neighbor password secretpassword` | VERIFIED | Line 15: `neighbor 10.0.1.2 password secretpassword` |
| `labs/bird-auth/bird.conf` | BIRD config with `password "secretpassword"` | VERIFIED | Line 14: `password "secretpassword";` |
| `labs/frr-badauth/frr.conf` | FRR config with WRONG password for negative test | VERIFIED | Line 14: `neighbor 10.0.1.14 password wrongpassword` |
| `labs/run-tests-auth.sh` | Integration test script with AUTH-04f | VERIFIED | 122 lines (exceeds 100-line minimum); contains `AUTH-04f` (4 occurrences); covers AUTH-04a through AUTH-04f |

---

## Key Link Verification

| From | To | Via | Status | Details |
|------|-----|-----|--------|---------|
| `src/peer_manager.rs` | `src/tcp_md5.rs` | `use crate::tcp_md5::{connect_with_md5, build_listener_with_md5}` | WIRED | Line 10 — import present; `connect_with_md5` called at line 247, `build_listener_with_md5` called at line 120 |
| `src/peer_manager.rs` | `src/config/types.rs` | `config.password.as_deref()` conditional dispatch | WIRED | Line 243: `match (config.password.as_deref(), local_address)` drives both TCP-MD5 and plain paths |
| `src/main.rs` | `src/config/types.rs` | Password validation at config load | WIRED | Lines 35-49: iterates `config.peers`, checks `pw.is_empty()` and `pw.as_bytes().len() > 80` with `anyhow::bail!` |
| `labs/openrouter-auth.toml` | `labs/frr-auth/frr.conf` | Matching password `secretpassword` for FRR peer | WIRED | Both files contain `secretpassword`; openrouter uses `10.0.1.1`/`10.0.1.2` matching FRR's `neighbor 10.0.1.2` |
| `labs/openrouter-auth.toml` | `labs/bird-auth/bird.conf` | Matching password `secretpassword` for BIRD peer | WIRED | Both files contain `secretpassword`; openrouter uses `10.0.1.5`/`10.0.1.6` matching BIRD's `neighbor 10.0.1.6` |
| `labs/openrouter-auth.toml` | `labs/frr-badauth/frr.conf` | MISMATCHED password — OpenRouter has `secretpassword`, frr-badauth has `wrongpassword` | WIRED | openrouter-auth.toml line 43: `password = "secretpassword"`; frr-badauth/frr.conf line 14: `password wrongpassword` — mismatch confirmed |

---

## Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| AUTH-01 | 13-01-PLAN.md | Per-peer TCP-MD5 password configurable in TOML config | SATISFIED | `src/config/types.rs:61` — `pub password: Option<String>` with `#[serde(default)]`; TOML deserialization tests pass |
| AUTH-02 | 13-01-PLAN.md | Outgoing BGP sessions apply TCP-MD5 signature option before connect() | SATISFIED | `src/peer_manager.rs:244-247` — `connect_with_md5` called when `password.is_some()`; `src/tcp_md5.rs:115` calls `set_tcp_md5sig` before `tokio_socket.connect()` |
| AUTH-03 | 13-01-PLAN.md | Incoming BGP sessions validate TCP-MD5 on listener socket before accept() | SATISFIED | `src/peer_manager.rs:120` — `build_listener_with_md5` called with per-peer keys; `src/tcp_md5.rs:147` calls `set_tcp_md5sig` per peer before `socket.listen(128)` |
| AUTH-04 | 13-02-PLAN.md | TCP-MD5 authentication verified with FRR and BIRD peers in Containerlab | SATISFIED (human-confirmed) | Plan 02 SUMMARY documents human checkpoint: all 6 AUTH-04 tests passed; frr-badauth NOT Established; FRR and BIRD auth sessions held routes correctly |

**Orphaned requirements check:** No requirements mapped to Phase 13 in REQUIREMENTS.md traceability table beyond AUTH-01 through AUTH-04. All 4 requirements are claimed and satisfied. No orphans.

---

## Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| `src/peer_manager.rs` | 304-311 | `placeholder_tx` channel | INFO | Pre-existing async coordination pattern (real cmd_tx sent via SessionCmdTxUpdated before first use); not a Phase 13 artifact; not a stub |

No blockers or warnings found in Phase 13 modified files.

---

## Human Verification Required

### 1. Containerlab TCP-MD5 Session Tests (AUTH-04a through AUTH-04f)

**Test:** Deploy `labs/topology-auth.clab.yml`, wait for convergence, run `sudo bash labs/run-tests-auth.sh`
**Expected:** 6/6 AUTH-04 tests pass — frr-auth Established, bird-auth Established, routes exchanged across auth sessions, frr-noauth Established, cross-auth routes visible, frr-badauth NOT Established
**Why human:** Requires containerlab + Docker environment, root privileges for TCP_MD5SIG setsockopt, and live BGP session establishment between real FRR/BIRD images
**Prior evidence:** Plan 02 SUMMARY documents human checkpoint was completed and approved; all 6 AUTH-04 tests reported passing on first run

*Note: The human checkpoint for AUTH-04 was a blocking gate in Plan 02 and was marked as completed and approved in the SUMMARY. The lab scripts and topology are substantive and correctly wired. This is documented as human-needed only because automated verification cannot re-run Containerlab.*

---

## Build and Test Evidence

- `cargo build` — clean (18 warnings, 0 errors; warnings are pre-existing, unrelated to Phase 13)
- `cargo test` — 312 passed, 0 failed, 3 ignored (3 ignored tests are the `#[ignore]` TCP-MD5 kernel tests that require `CAP_NET_ADMIN`)
- `cargo test tcp_md5` — `tcp_md5sig_struct_size` passes (struct is exactly 216 bytes); 3 kernel tests correctly `ignored`
- `cargo test peer_password` — `peer_password_field_deserializes` and `peer_password_absent_is_none` both pass
- `cargo test password_validation` — `password_validation_rejects_empty`, `password_validation_rejects_oversized`, `password_validation_accepts_max_length` all pass
- Commit verification — `d88e6a6`, `9b7639a`, `b2a4ca9` all exist in git log with expected content

---

## Gaps Summary

No gaps. All must-haves verified. Phase goal achieved.

The implementation is complete and substantive:
- `src/tcp_md5.rs` is a full 231-line implementation with `#[repr(C)]` struct matching kernel ABI, real `libc::setsockopt` call, and two production functions (`connect_with_md5`, `build_listener_with_md5`)
- `src/peer_manager.rs` conditionally dispatches based on `password.is_some()` for both the listener and every outgoing connect attempt — the dispatch is real, not a stub
- Lab topology and test script cover all four required scenarios: FRR-auth, BIRD-auth, mixed-auth coexistence, and negative mismatched-password rejection
- All 4 AUTH requirements are satisfied with evidence; zero orphaned requirements

---

_Verified: 2026-03-21_
_Verifier: Claude (gsd-verifier)_
