---
phase: 27-route-leak-prevention
verified: 2026-03-24T04:00:00Z
status: human_needed
score: 14/15 must-haves verified
re_verification: false
human_verification:
  - test: "FRR neighbor role interop — configure OpenRouter as Provider and FRR peer as Customer with 'neighbor X role customer'; bring up BGP session"
    expected: "OPEN exchange completes with BgpRole capability code 9 in both directions; session stays Established; 'show bgp neighbors' on both sides shows negotiated role"
    why_human: "Requires live containerlab topology with FRR instance; cannot verify BGP OPEN wire exchange programmatically from source code alone"
  - test: "Role Mismatch session teardown — configure both peers with same role (e.g. Provider-Provider)"
    expected: "NOTIFICATION error code 2, subcode 11 is sent; session goes to Idle; 'show bgp neighbors' shows last error as Role Mismatch"
    why_human: "Requires live peer interaction to observe session state machine behavior; validate_open() returns error but actual NOTIFICATION dispatch depends on FSM state handling"
---

# Phase 27: Route Leak Prevention Verification Report

**Phase Goal:** BGP Roles capability is negotiated and the OTC attribute is enforced at ingress and egress to prevent route leaks
**Verified:** 2026-03-24
**Status:** human_needed (14/15 automated truths verified; 1 truth requires live FRR interop)
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | BgpRole capability (code 9) round-trips through encode/parse with all 5 role values | VERIFIED | `src/bgp/capabilities.rs` lines 377-432: 5-value round-trip test, Provider/Rs/RsClient/Customer/Peer; encode produces correct TLV; unknown value (5) silently skipped |
| 2 | OTC attribute (type 35) round-trips through parse_update/encode_update | VERIFIED | `src/bgp/update.rs` lines 1148-1202: parse test produces `PathAttribute::OnlyToCustomer(65001)`, encode test produces `[0xC0, 35, 4, ...]`, round-trip preserves ASN value |
| 3 | OTC type 35 does NOT fall through to Unknown passthrough path in parse_update | VERIFIED | `src/bgp/update.rs` line 458: `attr_type::OTC =>` arm at line 458 precedes `_ =>` fallthrough at line 465; comment explicitly documents this ordering constraint |
| 4 | Role Mismatch NOTIFICATION encodes as error code 2, subcode 11 | VERIFIED | `src/bgp/messages.rs` lines 233-234: `role_mismatch()` returns `{ error_code: 2, error_subcode: 11, data: vec![] }`; tests at lines 568-581 confirm both fields |
| 5 | PeerConfig accepts bgp_role and strict_mode fields from TOML | VERIFIED | `src/config/types.rs` lines 138-142: fields present; tests at lines 732-770 confirm TOML deserialization of "customer", "provider", "rs_client", and `strict_mode=true` |
| 6 | build_open() includes BgpRole capability when PeerConfig has bgp_role set | VERIFIED | `src/bgp/fsm.rs` line 537: `caps.push(Capability::BgpRole(role))`; test at line 1277 confirms BgpRole cap present in OPEN when configured; omitted when `None` |
| 7 | validate_open() rejects incompatible role pairs with Role Mismatch NOTIFICATION | VERIFIED | `src/bgp/fsm.rs` lines 570-584: `is_compatible_role_pair()` checks 5 valid pairs; returns `Err(role_mismatch())` on incompatible pair |
| 8 | validate_open() allows session in opportunistic mode when peer has no Role capability | VERIFIED | `src/bgp/fsm.rs` lines 582-585: `if self.strict_mode { return Err... }` — continues when strict_mode=false (default) |
| 9 | validate_open() rejects peer without Role capability when strict_mode is true | VERIFIED | `src/bgp/fsm.rs` line 583: `return Err(role_mismatch())` when `peer_role` is `None` and `strict_mode=true` |
| 10 | Routes from Customer/RS-Client with OTC attribute are rejected at ingress | VERIFIED | `src/rib/manager.rs` lines 670-675 (IPv4) and 739-743 (IPv6): `should_reject_otc_ingress()` fires; route leak warn log; NLRI block skipped |
| 11 | Routes sent to Customer/Peer/RS-Client get OTC attribute added on egress | VERIFIED | `src/rib/manager.rs` lines 1751-1760: `apply_otc_egress()` adds `OnlyToCustomer(local_as)` for Provider/Peer/Rs local roles; tests at lines 6901-6920 confirm |
| 12 | Routes sent to Provider/RS do NOT get OTC added | VERIFIED | `src/rib/manager.rs` lines 1751-1773: `apply_otc_egress()` only adds OTC for Provider/Peer/Rs roles; Customer/RsClient/None skip; test at line 6928 confirms Customer path has no OTC added |
| 13 | PeerInfo carries peer_bgp_role extracted from peer OPEN | VERIFIED | `src/rib/types.rs` line 36; `src/session.rs` lines 190-207; `src/peer_manager.rs` lines 510-523: all extract BgpRole from OPEN capabilities via `find_map` on `Capability::BgpRole` |
| 14 | show bgp neighbors displays BGP Role and Peer BGP Role for role-configured peers | VERIFIED | `src/bin/cli/display.rs` lines 87-91: conditional display of "BGP Role: {}" and "Peer BGP Role: {}"; tests at lines 410-436 confirm display and omission behavior |
| 15 | FRR peer with 'neighbor X role customer' successfully negotiates with OpenRouter configured as Provider | UNCERTAIN | Requires live FRR containerlab topology — flagged as manual-only in VALIDATION.md |

