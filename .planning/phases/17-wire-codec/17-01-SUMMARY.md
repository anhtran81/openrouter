---
phase: 17-wire-codec
plan: "01"
subsystem: bgp-codec
tags: [mp-bgp, ipv6, rfc4760, codec, tdd]
dependency_graph:
  requires: []
  provides: [MP_REACH_NLRI-parsing, MP_UNREACH_NLRI-parsing, CODEC-05-conflict-check]
  affects: [src/bgp/attributes.rs, src/bgp/update.rs]
tech_stack:
  added: [Ipv6Addr, Ipv6Network]
  patterns: [TDD-red-green, attribute-dispatch, RFC4760-next-hop-normalization]
key_files:
  created: []
  modified:
    - src/bgp/attributes.rs
    - src/bgp/update.rs
decisions:
  - "Stub encoding arms (no-op) for MpReachNlri/MpUnreachNlri: inbound-only in this phase, outbound handled in future advertisement phase"
  - "FRR/BIRD :: / fe80::X normalization: when global is UNSPECIFIED, promote link-local to global with no link-local"
metrics:
  duration: "3 minutes"
  completed: "2026-03-22"
  tasks_completed: 1
  tasks_total: 1
  files_modified: 2
---

# Phase 17 Plan 01: MP_REACH_NLRI and MP_UNREACH_NLRI Wire Codec Summary

**One-liner:** MP_REACH_NLRI/MP_UNREACH_NLRI parsing with 16/32-byte next-hop support, FRR/BIRD normalization, and CODEC-05 conflict rejection.

## What Was Built

Added RFC 4760 multiprotocol attribute parsing to the BGP wire codec — the foundation for all subsequent IPv6 phases.

### New in `src/bgp/attributes.rs`

- `use std::net::Ipv6Addr` and `use ipnetwork::Ipv6Network` imports
- `attr_type::MP_REACH_NLRI = 14` and `attr_type::MP_UNREACH_NLRI = 15` constants
- `PathAttribute::MpReachNlri { afi, safi, next_hop_global, next_hop_link_local, nlri }` variant
- `PathAttribute::MpUnreachNlri { afi, safi, withdrawn }` variant

### New in `src/bgp/update.rs`

- `parse_nlri_list_v6`: parses variable-length IPv6 prefixes from wire, rejects prefix_len > 128
- `parse_mp_reach_nlri`: handles 16-byte next-hop (global only), 32-byte next-hop (global+link-local), FRR/BIRD :: / fe80::X normalization
- `parse_mp_unreach_nlri`: handles withdrawn prefix list and empty EoR marker
- `attr_type::MP_REACH_NLRI => Some(parse_mp_reach_nlri(value)?)` dispatch arm
- `attr_type::MP_UNREACH_NLRI => Some(parse_mp_unreach_nlri(value)?)` dispatch arm
- CODEC-05 conflict check: `has_mp_reach && has_next_hop => TreatAsWithdraw`

## Tests

8 new tests added and passing:

| Test | Validates |
|------|-----------|
| `parse_mp_reach_nlri_16byte_nexthop` | 16-byte next-hop parses to global only |
| `parse_mp_reach_nlri_32byte_nexthop` | 32-byte next-hop parses to global + link-local |
| `parse_mp_reach_nlri_ll_only_pattern` | FRR/BIRD :: / fe80::X normalized to global=fe80::X |
| `parse_mp_unreach_nlri_with_prefixes` | Withdrawn prefix list parsed correctly |
| `parse_ipv6_eor_marker` | Empty MP_UNREACH_NLRI accepted as IPv6 EoR |
| `parse_mp_reach_nlri_bad_nhlen` | nhlen=8 returns AttributeDiscard |
| `parse_mp_reach_nlri_prefix_len_gt_128` | prefix_len=200 returns TreatAsWithdraw |
| `next_hop_and_mp_reach_nlri_rejected` | NextHop + MpReachNlri returns TreatAsWithdraw (CODEC-05) |

**Total test suite:** 371 lib tests passing (0 regressions from 364 baseline)

## Commits

| Hash | Description |
|------|-------------|
| 689b308 | test(17-01): add failing tests for MP_REACH_NLRI and MP_UNREACH_NLRI parsing (RED) |
| 570e4de | feat(17-01): implement MP_REACH_NLRI and MP_UNREACH_NLRI parsing (GREEN) |

## Deviations from Plan

None - plan executed exactly as written.

## Self-Check: PASSED

- src/bgp/attributes.rs: FOUND (contains MpReachNlri, MpUnreachNlri, MP_REACH_NLRI=14, MP_UNREACH_NLRI=15)
- src/bgp/update.rs: FOUND (contains parse_mp_reach_nlri, parse_mp_unreach_nlri, parse_nlri_list_v6, dispatch arms, CODEC-05 check)
- commit 689b308: FOUND
- commit 570e4de: FOUND
- All 371 lib tests pass
