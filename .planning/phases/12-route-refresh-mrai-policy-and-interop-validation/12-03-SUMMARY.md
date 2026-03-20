---
phase: 12-route-refresh-mrai-policy-and-interop-validation
plan: "03"
subsystem: policy
tags: [route-map, ext-community, large-community, rfc4360, rfc8092, policy]
dependency_graph:
  requires:
    - "Phase 10: ExtCommunity(Vec<[u8;8]>) and LargeCommunity stored in PathAttribute"
  provides:
    - "MatchClause::ExtCommunity and LargeCommunity for route map matching"
    - "SetAction::ExtCommunity* and LargeCommunity* for route map set operations"
  affects:
    - src/config/types.rs
    - src/policy/route_map.rs
tech_stack:
  added: []
  patterns:
    - "ExtCommunityHex newtype with custom serde::Deserialize visitor (16-char hex → [u8;8])"
    - "LargeCommunityConfig struct for TOML deserialization"
    - "is_none_or() for optional field matching (avoids clippy::unnecessary_map_or)"
key_files:
  created: []
  modified:
    - src/config/types.rs
    - src/policy/route_map.rs
decisions:
  - "Used is_none_or() for optional LargeCommunity field matching — more idiomatic than map_or(true, ...) and avoids clippy warning"
  - "ExtCommunityHex custom Deserialize visitor: accepts exactly 16 hex chars, rejects wrong length at deserialization time"
  - "match on ec[0]/ec[1] for type/subtype — consistent with Phase 10 decision to store ExtCommunity as opaque Vec<[u8;8]>"
metrics:
  duration: "4 minutes"
  completed: "2026-03-20"
  tasks_completed: 2
  files_modified: 2
---

# Phase 12 Plan 03: ExtCommunity and LargeCommunity Route Map Support Summary

Extended the route map engine with match and set operations for Extended Communities (RFC 4360) and Large Communities (RFC 8092), enabling RT/RO community-based policy filtering and large community tagging.

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 | ExtCommunity/LargeCommunity config types + TOML deserialization | 503c1a7 | src/config/types.rs |
| 2 | ExtCommunity and LargeCommunity match/set logic in route_map.rs | 2fdbb8a | src/policy/route_map.rs |

## What Was Built

### Task 1: Config Types (src/config/types.rs)

**ExtCommunityHex newtype** — custom `Deserialize` visitor that accepts 16-character hex strings (e.g. `"00020000fde80064"`) and decodes them to `[u8; 8]`. Returns a deserialization error for wrong-length inputs.

**LargeCommunityConfig struct** — plain `#[derive(Deserialize)]` struct for TOML inline or table deserialization.

**New MatchClause variants:**
- `ExtCommunity { type_byte: u8, subtype_byte: u8 }` — matches on type/subtype bytes
- `LargeCommunity { global_admin: u32, local_data_1: Option<u32>, local_data_2: Option<u32> }` — wildcard-capable match

**New SetAction variants:**
- `ExtCommunityReplace { values: Vec<ExtCommunityHex> }` — replace entire attribute
- `ExtCommunityAdd { values: Vec<ExtCommunityHex> }` — append without duplicates
- `LargeCommunityReplace { values: Vec<LargeCommunityConfig> }` — replace entire attribute
- `LargeCommunityAdd { values: Vec<LargeCommunityConfig> }` — append without duplicates
- `LargeCommunityRemove { values: Vec<LargeCommunityConfig> }` — remove matching entries

### Task 2: Match/Set Logic (src/policy/route_map.rs)

**entry_matches_route additions:**
- `ExtCommunity`: checks `ec[0] == type_byte && ec[1] == subtype_byte` across all ExtCommunity values
- `LargeCommunity`: checks `global_admin` (required) and optional `local_data_1`/`local_data_2` using `is_none_or()`

**apply_set_actions additions:**
- `ExtCommunityReplace`: retains non-ExtCommunity attrs, pushes new vec
- `ExtCommunityAdd`: finds existing attribute and appends non-duplicates, or creates new
- `LargeCommunityReplace/Add/Remove`: full CRUD with struct-field equality comparison

## Test Coverage

- 5 new tests in `config::types` (hex parse, wrong length, TOML round-trips)
- 16 new tests in `policy::route_map` (ExtCommunity match: positive/negative, LargeCommunity match: global_admin-only/exact/mismatch, all 5 SetAction variants, integration test)
- Total: 292 tests passing (0 failures)

## Success Criteria

- [x] POL-01: ExtCommunity match on type/subtype works in route maps
- [x] POL-02: ExtCommunity set (add/replace) works in route maps
- [x] POL-03: LargeCommunity match on global_admin/local_data works in route maps
- [x] POL-04: LargeCommunity set (add/replace/remove) works in route maps
- [x] TOML config deserialization supports all new types

## Deviations from Plan

None — plan executed exactly as written. One minor improvement: used `is_none_or()` instead of `map_or(true, ...)` for the LargeCommunity wildcard matching to satisfy clippy and improve readability.

## Self-Check
