---
phase: 10-attribute-completeness
plan: "02"
subsystem: bgp-attributes
tags: [extended-communities, large-communities, rfc4360, rfc8092, tdd]
one_liner: "Extended Communities (RFC 4360, type 16) and Large Communities (RFC 8092, type 32) parsed, encoded, and round-tripped via 8-byte and 12-byte structured entries"

dependency_graph:
  requires: [10-01]
  provides: [ATTR-02, ATTR-03, ATTR-04, ATTR-05]
  affects: [update-parse, encode-update, path-attributes]

tech_stack:
  added: []
  patterns:
    - "TDD red-green: wrote 9 failing tests first, then implemented"
    - "parse_ext_community / parse_large_community follow same Option<PathAttribute> dispatch pattern from 10-01"
    - "encode_attr_tlv with OPTIONAL|TRANSITIVE flags for both community types"

key_files:
  created: []
  modified:
    - src/bgp/attributes.rs
    - src/bgp/update.rs

decisions:
  - "ExtCommunity stored as Vec<[u8; 8]> (opaque bytes) — type field interpretation deferred to Phase 12 policy"
  - "Empty ExtCommunity (0 bytes) is valid per RFC 4360 — returns ExtCommunity(vec![])"
  - "LargeCommunity uses named struct fields (global_admin, local_data_1, local_data_2) for readability"

metrics:
  duration_seconds: 131
  completed_date: "2026-03-20"
  tasks_completed: 1
  tasks_total: 1
  files_modified: 2
---

# Phase 10 Plan 02: Extended and Large Communities Summary

Extended Communities (RFC 4360, type 16) and Large Communities (RFC 8092, type 32) are now parsed into typed `PathAttribute` variants, encoded back to wire format, and survive round-trip unchanged.

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 (RED) | Failing tests for ExtCommunity and LargeCommunity | a654ca3 | src/bgp/update.rs |
| 1 (GREEN) | Implement ExtCommunity and LargeCommunity parse/encode | 5a4da3f | src/bgp/attributes.rs, src/bgp/update.rs |

## What Was Built

### src/bgp/attributes.rs

- `attr_type::EXT_COMMUNITY = 16`
- `attr_type::LARGE_COMMUNITY = 32`
- `pub struct LargeCommunity { global_admin: u32, local_data_1: u32, local_data_2: u32 }`
- `PathAttribute::ExtCommunity(Vec<[u8; 8]>)` variant
- `PathAttribute::LargeCommunity(Vec<LargeCommunity>)` variant

### src/bgp/update.rs

- `parse_ext_community(value: &[u8])` — validates length % 8 == 0, returns AttributeDiscard on malformed
- `parse_large_community(value: &[u8])` — validates length % 12 == 0, returns AttributeDiscard on malformed
- TLV dispatch arms: `attr_type::EXT_COMMUNITY => Some(parse_ext_community(value)?)` and `attr_type::LARGE_COMMUNITY => Some(parse_large_community(value)?)`
- Encode arms for both variants using `encode_attr_tlv` with OPTIONAL|TRANSITIVE flags

### Tests (9 new, all passing)

- `parse_ext_community_single` — Route Target 1:65000 in 8-byte entry
- `parse_ext_community_multiple` — 2 entries in 16 bytes
- `parse_ext_community_malformed` — 7 bytes returns AttributeDiscard
- `parse_ext_community_empty` — 0 bytes returns ExtCommunity([])
- `ext_community_round_trip` — encode then parse produces identical struct
- `parse_large_community_single` — global_admin=65000, local_data_1=1, local_data_2=2
- `parse_large_community_multiple` — 2 entries in 24 bytes
- `parse_large_community_malformed` — 11 bytes returns AttributeDiscard
- `large_community_round_trip` — encode then parse produces identical struct

## Deviations from Plan

None - plan executed exactly as written.

## Self-Check: PASSED

- src/bgp/attributes.rs: FOUND
- src/bgp/update.rs: FOUND
- Commit a654ca3 (RED): FOUND
- Commit 5a4da3f (GREEN): FOUND