**Score:** 14/15 truths verified (automated); 1 requires human

---

## Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/bgp/capabilities.rs` | BgpRole enum + Capability::BgpRole variant + encode/parse | VERIFIED | BgpRole imported from config::types; variant at line 21; parse arm lines 98-109; encode arm line 170; 7 tests |
| `src/bgp/attributes.rs` | attr_type::OTC constant + PathAttribute::OnlyToCustomer variant | VERIFIED | `pub const OTC: u8 = 35` at line 34; `OnlyToCustomer(u32)` at line 125 |
| `src/bgp/update.rs` | OTC parse branch (type 35) and encode branch | VERIFIED | Parse arm lines 458-464; encode arm line 729-733 |
| `src/bgp/messages.rs` | NotificationMessage::role_mismatch() helper | VERIFIED | Lines 233-234; error_code=2, error_subcode=11 |
| `src/config/types.rs` | PeerConfig::bgp_role and strict_mode fields | VERIFIED | Lines 138-142; serde defaults; 5 TOML deserialization tests |
| `src/bgp/fsm.rs` | BGP Role in build_open() and validate_open() with role pair check | VERIFIED | bgp_role/strict_mode fields lines 117-119; build_open line 537; validate_open lines 570-584; is_compatible_role_pair() lines 87-98; 13 tests |
| `src/rib/types.rs` | PeerInfo::peer_bgp_role field | VERIFIED | Line 36: `pub peer_bgp_role: Option<BgpRole>` |
| `src/rib/manager.rs` | OTC ingress rejection and egress insertion | VERIFIED | should_reject_otc_ingress() line 1735; apply_otc_egress() line 1751; apply_otc_egress_v6() line 1765; wired at lines 539, 586, 670, 739; 13 OTC tests |
| `src/session.rs` | peer_bgp_role extraction from OPEN capabilities | VERIFIED | Lines 190-207; extracted via find_map on Capability::BgpRole |
| `proto/openrouter.proto` | bgp_role and peer_bgp_role fields in BgpNeighborSummary | VERIFIED | Fields 10 and 11 at lines 72-73 |
| `src/management/commands.rs` | bgp_role and peer_bgp_role in NeighborState | VERIFIED | Lines 19-21: `pub bgp_role: String` and `pub peer_bgp_role: String` |
| `src/bin/cli/display.rs` | BGP Role display in show bgp neighbors | VERIFIED | Lines 87-91; conditional display; tests at 410-436 |

---

## Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/bgp/update.rs` | `src/bgp/attributes.rs` | `attr_type::OTC =>` match arm before Unknown fallthrough | WIRED | OTC arm at line 458 precedes `_ =>` at line 465; confirmed by direct read |
| `src/bgp/fsm.rs` | `src/bgp/capabilities.rs` | `Capability::BgpRole` in build_open() | WIRED | Line 537: `caps.push(Capability::BgpRole(role))` |
| `src/session.rs` | `src/rib/types.rs` | `PeerInfo::peer_bgp_role` populated from OPEN | WIRED | Lines 190-207: extracted and assigned into PeerInfo at line 207 |
| `src/rib/manager.rs` | `src/bgp/attributes.rs` | `PathAttribute::OnlyToCustomer` in ingress/egress | WIRED | Lines 1737, 1758, 1771: OnlyToCustomer matched in ingress check and pushed in egress helpers |
| `src/management/server.rs` | `proto/openrouter.proto` | BgpNeighborSummary bgp_role field population | WIRED | Lines 297-298: `bgp_role: n.bgp_role` and `peer_bgp_role: n.peer_bgp_role` |
| `src/bin/cli/display.rs` | `src/management/commands.rs` | NeighborState bgp_role rendering | WIRED | Lines 87-91 read `n.bgp_role` and `n.peer_bgp_role` from NeighborState |
| `src/router.rs` | `src/rib/types.rs` | peer_bgp_role extracted from SessionEstablished.peer_open | WIRED | Lines 140-148: extracted via find_map and stored in PeerRuntimeState; cleared to None on SessionDown at line 161 |

