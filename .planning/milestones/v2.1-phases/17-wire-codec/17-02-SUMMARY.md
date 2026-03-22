---
phase: 17-wire-codec
plan: "02"
subsystem: bgp-codec
tags: [bgp, ipv6, mp-bgp, encoding, rfc4760, rfc2545]
dependency_graph:
  requires: ["17-01"]
  provides: ["MP_REACH_NLRI-encode", "MP_UNREACH_NLRI-encode"]
  affects: ["encode_attribute", "encode_update"]
tech_stack:
  added: []
  patterns: ["TDD red-green", "encode_attr_tlv helper", "IPv6 prefix packing"]
key_files:
  created: []
  modified:
    - path: "src/bgp/update.rs"
      role: "Added MpReachNlri and MpUnreachNlri encode arms + 6 TDD tests"
decisions:
  - "Use OPTIONAL (0x80) flag only for both MP attributes — not TRANSITIVE per RFC 4760"
  - "16-byte next-hop when link-local=None, 32-byte when Some — exact RFC 2545 §2 wire form"
  - "SNPA count byte set to 0x00 — required by RFC 4760 §3 even when no SNPAs present"
metrics:
  duration: "2m"
  completed: "2026-03-22"
  tasks_completed: 1
  files_modified: 1
---

# Phase 17 Plan 02: MP_REACH_NLRI and MP_UNREACH_NLRI Encoding Summary

MP_REACH_NLRI and MP_UNREACH_NLRI encoding added to `encode_attribute`, completing the wire codec phase. The router can now produce correct outbound IPv6 UPDATE messages per RFC 4760 and RFC 2545.

## What Was Built

Added two match arms to `fn encode_attribute` in `src/bgp/update.rs`:

**MpReachNlri encode arm** (`PathAttribute::MpReachNlri { .. }`):
- 16-byte next-hop when `next_hop_link_local = None`
- 32-byte next-hop when `next_hop_link_local = Some(ll)` (global followed by link-local)
- SNPA count byte = 0x00 (RFC 4760 §3 required field)
- Flags = OPTIONAL (0x80) — non-transitive per RFC 4760 §5

**MpUnreachNlri encode arm** (`PathAttribute::MpUnreachNlri { .. }`):
- AFI (2 bytes) + SAFI (1 byte) + packed withdrawn prefix bytes
- Flags = OPTIONAL (0x80) — non-transitive per RFC 4760 §5

Both arms use `encode_attr_tlv` helper which auto-promotes to EXT_LEN for values > 255 bytes.

## Tests Added (TDD)

6 new unit tests in `bgp::update::tests`:

| Test | Verifies |
|------|----------|
| `encode_mp_reach_nlri_16byte_nexthop` | flags=0x80, type=14, nhlen=16, global address bytes |
| `encode_mp_reach_nlri_32byte_nexthop` | flags=0x80, type=14, nhlen=32, global+ll address bytes |
| `mp_reach_nlri_round_trip` | encode then parse produces identical MpReachNlri struct |
| `encode_mp_unreach_nlri` | flags=0x80, type=15, AFI=0x0002, SAFI=0x01 |
| `mp_unreach_nlri_round_trip` | encode then parse produces identical MpUnreachNlri struct |
| `no_type3_nexthop_in_ipv6_update` | type-3 NEXT_HOP absent from encoded IPv6 UPDATE TLVs |

## Test Results

- 6 new tests: all pass
- 377 total tests: all pass (371 existing + 6 new)
- 3 ignored (TCP-MD5 integration tests requiring root)
- No regressions

## Deviations from Plan

None — plan executed exactly as written.

## Self-Check

Acceptance criteria verified:
- [x] `PathAttribute::MpReachNlri {` inside encode_attribute (line 722)
- [x] `PathAttribute::MpUnreachNlri {` inside encode_attribute (line 752)
- [x] `encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_REACH_NLRI` (line 750)
- [x] `encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_UNREACH_NLRI` (line 766)
- [x] `value.push(0u8); // SNPA count` (line 747)
- [x] All 6 encode tests exit 0
- [x] `cargo test --lib` exits 0 (377 passed)

## Self-Check: PASSED
