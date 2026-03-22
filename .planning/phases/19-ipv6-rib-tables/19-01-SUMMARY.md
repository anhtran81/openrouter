---
phase: 19-ipv6-rib-tables
plan: "01"
subsystem: rib
tags: [ipv6, rib, data-structures, decision-process]
dependency_graph:
  requires: [Phase 17 MP codec, Phase 18 capability negotiation]
  provides: [RouteV6 type, AdjRibInV6, LocRibV6, AdjRibOutV6, select_best_v6, RibManager V6 fields]
  affects: [src/rib/types.rs, src/rib/adj_rib_in_v6.rs, src/rib/loc_rib_v6.rs, src/rib/adj_rib_out_v6.rs, src/rib/mod.rs, src/decision/select.rs, src/decision/mod.rs, src/rib/manager.rs]
tech_stack:
  added: []
  patterns: [additive parallel V6 structs, mirror IPv4 API exactly]
key_files:
  created:
    - src/rib/adj_rib_in_v6.rs
    - src/rib/loc_rib_v6.rs
    - src/rib/adj_rib_out_v6.rs
  modified:
    - src/rib/types.rs
    - src/rib/mod.rs
    - src/decision/select.rs
    - src/decision/mod.rs
    - src/rib/manager.rs
decisions:
  - "RouteV6.next_hop_v6() extracts from MpReachNlri.next_hop_global (IPv4 uses PathAttribute::NextHop)"
  - "Additive parallel V6 structs pattern — all existing IPv4 test suite (386 tests) untouched"
metrics:
  duration: 4m
  completed: "2026-03-22"
  tasks_completed: 2
  files_modified: 8
  tests_added: 51
requirements: [RIB-01, RIB-02]
---

# Phase 19 Plan 01: IPv6 RIB Data Structures Summary

**One-liner:** Parallel IPv6 RIB data layer (RouteV6, three V6 RIB tables, select_best_v6) with full API parity to IPv4 counterparts and 9-step BGP decision process.

## What Was Built

### Task 1: RouteV6 and three V6 RIB structs

**RouteV6** (`src/rib/types.rs`) mirrors `Route` with `Ipv6Network` prefix. Accessor methods: `local_pref()`, `med()`, `next_hop_v6()` (extracts from `MpReachNlri` rather than `NextHop`), `origin()`, `as_path()`, `neighboring_as()`. Added `use Ipv6Addr` and `use Ipv6Network` imports.

**AdjRibInV6** (`src/rib/adj_rib_in_v6.rs`) — per-peer IPv6 received routes. Inner key `(Ipv6Addr, u8)`. Full API: `insert`, `withdraw`, `routes_for_prefix`, `peer_routes`, `remove_peer`, `mark_peer_stale`, `clear_peer_stale`, `stale_count_for_peer`, `all_routes_cloned`. GR stale marking fully implemented.

**LocRibV6** (`src/rib/loc_rib_v6.rs`) — best-path IPv6 routes keyed by `Ipv6Network`. API: `insert_best`, `remove`, `best_for_prefix`, `all_routes`, `clear`.

**AdjRibOutV6** (`src/rib/adj_rib_out_v6.rs`) — per-peer IPv6 outbound routes. API: `set_routes`, `get_routes`, `remove_peer`.

**mod.rs** updated with new module declarations and pub use re-exports for all V6 types.

### Task 2: select_best_v6 and RibManager V6 fields

**select_best_v6 / compare_routes_v6** (`src/decision/select.rs`) — 9-step BGP path selection identical to IPv4 counterpart, operating on `RouteV6`. Step functions: `step_local_pref_v6`, `step_as_path_length_v6`, `step_origin_v6`, `step_med_v6`, `step_ebgp_over_ibgp_v6`, `step_oldest_route_v6`, `step_bgp_id_v6`, `step_peer_ip_v6`. Includes `effective_bgp_id_v6` with `ORIGINATOR_ID` support.

**decision/mod.rs** updated to re-export `compare_routes_v6` and `select_best_v6`.

**RibManager** (`src/rib/manager.rs`) has three new fields: `adj_rib_in_v6: AdjRibInV6`, `loc_rib_v6: LocRibV6`, `adj_rib_out_v6: AdjRibOutV6` — all initialized to empty in `new()`.

## Test Results

| Scope | Count | Result |
|-------|-------|--------|
| V6 types tests (RouteV6 accessors) | 11 | Pass |
| AdjRibInV6 tests | 14 | Pass |
| LocRibV6 tests | 6 | Pass |
| AdjRibOutV6 tests | 5 | Pass |
| select_best_v6 decision tests | 4 | Pass |
| Existing IPv4 regression | 386 | Pass |
| **Total** | **426** | **All pass** |

## Acceptance Criteria Verification

- `grep -q "pub struct RouteV6" src/rib/types.rs` — PASS
- `grep -q "pub struct AdjRibInV6" src/rib/adj_rib_in_v6.rs` — PASS
- `grep -q "pub struct LocRibV6" src/rib/loc_rib_v6.rs` — PASS
- `grep -q "pub struct AdjRibOutV6" src/rib/adj_rib_out_v6.rs` — PASS
- `grep -q "pub use types::RouteV6" src/rib/mod.rs` — PASS
- `grep -q "pub use adj_rib_in_v6::AdjRibInV6" src/rib/mod.rs` — PASS
- `grep -q "mark_peer_stale" src/rib/adj_rib_in_v6.rs` — PASS
- `grep -q "all_routes_cloned" src/rib/adj_rib_in_v6.rs` — PASS
- `grep -q "pub fn select_best_v6" src/decision/select.rs` — PASS
- `grep -q "pub fn compare_routes_v6" src/decision/select.rs` — PASS
- `grep -q "adj_rib_in_v6: AdjRibInV6" src/rib/manager.rs` — PASS
- `grep -q "loc_rib_v6: LocRibV6" src/rib/manager.rs` — PASS
- `grep -q "adj_rib_out_v6: AdjRibOutV6" src/rib/manager.rs` — PASS
- `cargo build 2>&1 | grep "^error" | wc -l` == 0 — PASS

## Commits

| Task | Hash | Description |
|------|------|-------------|
| Task 1 | 3f7c860 | feat(19-01): add RouteV6, AdjRibInV6, LocRibV6, AdjRibOutV6 with unit tests |
| Task 2 | 58ca83f | feat(19-01): add select_best_v6 and wire V6 RIB fields into RibManager |

## Deviations from Plan

None — plan executed exactly as written.

## Self-Check: PASSED
