---
phase: 02-update-parsing-and-rib-pipeline
verified: 2026-03-19T00:00:00Z
status: passed
score: 26/26 must-haves verified
gaps: []
human_verification:
  - test: "FRR end-to-end UPDATE receipt and RIB population"
    expected: "FRR sends a real UPDATE; session task parses it, RibManager stores it in LocRib, best path selected"
    why_human: "Requires Containerlab + FRR container; cannot verify TCP wire behavior programmatically"
---

# Phase 2: UPDATE Parsing and RIB Pipeline Verification Report

**Phase Goal:** Receive UPDATE messages from FRR, parse all path attributes correctly, store routes in the three-table RIB, and select the best path via the full 9-step decision process.
**Verified:** 2026-03-19
**Status:** passed
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | UPDATE bytes with ORIGIN/AS_PATH/NEXT_HOP parse to typed PathAttribute variants | VERIFIED | `parse_update()` in `update.rs` dispatches all 8 attribute type codes to typed parsers; test `parse_well_formed_update_mandatory_attrs` passes |
| 2 | Malformed ORIGIN or AS_PATH returns UpdateParseError::SessionReset | VERIFIED | `parse_origin()` and `parse_as_path()` return `SessionReset(NotificationMessage{error_code:3,...})`; tests `parse_malformed_origin_returns_session_reset` and `parse_malformed_as_path_returns_session_reset` pass |
| 3 | Malformed optional-transitive attribute returns UpdateParseError::TreatAsWithdraw | VERIFIED | Unknown optional+transitive flag combo hits `return Err(UpdateParseError::TreatAsWithdraw)` at `update.rs:311`; test `parse_unknown_optional_transitive_returns_treat_as_withdraw` passes |
| 4 | Malformed optional-non-transitive attribute returns UpdateParseError::AttributeDiscard | VERIFIED | Unknown optional+non-transitive hits `return Err(UpdateParseError::AttributeDiscard)` at `update.rs:313`; test `parse_unknown_optional_non_transitive_returns_attribute_discard` passes |
| 5 | COMMUNITY attribute parses to Vec<u32> including well-known values | VERIFIED | `parse_community()` returns `PathAttribute::Community(Vec<u32>)`; `community::NO_EXPORT = 0xFFFF_FF01` defined; tests `parse_no_export_community` and `community_constants_are_correct` pass |
| 6 | Truncated UPDATE bytes return Err, never panic | VERIFIED | All slice accesses use `.get()`, `try_into()`, bounds checks; test `parse_truncated_bytes_returns_err_no_panic` passes; all 114 tests pass |
| 7 | Zero unwrap/expect calls in src/bgp/attributes.rs and src/bgp/update.rs (production code) | VERIFIED | grep confirms all `unwrap`/`expect` in those files are inside `#[cfg(test)]` blocks only |
| 8 | AdjRibIn stores routes per-peer keyed by SocketAddr — two peers' tables are independent | VERIFIED | `adj_rib_in.rs`: `tables: HashMap<SocketAddr, HashMap<(Ipv4Addr, u8), Route>>`; test `two_peers_same_prefix_returns_two_routes` and `peer_routes_returns_only_own_routes` pass |
| 9 | Withdrawal from AdjRibIn removes the complete route entry including all stored attributes | VERIFIED | `withdraw()` calls `peer_table.remove(&(prefix.network(), prefix.prefix()))`; test `withdraw_removes_complete_entry` passes |
| 10 | LocRib holds exactly one Route per prefix (the current best-path) | VERIFIED | `loc_rib.rs`: `table: HashMap<Ipv4Network, Route>`; `insert_best_replaces_existing` confirms single entry; `best_for_prefix` returns `Option<&Route>` |
| 11 | AdjRibOut stores routes per-peer, separate from AdjRibIn and LocRib | VERIFIED | `adj_rib_out.rs` is an independent struct with `HashMap<SocketAddr, Vec<Route>>`; owned separately in `RibManager` |
| 12 | Route struct carries all required fields | VERIFIED | `Route` in `types.rs` has: `prefix`, `attributes: Vec<PathAttribute>`, `source: RouteSource`, `peer_info: PeerInfo`, `received_at: Instant`; `PeerInfo` carries `bgp_id` |
| 13 | compare_routes(a, b) returns Greater when a should be preferred over b | VERIFIED | `compare_routes()` in `select.rs` chains 9 steps; returns `Ordering::Greater` when `a` wins; test `step1_higher_local_pref_wins` passes |
| 14 | Step 1: higher LOCAL_PREF wins (iBGP-only; eBGP routes always use 100) | VERIFIED | `step_local_pref()` calls `route.local_pref()` which returns 100 for eBGP unconditionally; tests `step1_higher_local_pref_wins` and `step1_ebgp_treated_as_100_falls_through` pass |
| 15 | Step 2: shorter AS_PATH wins (AS_SEQUENCE count only; AS_SET counts as 1) | VERIFIED | `step_as_path_length()` uses `as_path_length()` which counts each Set as 1; tests `step2_shorter_as_path_wins`, `step2_as_set_counts_as_1`, `step2_mixed_sequence_and_set_length` pass |
| 16 | Step 3: lower ORIGIN wins (IGP=0 < EGP=1 < INCOMPLETE=2) | VERIFIED | `step_origin()` reverses Origin Ord comparison; `Origin` derives `PartialOrd, Ord` with IGP=0; tests `step3_igp_beats_egp`, `step3_egp_beats_incomplete` pass |
| 17 | Step 4: lower MED wins ONLY when routes share the same neighboring AS | VERIFIED | `step_med()` checks `neighboring_as()` equality before comparing; test `step4_lower_med_wins_same_as` passes |
| 18 | Step 4: MED step is skipped entirely when routes have different neighboring ASes | VERIFIED | `step_med()` returns `None` when AS mismatch; test `step4_med_skipped_different_as` shows Equal result (no MED discrimination) |
| 19 | Step 5: eBGP route wins over iBGP route | VERIFIED | `step_ebgp_over_ibgp()` returns `Greater` for eBGP vs iBGP; test `step5_ebgp_beats_ibgp` passes |
| 20 | Steps 7-9 tiebreakers: oldest route, lowest BGP ID, lowest peer IP | VERIFIED | `step_oldest_route()`, `step_bgp_id()`, `step_peer_ip()` all implemented and tested: `step7_older_route_wins`, `step8_lower_bgp_id_wins`, `step9_lower_peer_ip_wins` all pass |
| 21 | select_best() returns the single winning route from a slice of candidates | VERIFIED | `select_best()` uses `iter().max_by(compare_routes)`; tests `select_best_single_route`, `select_best_three_routes_picks_highest_local_pref`, `select_best_equal_routes_returns_deterministic` pass |
| 22 | RibManager is a Tokio actor that owns all three RIB tables and receives RibCommand via mpsc | VERIFIED | `manager.rs`: `RibManager` owns `adj_rib_in`, `loc_rib`, `adj_rib_out`; `run()` is `async fn` polling `rx: mpsc::Receiver<RibCommand>` |
| 23 | UpdateReceived command causes AdjRibIn insert + decision process run + LocRib update | VERIFIED | `handle_update()` inserts to `adj_rib_in`, calls `select_best()`, then `loc_rib.insert_best()` or `loc_rib.remove()`; test `handle_update_inserts_into_adj_rib_in_and_loc_rib` passes |
| 24 | PeerDown command removes all routes for that peer from AdjRibIn and re-runs decision for affected prefixes | VERIFIED | `handle_peer_down()` collects affected prefixes, calls `adj_rib_in.remove_peer()`, re-runs `select_best()` per prefix; tests `handle_peer_down_clears_adj_rib_in_for_downed_peer` and `handle_peer_down_with_two_peers_keeps_remaining_peer_route` pass |
| 25 | Session task forwards ParsedUpdate (not Vec<u8>) to RIB manager via RibCommand::UpdateReceived | VERIFIED | `session.rs:292-305`: `parse_update(&payload, ...)` called on `BgpMessage::Update`; on `Ok(parsed)` sends `RibCommand::UpdateReceived { update: parsed.clone(), ... }` |
| 26 | Multiple NLRI with identical path attributes are packed into a single outbound UPDATE | VERIFIED | `pack_updates()` in `manager.rs` groups by `encode_attr_key()`; test `pack_updates_three_routes_identical_attrs_produces_one_update` verifies 3 routes → 1 UPDATE |

