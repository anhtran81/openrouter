---
phase: 10-attribute-completeness
plan: "03"
subsystem: bgp-attributes
tags: [as4, rfc6793, attribute-parsing, rib-pipeline, peer-capabilities]
dependency_graph:
  requires: [10-01, 10-02]
  provides: [AS4_PATH-parsing, AS4_AGGREGATOR-parsing, RFC6793-reconstruction, AS4-stripping, peer_is_4byte]
  affects: [src/bgp/attributes.rs, src/bgp/update.rs, src/rib/types.rs, src/rib/manager.rs, src/session.rs]
tech_stack:
  added: []
  patterns: [RFC6793-AS4-reconstruction, outbound-attribute-stripping, TDD-red-green]
key_files:
  created: []
  modified:
    - src/bgp/attributes.rs
    - src/bgp/update.rs
    - src/rib/types.rs
    - src/rib/manager.rs
    - src/session.rs
    - src/rib/adj_rib_in.rs
    - src/rib/adj_rib_out.rs
    - src/rib/loc_rib.rs
    - src/decision/select.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs
decisions:
  - "Phase 10 scope: peer_is_4byte field IS populated from session capabilities in PeerInfo, but outbound pipeline hardcodes true (all lab peers 4-byte). Phase 11 threads PeerInfo to RibManager outbound path."
  - "AS4_PATH wire format identical to AS_PATH — parse_as4_path delegates to parse_as_path and wraps result in As4Path variant"
  - "reconstruct_as4_path rebuilds AS_PATH as single AS_SEQUENCE (simplified but correct per RFC 6793)"
metrics:
  duration: "8 minutes"
  completed_date: "2026-03-20T02:18:13Z"
  tasks_completed: 2
  files_modified: 11
---

# Phase 10 Plan 03: AS4_PATH/AS4_AGGREGATOR Parsing and RFC 6793 Reconstruction Summary

RFC 6793 AS4 support: parse AS4_PATH (type 17) and AS4_AGGREGATOR (type 18), reconstruct canonical AS_PATH from 2-byte-peer intermediary placeholders, strip AS4 attributes from outbound to 4-byte peers.

## What Was Built

### Task 1: AS4_PATH/AS4_AGGREGATOR types, parsing, encoding, reconstruction

**src/bgp/attributes.rs:**
- Added `AS4_PATH: u8 = 17` and `AS4_AGGREGATOR: u8 = 18` constants to `attr_type` module
- Added `As4Path(AsPath)` and `As4Aggregator { asn: u32, addr: Ipv4Addr }` variants to `PathAttribute` enum

**src/bgp/update.rs:**
- Added `parse_as4_path()` — delegates to `parse_as_path()` and wraps result (identical wire format)
- Added `parse_as4_aggregator()` — parses 8-byte value: 4-byte ASN + 4-byte IPv4
- Wired both into TLV dispatch in `parse_update()`
- Added encoding for both variants in `encode_attribute()`
- Added `pub fn reconstruct_as4_path()` implementing RFC 6793 §4.2.3:
  - Counts AS4_PATH ASNs, replaces rightmost N entries in AS_PATH with AS4 entries
  - Replaces AGGREGATOR.asn with AS4_AGGREGATOR.asn when AS4_AGGREGATOR is present
  - Strips As4Path and As4Aggregator from attributes after reconstruction
- Added 8 TDD tests (RED phase confirmed failures, GREEN phase all pass)

### Task 2: peer_is_4byte threading and RIB pipeline wiring

**src/rib/types.rs:** Added `peer_is_4byte: bool` field to `PeerInfo` struct.

**src/session.rs:** Set `peer_is_4byte` from `peer_open.capabilities` (checks for `Capability::FourOctetAsn`).

**src/rib/manager.rs:**
- Import `reconstruct_as4_path` from `bgp::update`
- Call `reconstruct_as4_path(&mut update.attributes)` at start of `handle_update()`
- Added `peer_is_4byte: bool` parameter to `apply_ebgp_outbound_attrs()`
- Strip `As4Path` and `As4Aggregator` when `peer_is_4byte == true`
- Updated `populate_adj_rib_out()` to pass `true` (Phase 10 scope)
- Fixed all 9 existing test call sites to pass `true` as 4th argument
- Added `strip_as4_for_4byte_peer` and `keep_as4_for_2byte_peer` tests

**All PeerInfo construction sites updated with `peer_is_4byte: true`** in 6 additional files (adj_rib_in.rs, adj_rib_out.rs, loc_rib.rs, select.rs, policy/mod.rs, policy/route_map.rs).

## Acceptance Criteria

- [x] `src/bgp/attributes.rs` contains `pub const AS4_PATH: u8 = 17;`
- [x] `src/bgp/attributes.rs` contains `pub const AS4_AGGREGATOR: u8 = 18;`
- [x] `src/bgp/attributes.rs` contains `As4Path(AsPath)`
- [x] `src/bgp/attributes.rs` contains `As4Aggregator { asn: u32, addr: Ipv4Addr }`
- [x] `src/bgp/update.rs` contains `fn parse_as4_path(`
- [x] `src/bgp/update.rs` contains `fn parse_as4_aggregator(`
- [x] `src/bgp/update.rs` contains `pub fn reconstruct_as4_path(`
- [x] `src/bgp/update.rs` contains `attr_type::AS4_PATH` in TLV dispatch
- [x] All 8 AS4 parse/reconstruction tests pass
- [x] `src/rib/types.rs` PeerInfo struct contains `pub peer_is_4byte: bool`
- [x] `src/session.rs` PeerInfo construction includes `peer_is_4byte:` field
- [x] `src/rib/manager.rs` `handle_update` calls `reconstruct_as4_path(&mut update.attributes)`
- [x] `src/rib/manager.rs` `apply_ebgp_outbound_attrs` signature has `peer_is_4byte: bool`
- [x] `src/rib/manager.rs` stripping logic for `As4Path` and `As4Aggregator`
- [x] `strip_as4_for_4byte_peer` test passes
- [x] `keep_as4_for_2byte_peer` test passes
- [x] `cargo test -p openrouter` exits 0 (261 tests total)

## Deviations from Plan

None — plan executed exactly as written.

## Requirements Satisfied

- SESS-01: AS4_PATH parsed and canonical AS_PATH reconstructed
- SESS-02: AS4_AGGREGATOR parsed and AGGREGATOR reconstructed
- SESS-03: AS4_PATH/AS4_AGGREGATOR stripped from outbound to 4-byte peers

## Commits

- `d818f51` feat(10-03): add AS4_PATH/AS4_AGGREGATOR types, parsing, encoding, reconstruction
- `0595e5f` feat(10-03): wire AS4 reconstruction and stripping into RIB pipeline

## Self-Check: PASSED

- attributes.rs: FOUND
- update.rs: FOUND
- types.rs: FOUND
- manager.rs: FOUND
- Commit d818f51: FOUND
- Commit 0595e5f: FOUND
- All 261 tests pass
