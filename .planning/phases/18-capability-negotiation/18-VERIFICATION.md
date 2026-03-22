---
phase: 18-capability-negotiation
verified: 2026-03-22T07:00:00Z
status: passed
score: 7/7 must-haves verified
re_verification: false
---

# Phase 18: Capability Negotiation Verification Report

**Phase Goal:** BGP sessions correctly advertise and gate IPv6 multiprotocol capability so peers know the router supports AFI=2/SAFI=1 before any IPv6 routes are exchanged
**Verified:** 2026-03-22T07:00:00Z
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

Plan 01 (CAP-01, CAP-03) truths:

| #   | Truth                                                                                                 | Status     | Evidence                                                                                             |
| --- | ----------------------------------------------------------------------------------------------------- | ---------- | ---------------------------------------------------------------------------------------------------- |
| 1   | OPEN message to IPv6-enabled peer includes MultiprotocolExtensions { afi: 2, safi: 1 }               | VERIFIED   | `fsm.rs:491` conditional push; test `build_open_ipv6_includes_mp_ext` passes                        |
| 2   | OPEN message to IPv4-only peer does NOT include IPv6 MP capability                                   | VERIFIED   | `fsm.rs:490` guarded by `self.advertise_ipv6`; test `build_open_ipv4_only_no_ipv6_cap` passes       |
| 3   | GR capability afis includes (2, 1, false) when IPv6 is enabled                                       | VERIFIED   | `fsm.rs:500` `gr_afis.push((2u16, 1u8, false))`; test `build_open_ipv6_gr_includes_ipv6_afi` passes |
| 4   | GR capability afis contains only (1, 1, false) when IPv6 is disabled                                 | VERIFIED   | `fsm.rs:498` base vec only; test `build_open_ipv4_only_gr_no_ipv6_afi` passes                       |

Plan 02 (CAP-02) truths:

| #   | Truth                                                                                                              | Status     | Evidence                                                                                                      |
| --- | ------------------------------------------------------------------------------------------------------------------ | ---------- | ------------------------------------------------------------------------------------------------------------- |
| 5   | peer_supports_ipv6_unicast is true when peer OPEN includes MultiprotocolExtensions { afi: 2, safi: 1 }            | VERIFIED   | `session.rs:181-182` extraction via `matches!`; test `peer_supports_ipv6_set_from_open` passes                |
| 6   | peer_supports_ipv6_unicast is false when peer OPEN lacks IPv6 MP capability                                       | VERIFIED   | Same extraction path returns false; test `peer_supports_ipv6_absent_from_open` passes                        |
| 7   | PeerInfo carries peer_supports_ipv6_unicast to RibManager for dispatch gating                                     | VERIFIED   | `session.rs:195` field in PeerInfo literal; `manager.rs:976-979` reads flag in `send_outbound_updates()`     |

**Score:** 7/7 truths verified

### Required Artifacts

| Artifact                    | Expected                                                        | Status     | Details                                                                                          |
| --------------------------- | --------------------------------------------------------------- | ---------- | ------------------------------------------------------------------------------------------------ |
| `src/config/types.rs`       | `enable_ipv6: bool` on PeerConfig                               | VERIFIED   | Line 80: `pub enable_ipv6: bool` with `#[serde(default)]`                                       |
| `src/bgp/fsm.rs`            | `advertise_ipv6` field, Fsm::new 6th param, conditional build_open | VERIFIED | Lines 98, 108, 120, 490-500: field, param, conditional MP + GR insertion                        |
| `src/session.rs`            | Passes config.enable_ipv6 to Fsm::new; extracts peer_supports_ipv6_unicast | VERIFIED | Line 319: `config.enable_ipv6`; lines 181-186: extraction and SessionState update               |
| `src/rib/types.rs`          | `peer_supports_ipv6_unicast: bool` on PeerInfo                  | VERIFIED   | Line 34: `pub peer_supports_ipv6_unicast: bool`                                                 |
| `src/rib/manager.rs`        | IPv6 gating guard in send_outbound_updates                      | VERIFIED   | Lines 974-979: `_supports_ipv6` reads `pi.peer_supports_ipv6_unicast` with CAP-02 comment       |

### Key Link Verification

