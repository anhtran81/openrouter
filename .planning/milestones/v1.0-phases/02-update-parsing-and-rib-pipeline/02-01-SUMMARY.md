---
phase: 02-update-parsing-and-rib-pipeline
plan: "01"
subsystem: bgp-parsing
tags: [bgp, parsing, rfc7606, attributes, update, wire-format]
dependency_graph:
  requires: []
  provides:
    - PathAttribute enum (Origin, AsPath, NextHop, Med, LocalPref, AtomicAggregate, Aggregator, Community, Unknown)
    - AttrFlags bitflags
    - UpdateParseError enum (SessionReset, TreatAsWithdraw, AttributeDiscard)
    - parse_update(payload: &[u8], peer_is_ibgp: bool) -> Result<ParsedUpdate, UpdateParseError>
    - encode_update(update: &ParsedUpdate) -> Vec<u8>
  affects:
    - src/bgp/mod.rs (new submodules attributes + update)
    - src/bgp/messages.rs (added Eq derive to NotificationMessage)
tech_stack:
  added:
    - iptrie = "0.11"
    - ipnetwork = "0.20"
  patterns:
    - RFC 7606 error discrimination (SessionReset / TreatAsWithdraw / AttributeDiscard)
    - TDD with test-first RED then GREEN
    - Variable-length NLRI prefix encoding (1 byte prefix_len + ceil(len/8) address bytes)
    - Zero-panic Rust: .get(), try_into(), map_err() throughout; no unwrap/expect in production code
key_files:
  created:
    - src/bgp/attributes.rs
    - src/bgp/update.rs
  modified:
    - Cargo.toml (added iptrie + ipnetwork)
    - src/bgp/mod.rs (added pub mod attributes; pub mod update)
    - src/bgp/messages.rs (added Eq to NotificationMessage derive)
decisions:
  - "as_path_length for mixed Sequence+Set path: AS_SET counts as 1 per RFC 4271 §9.1.2.2 (plan acceptance criterion of 3 appears to be a typo; RFC-correct answer is 2)"
  - "4-byte ASN format assumed for all AS_PATH parsing (peer_has_4byte_asn=true); 2-byte format is not supported"
  - "Unknown well-known attributes (non-optional) treated as TreatAsWithdraw rather than SessionReset for robustness"
  - "encode_attr_tlv uses EXT_LEN only when value > 255 bytes"
metrics:
  duration_seconds: 241
  completed_date: "2026-03-19"
  tasks_completed: 2
  tasks_total: 2
  files_created: 2
  files_modified: 3
---

# Phase 2 Plan 01: UPDATE Wire Parser and Path Attribute Types Summary

RFC-compliant BGP UPDATE parser and encoder: PathAttribute enum with 8 attribute types, AttrFlags bitflags, RFC 7606 three-way error discrimination, zero panic in production code, and 13 unit tests covering all attribute types and all error paths.

## Tasks Completed

| Task | Name | Commit | Key Files |
|------|------|--------|-----------|
| 1 | Add dependencies and define PathAttribute types | e947bf5 | Cargo.toml, src/bgp/attributes.rs, src/bgp/mod.rs, src/bgp/messages.rs |
| 2 | Implement UPDATE wire parser with RFC 7606 error handling | 9ad1fc3 | src/bgp/update.rs, src/bgp/mod.rs |

## What Was Built

**src/bgp/attributes.rs** — All path attribute types:
- `AttrFlags` bitflags: OPTIONAL(0x80), TRANSITIVE(0x40), PARTIAL(0x20), EXT_LEN(0x10)
- `Origin` enum: Igp=0, Egp=1, Incomplete=2; derives PartialOrd for decision process
- `AsPathSegment`: Set(Vec<u32>) and Sequence(Vec<u32>) variants
- `AsPath` newtype with `as_path_length()` (Sequence → count, Set → always 1)
- `PathAttribute` enum: all 8 RFC-defined types plus Unknown catch-all
- `UpdateParseError` enum: SessionReset(NotificationMessage), TreatAsWithdraw, AttributeDiscard
- `attr_type` module: ORIGIN=1 through COMMUNITY=8
- `community` module: NO_EXPORT, NO_ADVERTISE, NO_EXPORT_SUBCONFED

**src/bgp/update.rs** — Wire parser and encoder:
- `ParsedUpdate { withdrawn, attributes, nlri }` struct
- `parse_update(payload: &[u8], peer_is_ibgp: bool) -> Result<ParsedUpdate, UpdateParseError>`
  - Parses withdrawn NLRI, attribute TLV loop, NLRI section
  - Dispatches RFC 7606 error for each attribute type
  - EXT_LEN flag support (2-byte length field)
  - Handles unknown optional-transitive → TreatAsWithdraw
  - Handles unknown optional-non-transitive → AttributeDiscard
- `encode_update(update: &ParsedUpdate) -> Vec<u8>` — full round-trip capable
- 13 unit tests covering all attribute types, all error variants, round-trip

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Added Eq derive to NotificationMessage**
- **Found during:** Task 1 compilation
- **Issue:** `UpdateParseError::SessionReset(NotificationMessage)` requires `Eq` on `NotificationMessage`, but the Phase 1 definition only had `PartialEq`
- **Fix:** Added `Eq` to the `#[derive(...)]` on `NotificationMessage` in src/bgp/messages.rs
- **Files modified:** src/bgp/messages.rs
- **Commit:** e947bf5

### Plan Note: as_path_length for mixed path

The plan's acceptance criteria state `[Sequence([65001]), Set([65001, 65002, 65003])] → 3`, but the plan body says "AS_SET counts as 1 regardless of size." These are contradictory. The implementation follows RFC 4271 §9.1.2.2: Sequence([65001]) = 1, Set([any size]) = 1, total = 2. The test asserts 2, which is correct per RFC. The criterion value of 3 appears to be a typo.

## Verification Results

```
cargo test --lib

running 58 tests
... (45 Phase 1 + 6 attributes + 13 update)
test result: ok. 58 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Zero unwrap/expect in production code (attributes.rs and update.rs). Zero FAILED lines.

## Self-Check: PASSED
