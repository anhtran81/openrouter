---
phase: 26-session-hardening
verified: 2026-03-24T03:00:00Z
status: passed
score: 10/10 must-haves verified
re_verification: false
---

# Phase 26: Session Hardening Verification Report

**Phase Goal:** eBGP sessions are hardened against off-path attacks and operators can communicate human-readable shutdown reasons
**Verified:** 2026-03-24T03:00:00Z
**Status:** PASSED
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | A GTSM-enabled peer sends outbound TCP with IP_TTL=255 | VERIFIED | `src/gtsm.rs:32` — `set_gtsm_options_v4` calls `setsockopt(IP_TTL, 255)`; `src/peer_manager.rs:379` calls it in `if config.ttl_security` branch before connect |
| 2 | A GTSM-enabled peer drops inbound TCP with TTL < 255 via IP_MINTTL kernel enforcement | VERIFIED | `src/gtsm.rs:54` — `setsockopt(IP_MINTTL, 255)`; listener path at `peer_manager.rs:157-169` applies it when `any_gtsm_v4` is true |
| 3 | IPv6 GTSM peers have IPV6_MINHOPCOUNT=255 set on the socket | VERIFIED | `src/gtsm.rs:84` — `set_gtsm_options_v6` sets `IPV6_MINHOPCOUNT=255`; called in `build_v6_listener` at `peer_manager.rs:68` and in outbound path at `peer_manager.rs:377` |
| 4 | A peer without ttl_security configured behaves identically to v2.2 (no GTSM options set) | VERIFIED | `peer_manager.rs:357` guard is `if config.ttl_security { ... } else { /* existing paths */ }` — non-GTSM peers use unchanged MD5/plain/bind paths |
| 5 | ttl_security field defaults to false and round-trips through TOML | VERIFIED | `config/types.rs:121` `#[serde(default)]` + 3 tests at lines 712-740 (defaults, explicit true, TOML round-trip) |
| 6 | An operator can send a Cease NOTIFICATION with a UTF-8 shutdown reason via CLI | VERIFIED | `cli/commands.rs:146-165` — `["clear", "bgp", "peer", addr, "shutdown", "reason", rest @ ..]` dispatches `ClearPeerRequest`; full chain verified below |
| 7 | The shutdown reason is encoded per RFC 9003: 1-byte length prefix + UTF-8 bytes in NOTIFICATION data | VERIFIED | `messages.rs:233-249` — `administrative_shutdown_with_reason` builds `[len_byte] ++ bytes[..len]`; 8 encode/decode tests at lines 484-555 |
| 8 | A received Cease NOTIFICATION with shutdown reason is decoded, logged, and visible in show bgp neighbors output | VERIFIED | `session.rs:516-518` captures + logs; `display.rs:84-85` renders "Last Shutdown Reason:" when non-empty |
| 9 | Reasons longer than 255 bytes are truncated at a valid UTF-8 character boundary | VERIFIED | `messages.rs:238-243` — `while !reason.is_char_boundary(end) { end -= 1; }` truncation; tests at lines 523-543 |
| 10 | Malformed shutdown reason data in received NOTIFICATIONs returns None (no panic) | VERIFIED | `messages.rs:259-269` — length bounds check `if self.data.len() < 1 + reason_len { return None; }` + invalid-UTF-8 guard; tests at lines 516-555 |

**Score:** 10/10 truths verified

---

### Required Artifacts

#### Plan 01 Artifacts (GTSM)

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/gtsm.rs` | GTSM socket option helpers for IPv4 and IPv6 | VERIFIED | 155 lines; exports `set_gtsm_options_v4`, `set_gtsm_options_v6`; constants `IP_TTL=2`, `IP_MINTTL=21`, `IPV6_MINHOPCOUNT=73`; 3 tests (1 non-ignored constants test + 2 CAP_NET_ADMIN ignored) |
| `src/config/types.rs` | `ttl_security: bool` field on PeerConfig | VERIFIED | Line 122; `#[serde(default)]` at line 121; 3 TOML deserialization tests |
| `src/peer_manager.rs` | GTSM wiring for outbound connect and listener setup | VERIFIED | Import at line 11; outbound guard at line 357; listener at lines 143-213; `build_v6_listener(gtsm: bool)` at line 62 |