---

## Requirements Coverage

| Requirement | Source Plan(s) | Description | Status | Evidence |
|-------------|----------------|-------------|--------|----------|
| ROLE-01 | 27-01, 27-03 | Router negotiates BGP Role capability (code 9) with Provider/Customer/Peer/RS/RS-Client values | SATISFIED | Capability::BgpRole codec in capabilities.rs; Fsm build_open/validate_open in fsm.rs; CLI/gRPC observability in display.rs, proto, commands.rs |
| ROLE-02 | 27-02 | Router sets OTC attribute (type 35) on egress to Customer/Peer/RS-Client when not already present | SATISFIED | apply_otc_egress() and apply_otc_egress_v6() in rib/manager.rs; guards against duplicate OTC; IPv4+IPv6 paths covered |
| ROLE-03 | 27-02 | Router rejects routes with OTC on ingress from Customer/RS-Client (leak detection) | SATISFIED | should_reject_otc_ingress() in rib/manager.rs; IPv4 path line 670; IPv6 path line 739; warn log "route leak detected" |
| ROLE-04 | 27-01, 27-02 | Router sends Role Mismatch NOTIFICATION (error 2, subcode 11) on incompatible role pairs | SATISFIED | NotificationMessage::role_mismatch() in messages.rs; called in fsm.rs validate_open() for incompatible pairs |
| ROLE-05 | 27-02, 27-03 | Router operates in opportunistic mode by default (proceeds if peer lacks Role capability) | SATISFIED | fsm.rs: when peer_role=None and strict_mode=false, validate_open() returns Ok; default strict_mode=false in PeerConfig |
| ROLE-06 | 27-02, 27-03 | Router supports per-peer strict mode that requires Role capability from peer | SATISFIED | fsm.rs line 583: `if self.strict_mode { return Err(role_mismatch()) }` when peer lacks Role cap; PeerConfig::strict_mode wired through session.rs and peer_manager.rs to Fsm::new() |

All 6 requirements (ROLE-01 through ROLE-06) are satisfied. No orphaned requirements found.

---

## Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| `src/rib/manager.rs` | 5874 | `FIXME-V6-NH: When re-advertising a V6 route, the outbound MpReachNlri next-hop...` | Info | Pre-existing V6 next-hop issue; unrelated to Phase 27 OTC enforcement; does not affect route leak prevention correctness |

No blockers or warnings found in Phase 27 code paths.

---

## Human Verification Required

### 1. FRR Peer BGP Role Interop

**Test:** In containerlab, deploy OpenRouter configured as Provider (`bgp_role = "provider"`) peering with FRR configured via `neighbor X role customer`. Bring up the BGP session.
**Expected:** OPEN messages exchanged contain BgpRole capability (code 9); session reaches Established; `show bgp neighbors` on OpenRouter side displays "BGP Role: provider" and "Peer BGP Role: customer".
**Why human:** Requires a live FRR instance and containerlab topology. The codec, FSM negotiation, and CLI display are all verified in unit tests, but actual wire-level OPEN exchange with a third-party BGP implementation cannot be confirmed from source alone.

### 2. Role Mismatch Session Teardown

**Test:** Configure two peers with incompatible roles (e.g., both as Provider). Attempt to bring up the session.
**Expected:** `validate_open()` fires; NOTIFICATION with error code 2, subcode 11 is sent to the peer; session transitions to Idle; error visible in `show bgp neighbors` last error output.
**Why human:** `validate_open()` returning `Err(role_mismatch())` is verified, but the FSM dispatching that NOTIFICATION over the wire and the session teardown state machine are integration behaviors that require a live peer to observe end-to-end.

---

## Test Suite Results

- Unit tests (openrouter lib): **581 passed, 0 failed, 5 ignored**
- CLI binary tests: **53 passed, 0 failed**
- Integration tests: **1 passed, 0 failed**
- **Total: 635 tests, 0 failures**

All 6 Phase 27 task commits confirmed in git history:
- `78337c89` — feat(27-01): BgpRole enum, Capability::BgpRole codec, OTC attribute type, and config fields
- `7ae2aec5` — feat(27-01): OTC parse/encode in update.rs and role_mismatch NOTIFICATION helper
- `73dbcec8` — feat(27-02): FSM role negotiation — build_open, validate_open, role pair validation
- `9e86f1f3` — feat(27-02): OTC ingress rejection and egress insertion in RibManager (IPv4 + IPv6)
- `55d15ba8` — feat(27-03): gRPC proto fields and NeighborState wiring for BGP Role
- `11b576b3` — feat(27-03): CLI display of BGP Role in show bgp neighbors

---

_Verified: 2026-03-24_
_Verifier: Claude (gsd-verifier)_
