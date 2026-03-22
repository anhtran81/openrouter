---
phase: 17-wire-codec
verified: 2026-03-22T00:00:00Z
status: passed
score: 12/12 must-haves verified
re_verification: false
---

# Phase 17: Wire Codec Verification Report

**Phase Goal:** The router can parse and encode RFC 4760 MP_REACH_NLRI and MP_UNREACH_NLRI attributes correctly for IPv6, with no type-3 NEXT_HOP emitted for IPv6 routes
**Verified:** 2026-03-22
**Status:** passed
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

#### Plan 01 Truths (CODEC-01, CODEC-02, CODEC-05)

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | parse_update produces PathAttribute::MpReachNlri from 16-byte next-hop wire UPDATE | VERIFIED | `parse_mp_reach_nlri_16byte_nexthop` test passes; function at update.rs:289 handles `nh_len == 16` branch |
| 2 | parse_update produces PathAttribute::MpReachNlri from 32-byte next-hop wire UPDATE with both global and link-local | VERIFIED | `parse_mp_reach_nlri_32byte_nexthop` test passes; update.rs:310-318 handles `nh_len == 32` with global + Some(ll) |
| 3 | parse_update normalizes FRR/BIRD :: / fe80::X 32-byte pattern into next_hop_global=fe80::X, next_hop_link_local=None | VERIFIED | `parse_mp_reach_nlri_ll_only_pattern` test passes; update.rs:312-318: if global==UNSPECIFIED, promote ll to global with None ll |
| 4 | parse_update produces PathAttribute::MpUnreachNlri with correct prefix list from type 15 attribute | VERIFIED | `parse_mp_unreach_nlri_with_prefixes` test passes; function at update.rs:336 |
| 5 | parse_update accepts empty MP_UNREACH_NLRI (IPv6 EoR marker) without error | VERIFIED | `parse_ipv6_eor_marker` test passes; update.rs:341: `if value.len() > 3` guard returns empty vec |
| 6 | parse_update returns TreatAsWithdraw when both NextHop (type 3) and MpReachNlri are present | VERIFIED | `next_hop_and_mp_reach_nlri_rejected` test passes; update.rs:481-486: CODEC-05 check `has_mp_reach && has_next_hop => TreatAsWithdraw` |

#### Plan 02 Truths (CODEC-03, CODEC-04)

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 7 | encode_attribute for MpReachNlri with next_hop_link_local=None emits 16-byte next-hop in type 14 TLV | VERIFIED | `encode_mp_reach_nlri_16byte_nexthop` test passes; update.rs:730: `None => next_hop_global.octets().to_vec()` (16 bytes) |
| 8 | encode_attribute for MpReachNlri with next_hop_link_local=Some(fe80::1) emits 32-byte next-hop in type 14 TLV | VERIFIED | `encode_mp_reach_nlri_32byte_nexthop` test passes; update.rs:723-729: 32-byte vec when Some(ll) |
| 9 | encode_attribute for MpUnreachNlri emits correct AFI+SAFI+prefix bytes in type 15 TLV | VERIFIED | `encode_mp_unreach_nlri` test passes; update.rs:752-766 |
| 10 | MpReachNlri round-trip: encode then parse produces identical struct | VERIFIED | `mp_reach_nlri_round_trip` test passes |
| 11 | MpUnreachNlri round-trip: encode then parse produces identical struct | VERIFIED | `mp_unreach_nlri_round_trip` test passes |
| 12 | No type-3 NEXT_HOP attribute appears in any encoded IPv6 UPDATE | VERIFIED | `no_type3_nexthop_in_ipv6_update` test passes; test walks TLV structure and asserts type code 3 is absent |

**Score:** 12/12 truths verified

---

## Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/bgp/attributes.rs` | MpReachNlri and MpUnreachNlri enum variants, MP_REACH_NLRI and MP_UNREACH_NLRI type constants | VERIFIED | Lines 31-32: constants; lines 105-118: enum variants with typed fields |
| `src/bgp/update.rs` (parse) | parse_mp_reach_nlri, parse_mp_unreach_nlri, parse_nlri_list_v6, CODEC-05 conflict check | VERIFIED | Functions at lines 67, 289, 336; dispatch arms at 438-439; CODEC-05 at 481-486 |
| `src/bgp/update.rs` (encode) | encode_attribute arms for MpReachNlri and MpUnreachNlri | VERIFIED | Match arms at lines 722 and 752 inside encode_attribute |

---

## Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `parse_update` dispatch (update.rs:438) | `parse_mp_reach_nlri` | `attr_type::MP_REACH_NLRI => Some(parse_mp_reach_nlri(value)?)` | WIRED | Exact pattern found at line 438 |
| `parse_update` dispatch (update.rs:439) | `parse_mp_unreach_nlri` | `attr_type::MP_UNREACH_NLRI => Some(parse_mp_unreach_nlri(value)?)` | WIRED | Exact pattern found at line 439 |
| `parse_update` CODEC-05 check (update.rs:481-486) | `TreatAsWithdraw` | `has_mp_reach && has_next_hop => return Err(TreatAsWithdraw)` | WIRED | Pattern found; positioned after attribute loop, before NLRI section |
| `encode_attribute` (update.rs:722) | `PathAttribute::MpReachNlri` | match arm with `encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_REACH_NLRI, ...)` | WIRED | Found at line 750 |
| `encode_attribute` (update.rs:752) | `PathAttribute::MpUnreachNlri` | match arm with `encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_UNREACH_NLRI, ...)` | WIRED | Found at line 766 |
| Round-trip tests | `parse_mp_reach_nlri / parse_mp_unreach_nlri` | encode then parse produces identical struct | WIRED | `mp_reach_nlri_round_trip` and `mp_unreach_nlri_round_trip` pass |

---

## Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| CODEC-01 | 17-01 | Router can parse MP_REACH_NLRI (type 14) with IPv6 AFI/SAFI and variable-length next-hop | SATISFIED | `parse_mp_reach_nlri` handles 16-byte and 32-byte next-hops; 3 parse tests pass |
| CODEC-02 | 17-01 | Router can parse MP_UNREACH_NLRI (type 15) with IPv6 AFI/SAFI and withdrawn routes | SATISFIED | `parse_mp_unreach_nlri` with prefix list and EoR tests pass |
| CODEC-03 | 17-02 | Router can encode MP_REACH_NLRI with 16-byte (global) or 32-byte (global+link-local) next-hop per RFC 2545 | SATISFIED | encode_attribute MpReachNlri arm; 2 encode tests + round-trip pass |
| CODEC-04 | 17-02 | Router can encode MP_UNREACH_NLRI for IPv6 route withdrawals | SATISFIED | encode_attribute MpUnreachNlri arm; encode test + round-trip pass |
| CODEC-05 | 17-01 | Router rejects type-3 NEXT_HOP attribute in UPDATEs carrying MP_REACH_NLRI per RFC 4760 | SATISFIED | CODEC-05 guard at update.rs:481-486; both parse-side rejection test and encode-side no_type3 test pass |

All 5 requirement IDs declared in plan frontmatter are accounted for. No orphaned requirements found.

---

## Anti-Patterns Found

No blockers or warnings identified.

Scan of `src/bgp/attributes.rs` and `src/bgp/update.rs`:
- No TODO/FIXME/PLACEHOLDER comments in the new MP attribute code
- No stub return values (no `return null`, `return {}`, or console.log-only implementations)
- Both MpReachNlri and MpUnreachNlri encode arms are substantive (full wire format production)
- CODEC-05 check is not a no-op — it returns `Err(UpdateParseError::TreatAsWithdraw)`

---

## Test Suite Results

- `cargo test bgp::update --lib`: 53 passed, 0 failed
- `cargo test --lib`: 377 passed, 0 failed, 3 ignored (TCP-MD5 integration, require root)
- All 8 Plan 01 parse tests pass
- All 6 Plan 02 encode tests pass
- No regressions against prior test baseline

---

## Commits

| Hash | Description |
|------|-------------|
| `689b308` | test(17-01): add failing tests for MP_REACH_NLRI and MP_UNREACH_NLRI parsing (RED) |
| `570e4de` | feat(17-01): implement MP_REACH_NLRI and MP_UNREACH_NLRI parsing (GREEN) |
| `6b83d51` | test(17-02): add failing tests for MpReachNlri/MpUnreachNlri encoding (RED) |
| `fac6564` | feat(17-02): implement MpReachNlri and MpUnreachNlri encode arms (GREEN) |

All 4 commits verified present in git history.

---

## Human Verification Required

None. All phase behaviors are verifiable programmatically via unit tests:
- Wire parsing is deterministic and tested with exact byte arrays
- Encode output is byte-exact and covered by round-trip tests
- The no_type3_nexthop test walks the TLV structure programmatically

---

## Gaps Summary

No gaps. Phase goal fully achieved.

The router correctly parses and encodes RFC 4760 MP_REACH_NLRI (type 14) and MP_UNREACH_NLRI (type 15) attributes for IPv6. All three next-hop forms (16-byte global, 32-byte global+link-local, FRR/BIRD :: + fe80::X normalization) parse correctly. Encoding produces wire-compatible output with OPTIONAL (0x80) flags, correct SNPA count byte, and proper prefix packing. Type-3 NEXT_HOP is rejected on inbound parse when MP_REACH_NLRI is present, and is absent from encoded IPv6 UPDATEs. All 5 requirement IDs (CODEC-01 through CODEC-05) are satisfied with passing tests.

---

_Verified: 2026-03-22_
_Verifier: Claude (gsd-verifier)_