**Score:** 26/26 truths verified

---

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/bgp/attributes.rs` | PathAttribute enum, AttrFlags, attr_type constants, community constants, UpdateParseError | VERIFIED | 157 lines; exports all required types; substantive implementation with 5 unit tests |
| `src/bgp/update.rs` | parse_update(), encode_update(), ParsedUpdate struct | VERIFIED | 741 lines; full TLV loop parser with RFC 7606 error handling; 13 unit tests |
| `src/rib/types.rs` | Route, RouteSource, PeerInfo structs | VERIFIED | 228 lines; Route has all required fields; convenience methods local_pref(), med(), neighboring_as(); 10 unit tests |
| `src/rib/adj_rib_in.rs` | AdjRibIn: insert, withdraw, routes_for_prefix, peer_routes | VERIFIED | 186 lines; HashMap-backed per-peer table; 7 unit tests |
| `src/rib/loc_rib.rs` | LocRib: insert_best, remove, best_for_prefix, all_routes | VERIFIED | 114 lines; single-route-per-prefix HashMap; 5 unit tests |
| `src/rib/adj_rib_out.rs` | AdjRibOut: set_routes, get_routes, remove_peer | VERIFIED | 104 lines; per-peer Vec<Route>; 5 unit tests |
| `src/decision/select.rs` | compare_routes, select_best, all nine step functions | VERIFIED | 404 lines; all 9 steps as named private functions; 16 unit tests |
| `src/rib/manager.rs` | RibManager struct, RibCommand enum, run() async fn | VERIFIED | 328 lines; Tokio actor with mpsc channel; pack_updates(); 6 unit tests |

---

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/bgp/update.rs` | `src/bgp/attributes.rs` | `use crate::bgp::attributes` | WIRED | Line 3: `use crate::bgp::attributes::{AttrFlags, AsPath, AsPathSegment, Origin, PathAttribute, UpdateParseError, attr_type, community}` |
| `src/rib/types.rs` | `src/bgp/attributes.rs` | `use crate::bgp::attributes` | WIRED | Line 4: `use crate::bgp::attributes::{PathAttribute, AsPath, AsPathSegment, Origin}` |
| `src/rib/adj_rib_in.rs` | `std::collections::HashMap` | per-peer prefix table | WIRED | Line 1: `use std::collections::HashMap`; used as `HashMap<SocketAddr, HashMap<(Ipv4Addr, u8), Route>>` |
| `src/decision/select.rs` | `src/rib/types.rs` | Route struct for comparison | WIRED | Line 2: `use crate::rib::types::Route` |
| `src/rib/manager.rs` | `src/decision/select.rs` | `select_best()` called after AdjRibIn changes | WIRED | Line 9: `use crate::decision::select_best`; called at lines 80, 101, 122 |
| `src/session.rs` | `src/rib/manager.rs` | `RibCommand::UpdateReceived` sent on every parsed UPDATE | WIRED | Lines 13-14: imports `RibCommand`; line 299: `rib_tx.try_send(RibCommand::UpdateReceived { ... })` |
| `src/bgp/update.rs` | `src/session.rs` | `parse_update` called in UPDATE message handler | WIRED | `session.rs` line 11: `use crate::bgp::update::{parse_update, ParsedUpdate}`; line 294: `match parse_update(&payload, session_state.peer_is_ibgp)` |

