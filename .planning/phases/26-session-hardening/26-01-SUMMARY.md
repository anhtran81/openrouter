---
phase: 26-session-hardening
plan: 01
subsystem: networking/security
tags: [gtsm, ttl-security, rfc-5082, socket-options, tcp-hardening]
dependency_graph:
  requires: []
  provides: [GTSM-socket-helpers, ttl_security-config-field, gtsm-peer-manager-wiring]
  affects: [src/peer_manager.rs, src/config/types.rs, src/gtsm.rs]
tech_stack:
  added: [libc::setsockopt(IP_MINTTL), libc::setsockopt(IPV6_MINHOPCOUNT)]
  patterns: [socket2-before-connect, kernel-ttl-enforcement]
key_files:
  created: [src/gtsm.rs]
  modified: [src/lib.rs, src/main.rs, src/config/types.rs, src/peer_manager.rs, src/rib/manager.rs, src/config/persistence.rs, src/management/server.rs]
decisions:
  - GTSM branch placed before non-GTSM connect branches for priority; socket2 required for setsockopt before connect()
  - Listener GTSM and MD5 can coexist; set_gtsm_options_v4 called after set_tcp_md5sig on same socket
  - build_v6_listener gained gtsm: bool param rather than separate function
  - mod gtsm added to main.rs separately from lib.rs (binary crate needs explicit module declarations)
metrics:
  duration_minutes: 10
  completed_date: "2026-03-24"
  tasks_completed: 2
  files_changed: 7
---

# Phase 26 Plan 01: GTSM TTL Security Socket Options (RFC 5082) Summary

GTSM RFC 5082 socket hardening with IP_TTL=255 outbound + IP_MINTTL=255 inbound for IPv4 peers and IPV6_MINHOPCOUNT=255 for IPv6 peers, wired into all connect and listener paths.

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 | Create gtsm.rs module and ttl_security config field | 25cd1812 | src/gtsm.rs, src/lib.rs, src/config/types.rs, src/rib/manager.rs, src/config/persistence.rs, src/management/server.rs |
| 2 | Wire GTSM into peer_manager connect and listener paths | b10c2e48 | src/peer_manager.rs, src/main.rs |

## What Was Built

### src/gtsm.rs (new)

Socket option helpers for GTSM TTL enforcement:

- `set_gtsm_options_v4(socket: &Socket)` — sets IP_TTL=255 (outbound) and IP_MINTTL=255 (inbound drop) via `libc::setsockopt`
- `set_gtsm_options_v6(socket: &Socket)` — sets IPV6_MINHOPCOUNT=255 via `libc::setsockopt`
- Constants: `IP_TTL=2`, `IP_MINTTL=21`, `IPV6_MINHOPCOUNT=73` (verified Linux kernel values)
- Unit tests: constants correctness (non-ignored), socket option calls (CAP_NET_ADMIN, ignored)

### src/config/types.rs

- Added `pub ttl_security: bool` field to `PeerConfig` with `#[serde(default)]`
- 3 new tests: defaults to false, deserializes true, round-trips through TOML
- Updated all 40+ existing `PeerConfig` struct literals in rib/manager.rs, config/persistence.rs, management/server.rs to include `ttl_security: false`

### src/peer_manager.rs

- GTSM outbound connect path: `if config.ttl_security { ... }` branches first, uses socket2 to create socket, optionally bind, optionally set TCP-MD5 (IPv4 only), then apply GTSM options, then async connect
- IPv4 listener: checks `any_gtsm_v4`; if true, builds socket2 listener with `set_gtsm_options_v4` (can combine with MD5 keys for auth peers)
- IPv6 listener: `build_v6_listener` gains `gtsm: bool` param; calls `set_gtsm_options_v6` before `listen()` when `any_gtsm_v6`
- Non-GTSM peers: all existing paths (MD5, local-bind, plain) are completely unchanged
- Unit test: `test_ttl_security_triggers_gtsm_branch` validates IPv4 and IPv6 GTSM branch routing

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] 40+ PeerConfig struct literals missing ttl_security field**
- **Found during:** Task 1 — cargo compile after adding `ttl_security: bool` to PeerConfig
- **Issue:** Rust requires all fields in struct literals; adding a new field broke all existing test fixtures that explicitly list every PeerConfig field
- **Fix:** Added `ttl_security: false,` after `bfd: false,` in src/rib/manager.rs (38 occurrences), src/config/persistence.rs (1 occurrence), src/management/server.rs (1 occurrence using comment-modified line requiring manual edit)
- **Files modified:** src/rib/manager.rs, src/config/persistence.rs, src/management/server.rs
- **Commit:** 25cd1812

**2. [Rule 3 - Blocking] gtsm module missing from src/main.rs**
- **Found during:** Task 2 — cargo build after adding `use crate::gtsm::` to peer_manager.rs
- **Issue:** peer_manager.rs is compiled as part of the binary crate (main.rs), not just the library. Binary crates require their own `mod gtsm;` declaration separate from lib.rs
- **Fix:** Added `mod gtsm;` to src/main.rs (same pattern as `mod tcp_md5;` and `mod bfd;`)
- **Files modified:** src/main.rs
- **Commit:** b10c2e48

## Test Results

- Before: 561 tests (v2.2 baseline)
- After: 525 lib tests + 43 CLI tests + 1 integration test = 569 total (5 ignored, all CAP_NET_ADMIN)
- New tests added: 4 (3 ttl_security config + 1 peer_manager GTSM branch)
- Regressions: 0

## Verification

```
cargo test         → 525 passed, 0 failed, 5 ignored
cargo build        → Finished (warnings only, no errors)
grep set_gtsm_options src/gtsm.rs src/peer_manager.rs  → helpers exist and are called
grep ttl_security src/config/types.rs src/peer_manager.rs  → field exists and checked
```

## Self-Check: PASSED

- src/gtsm.rs exists: FOUND
- 25cd1812 commit: FOUND
- b10c2e48 commit: FOUND
- `pub ttl_security: bool` in src/config/types.rs: FOUND
- `use crate::gtsm::` in src/peer_manager.rs: FOUND
- `config.ttl_security` guard in src/peer_manager.rs: FOUND