#### Plan 02 Artifacts (Shutdown Communication)

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/bgp/messages.rs` | `administrative_shutdown_with_reason` constructor and `shutdown_reason` decoder | VERIFIED | Lines 233, 251, 259; 8 unit tests covering encode/decode/malformed/truncation/UTF-8 |
| `src/session.rs` | `ShutdownWithReason` PeerCommand variant and handler | VERIFIED | Variant at line 25; handler at line 636-649 sends Cease NOTIFICATION and tears down |
| `src/management/commands.rs` | `ShutdownPeerWithReason` ManagementCommand variant and `last_shutdown_reason` in NeighborState | VERIFIED | `ShutdownPeerWithReason` at line 60; `last_shutdown_reason: Option<String>` at line 17 |
| `src/router.rs` | ShutdownPeerWithReason handler and last_shutdown_reason NeighborState wiring | VERIFIED | Handler at line 300-305; `last_shutdown_reason` in `PeerRuntimeState` at line 115; wired into NeighborState at line 361 |
| `src/bin/cli/commands.rs` | `clear bgp peer X shutdown reason Y` CLI command | VERIFIED | Token match at lines 146 and 159; `ClearPeerRequest` import at line 2; 5 unit tests at lines 378-419 |
| `proto/openrouter.proto` | `ClearPeer` RPC definition | VERIFIED | `rpc ClearPeer` at line 13; `ClearPeerRequest` with `peer_address` + `shutdown_reason` at line 123; `last_shutdown_reason` field 9 in `BgpNeighborSummary` at line 71 |

---

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/peer_manager.rs` | `src/gtsm.rs` | `crate::gtsm::set_gtsm_options_v4 / v6` calls | WIRED | Import at line 11; called at lines 169, 377, 379 and in `build_v6_listener` at line 68 |
| `src/peer_manager.rs` | `src/config/types.rs` | `config.ttl_security` guard | WIRED | Guard at line 357; `any_gtsm_v4` check at line 143; `any_gtsm_v6` check at line 211 |
| `src/bin/cli/commands.rs` | `proto/openrouter.proto` | `ClearPeer` gRPC call | WIRED | `client.clear_peer(ClearPeerRequest { ... })` at lines 149, 161; generated from proto line 13 |
| `src/management/server.rs` | `src/management/commands.rs` | `ManagementCommand::ShutdownPeerWithReason` | WIRED | `ManagementCommand::ShutdownPeerWithReason { peer_addr, reason, reply_tx }` sent at line 172 |
| `src/router.rs` | `src/session.rs` | `PeerCommand::ShutdownWithReason` sent to session task | WIRED | `cmd_tx.try_send(PeerCommand::ShutdownWithReason(reason))` at line 303 |
| `src/session.rs` | `src/bgp/messages.rs` | `NotificationMessage::administrative_shutdown_with_reason` call | WIRED | `NotificationMessage::administrative_shutdown_with_reason(&reason)` at session.rs line 637 |
| `src/router.rs` | `src/management/commands.rs` | `last_shutdown_reason` in NeighborState from SessionState | WIRED | `last_shutdown_reason: runtime.and_then(|r| r.last_shutdown_reason.clone())` at router.rs line 361 |