---

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| RTE-01 | 02-01 | Router parses UPDATE messages with all mandatory path attributes (ORIGIN, AS_PATH, NEXT_HOP) | SATISFIED | `parse_update()` handles all three; test `parse_well_formed_update_mandatory_attrs` |
| RTE-02 | 02-01 | Router handles well-known discretionary attributes (LOCAL_PREF, ATOMIC_AGGREGATE) | SATISFIED | `parse_local_pref()` and `parse_atomic_aggregate()` implemented; test `parse_local_pref_and_atomic_aggregate` |
| RTE-03 | 02-01 | Router handles optional attributes (MED, COMMUNITY, AGGREGATOR) | SATISFIED | `parse_med()`, `parse_community()`, `parse_aggregator()` implemented; test `parse_med_community_aggregator` |
| RTE-04 | 02-01 | Router implements RFC 7606 error handling (treat-as-withdraw, not session reset) | SATISFIED | `UpdateParseError` enum with three variants; all attribute parsers return appropriate variant; `session.rs` handles all three variants |
| RTE-05 | 02-02 | Router maintains three-table RIB (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) | SATISFIED | Three independent structs in `src/rib/`; `RibManager` owns all three |
| RTE-06 | 02-03 | Router implements full 9-step BGP path selection algorithm (RFC 4271 §9.1) | SATISFIED | `compare_routes()` chains all 9 steps; `select_best()` uses it; 13+ unit tests |
| RTE-07 | 02-03 | Router correctly compares MED only within same neighboring AS | SATISFIED | `step_med()` guards on `neighboring_as()` equality; test `step4_med_skipped_different_as` |
| RTE-08 | 02-04 | Router generates UPDATE messages with proper NLRI packing | SATISFIED | `pack_updates()` groups by attribute fingerprint; test `pack_updates_three_routes_identical_attrs_produces_one_update` |
| RTE-09 | 02-01 | Router handles BGP communities (RFC 1997) — match, set, propagate | SATISFIED | `PathAttribute::Community(Vec<u32>)`; well-known constants `NO_EXPORT`, `NO_ADVERTISE`, `NO_EXPORT_SUBCONFED` defined; parse and encode round-trip verified |
| TST-02 | 02-03, 02-04 | Unit tests cover path selection algorithm (all 9 steps) | SATISFIED | 16 tests in `decision::select::tests` covering all 9 steps explicitly; all pass |
| TST-03 | 02-01, 02-04 | Unit tests cover UPDATE message parsing including malformed attributes | SATISFIED | 13 tests in `bgp::update::tests`; covers all attribute types, all 3 RFC 7606 error paths, truncated bytes, round-trip |