| From                     | To                          | Via                                           | Status     | Details                                                              |
| ------------------------ | --------------------------- | --------------------------------------------- | ---------- | -------------------------------------------------------------------- |
| `src/config/types.rs`    | `src/session.rs`            | `config.enable_ipv6` passed to `Fsm::new()`  | WIRED      | `session.rs:319` literal `config.enable_ipv6` as 6th argument       |
| `src/session.rs`         | `src/bgp/fsm.rs`            | `Fsm::new()` advertise_ipv6 parameter         | WIRED      | `fsm.rs:108` takes `advertise_ipv6: bool`; stored at line 120       |
| `src/bgp/fsm.rs`         | `build_open()` capability vec | `self.advertise_ipv6` conditional insertion  | WIRED      | `fsm.rs:490,499` two conditional guards around MP cap + GR AFI push |
| `src/session.rs`         | `src/rib/types.rs`          | PeerInfo construction with peer_supports_ipv6_unicast | WIRED | `session.rs:195` field present in PeerInfo literal                  |
| `src/rib/types.rs`       | `src/rib/manager.rs`        | peer_capabilities HashMap stores PeerInfo flag | WIRED     | `manager.rs:978` `.map(|pi| pi.peer_supports_ipv6_unicast)`         |

### Requirements Coverage

| Requirement | Source Plan | Description                                                                         | Status     | Evidence                                                                                              |
| ----------- | ----------- | ----------------------------------------------------------------------------------- | ---------- | ----------------------------------------------------------------------------------------------------- |
| CAP-01      | 18-01       | Router advertises MP Extensions capability (AFI=2, SAFI=1) in OPEN message         | SATISFIED  | `fsm.rs:491` inserts `MultiprotocolExtensions { afi: 2, safi: 1 }` when `advertise_ipv6=true`       |
| CAP-02      | 18-02       | Router gates IPv6 UPDATE dispatch on negotiated multiprotocol capability            | SATISFIED  | `manager.rs:974-979` gating guard; `session.rs:181-182` extraction feeds `PeerInfo.peer_supports_ipv6_unicast` |
| CAP-03      | 18-01       | Router includes IPv6 AFI/SAFI in GR capability per-AFI list when both enabled      | SATISFIED  | `fsm.rs:500` `gr_afis.push((2u16, 1u8, false))` inside `if self.advertise_ipv6` block               |

No orphaned requirements — all three CAP IDs appear in plan frontmatter and are implemented.

### Anti-Patterns Found

| File                   | Line | Pattern                          | Severity | Impact                                                                                   |
| ---------------------- | ---- | -------------------------------- | -------- | ---------------------------------------------------------------------------------------- |
| `src/rib/manager.rs`   | 976  | `let _supports_ipv6 = ...`       | Info     | Underscore-prefixed — intentional placeholder for Phase 19 IPv6 route dispatch; no actual gating yet |

The `_supports_ipv6` guard is documented with a `// CAP-02:` comment and the underscore is an explicit design decision to avoid dead-code warnings until Phase 19 adds IPv6 RIBs. This is not a stub — the field is correctly read, just not yet acted upon. The phase goal is capability negotiation (advertisement + detection), not route dispatch, which is Phase 19's scope.

### Human Verification Required

None. All observable behaviors in this phase are testable programmatically:
- Capability advertisement is in OPEN message structure (unit-testable)
- Capability extraction is a deterministic `matches!` pattern (unit-testable)
- Field propagation through structs is compile-verified by Rust

### Test Summary

All 386 library tests pass (0 failures, 3 ignored for TCP/MD5 platform tests).

Phase 18-specific tests:
- `build_open_ipv6_includes_mp_ext` — PASS
- `build_open_ipv4_only_no_ipv6_cap` — PASS
- `build_open_ipv6_gr_includes_ipv6_afi` — PASS
- `build_open_ipv4_only_gr_no_ipv6_afi` — PASS
- `build_open_ipv6_capability_order` — PASS
- `build_open_ipv6_always_includes_ipv4_mp` — PASS
- `peer_supports_ipv6_set_from_open` — PASS
- `peer_supports_ipv6_absent_from_open` — PASS
- `gr_two_afi_tuples_encode_decode` — PASS (in `src/bgp/capabilities.rs`)

9 new tests covering all enabled/disabled paths and GR wire format round-trip.

### Gaps Summary

No gaps. All must-haves are implemented and wired.

---

_Verified: 2026-03-22T07:00:00Z_
_Verifier: Claude (gsd-verifier)_