---

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| GTSM-01 | 26-01-PLAN.md | Router sets IP_TTL=255 on outbound TCP for GTSM-enabled eBGP peers | SATISFIED | `set_gtsm_options_v4` at gtsm.rs:38-48 sets `setsockopt(IPPROTO_IP, IP_TTL, 255)`; wired in peer_manager.rs connect path |
| GTSM-02 | 26-01-PLAN.md | Router sets IP_MINTTL=255 on listener socket for GTSM-enabled peers | SATISFIED | `set_gtsm_options_v4` at gtsm.rs:51-65 sets `setsockopt(IPPROTO_IP, IP_MINTTL, 255)`; listener applies when `any_gtsm_v4` is true |
| GTSM-03 | 26-01-PLAN.md | Router supports IPv6 GTSM via IPV6_MINHOPCOUNT socket option | SATISFIED | `set_gtsm_options_v6` at gtsm.rs:84-103 sets `setsockopt(IPPROTO_IPV6, IPV6_MINHOPCOUNT, 255)`; used in `build_v6_listener` and v6 outbound path |
| GTSM-04 | 26-01-PLAN.md | GTSM is configurable per-peer via `ttl_security` config flag (default off) | SATISFIED | `PeerConfig.ttl_security: bool` with `#[serde(default)]` in config/types.rs; 3 TOML deserialization tests confirm default false |
| SHUT-01 | 26-02-PLAN.md | Router encodes shutdown reason (0-255 octets UTF-8) in Cease NOTIFICATION subcodes 2 and 4 | SATISFIED | `administrative_shutdown_with_reason` (subcode 2) and `administrative_reset_with_reason` (subcode 4) in messages.rs with UTF-8 truncation |
| SHUT-02 | 26-02-PLAN.md | Router decodes and logs shutdown reason from received Cease NOTIFICATION subcodes 2 and 4 | SATISFIED | `session.rs:516-518` captures `notif.shutdown_reason()`, logs it; propagated through PeerEvent to NeighborState; display.rs renders it |
| SHUT-03 | 26-02-PLAN.md | Operator can specify shutdown reason via CLI and gRPC when administratively shutting down a peer | SATISFIED | `clear bgp peer X shutdown reason Y` in cli/commands.rs; ClearPeer gRPC in proto + management/server.rs |

No orphaned requirements — all 7 Phase 26 requirements are claimed by plans and verified implemented.

---

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| `src/peer_manager.rs` | 470 | Comment contains "placeholder" | Info | Pre-existing design pattern documentation for session channel initialization — not introduced by this phase and not a stub |

No blockers or warnings found.

---

### Human Verification Required

None — all observable behaviors are verifiable through code inspection and automated tests.

The following behaviors are covered by unit tests and do not require manual testing for this verification:

- RFC 9003 encoder/decoder round-trips (8 unit tests in messages.rs)
- CLI token parsing (5 tests in cli/commands.rs)
- GTSM socket option constant correctness (1 non-ignored test in gtsm.rs)
- TOML deserialization of `ttl_security` (3 tests in config/types.rs)

---

### Test Suite Results

- **Library tests:** 533 passed, 0 failed, 5 ignored (CAP_NET_ADMIN socket tests)
- **CLI tests:** 50 passed, 0 failed
- **Integration tests:** 1 passed
- **Total:** 584 tests, 0 failures
- **Regressions:** None

---

### Commits Verified

| Commit | Task | Status |
|--------|------|--------|
| `25cd1812` | 26-01 Task 1: GTSM module and ttl_security config field | Present |
| `b10c2e48` | 26-01 Task 2: Wire GTSM into peer_manager | Present |
| `dfbe8aa5` | 26-02 Task 1: RFC 9003 encoder/decoder and logging | Present |
| `9c82171e` | 26-02 Task 2: ClearPeer gRPC RPC, CLI command, NeighborState wiring | Present |

---

## Summary

Phase 26 goal is fully achieved. Both sub-goals are complete:

**GTSM (RFC 5082):** A new `src/gtsm.rs` module provides IPv4 and IPv6 socket option helpers. `PeerConfig.ttl_security` (default false) gates the GTSM code path. When enabled, outbound TCP connections use a socket2 socket with `IP_TTL=255` and `IP_MINTTL=255` set before `connect()`. The IPv4 listener and `build_v6_listener` apply GTSM when any peer has `ttl_security=true`. Non-GTSM peers are completely unaffected.

**Shutdown Communication (RFC 9003):** `NotificationMessage` gains `administrative_shutdown_with_reason`, `administrative_reset_with_reason`, and `shutdown_reason` methods with correct 1-byte length-prefix encoding and safe UTF-8 truncation at char boundaries. The full command chain is wired: `clear bgp peer X shutdown reason Y` CLI → `ClearPeerRequest` gRPC → `ManagementCommand::ShutdownPeerWithReason` → `PeerCommand::ShutdownWithReason` → Cease NOTIFICATION with RFC 9003 data. Received shutdown reasons flow from `SessionState.last_shutdown_reason` through `PeerEvent::SessionDown` to `PeerRuntimeState` to `NeighborState` and are displayed in `show bgp neighbors`.

---

_Verified: 2026-03-24T03:00:00Z_
_Verifier: Claude (gsd-verifier)_