---

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| `src/rib/adj_rib_in.rs` | 53 | `.expect("stored key is always a valid prefix")` in production code | Info | Structural invariant — keys are always written via `insert()` which enforces valid prefixes at `Ipv4Network::new(addr, prefix_len)`. Cannot trigger from external input. Not a zero-panic violation per plan scope (plan 01 scopes this rule to `attributes.rs` and `update.rs`). |

No blocker or warning anti-patterns found. No TODO/FIXME/PLACEHOLDER comments in any phase-2 files. No empty implementations. All functions have real logic.

---

### Human Verification Required

#### 1. FRR Integration — Live UPDATE Receipt

**Test:** Start FRR in Containerlab with a simple eBGP peer config pointing at the router; establish the session; have FRR advertise one or more prefixes.
**Expected:** Router's RibManager receives `RibCommand::UpdateReceived`, stores the route in AdjRibIn and LocRib, and selects it as best path. No panics or session resets for well-formed FRR announcements.
**Why human:** Requires running containers; cannot verify actual TCP wire behavior or FRR's exact UPDATE byte layout programmatically.

---

### Summary

All 26 must-have truths are verified against the actual codebase. Every required artifact exists, is substantive (no stubs), and is correctly wired. All 11 required requirements (RTE-01 through RTE-09, TST-02, TST-03) are satisfied with concrete implementation evidence.

The full `cargo test --lib` run produced 114 passing tests, 0 failures. The pipeline is complete end-to-end: FRR-sourced UPDATE bytes flow from `session.rs` → `parse_update()` → `RibCommand::UpdateReceived` → `RibManager::handle_update()` → `AdjRibIn` insert → `select_best()` → `LocRib`. Outbound NLRI packing via `pack_updates()` is implemented and tested.

The single `expect` in production code in `adj_rib_in.rs:53` is a structural invariant that cannot be triggered by external input; it is not a zero-panic violation per plan scope.

---

_Verified: 2026-03-19_
_Verifier: Claude (gsd-verifier)_
