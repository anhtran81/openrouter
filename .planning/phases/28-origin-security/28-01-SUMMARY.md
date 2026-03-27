---
phase: 28-origin-security
plan: 01
subsystem: rpki
tags: [rpki, rfc6811, rfc8210, validation-state, vrp-table, route-origin-validation, decision-process]

# Dependency graph
requires:
  - phase: 27-route-leak-prevention
    provides: BgpRole config pattern used for RpkiPolicy; OTC attribute handling that RPKI builds upon
provides:
  - ValidationState enum (Valid/Invalid/NotFound) with preference() for decision tiebreaker
  - VrpTable with HashMap-based RFC 6811 validation algorithm
  - validate_ipv4 and validate_ipv6 covering-prefix scan functions
  - origin_as() free function returning last AS in last AS_SEQUENCE
  - rpki_validity field on Route and RouteV6 structs
  - step_rpki_validity tiebreaker in compare_routes after eBGP/iBGP step
  - RouterConfig::rpki_cache and PeerConfig::rpki_policy config fields
  - RpkiPolicy enum (PreferValid/RejectInvalid) with kebab-case serde
affects:
  - 28-02 (RTR client — builds RpkiManager that writes to VrpTable, sends VrpUpdate to RibManager)
  - 28-03 (re-validation, policy gate, observability — uses all types from this plan)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "HashMap<(IpAddr, u8), Vec<VrpEntry>> for O(32) per-route RPKI validation"
    - "ValidationState::preference() numeric comparison for decision tiebreaker"
    - "Free function origin_as(&[PathAttribute]) for both Route and RouteV6"

key-files:
  created:
    - src/rpki/mod.rs
    - src/rpki/types.rs
  modified:
    - src/main.rs
    - src/lib.rs
    - src/rib/types.rs
    - src/rib/manager.rs
    - src/decision/select.rs
    - src/config/types.rs
    - src/management/server.rs
    - src/config/persistence.rs
    - src/policy/mod.rs
    - src/policy/route_map.rs

key-decisions:
  - "HashMap<(Ipv4Addr/Ipv6Addr, u8), Vec<VrpEntry>> chosen over iptrie — avoids ipnet/ipnetwork type mismatch and gives O(32) covering-prefix scan per route"
  - "ValidationState derives Default=NotFound — all Route construction sites use rpki_validity: Default::default()"
  - "origin_as() is a free function on &[PathAttribute], not a method on Route — enables reuse for both Route and RouteV6"
  - "RPKI tiebreaker placed after eBGP/iBGP (step 5) and before oldest_route (step 7) per RFC 6811 §5"

patterns-established:
  - "Pattern: VRP lookup uses 0..=prefix_len range scan, checking covering prefixes at each length"
  - "Pattern: any_covering flag differentiates Invalid (VRP exists, no match) from NotFound (no covering VRP)"

requirements-completed: [RPKI-04, RPKI-06]

# Metrics
duration: 13min
completed: 2026-03-27
---

# Phase 28 Plan 01: Origin Security Types Summary

**RFC 6811 RPKI type foundation: ValidationState enum, VrpTable with HashMap-based covering-prefix algorithm, rpki_validity on Route/RouteV6, decision-process tiebreaker, and per-peer config fields**

## Performance

- **Duration:** 13 min
- **Started:** 2026-03-27T06:33:35Z
- **Completed:** 2026-03-27T06:46:52Z
- **Tasks:** 2
- **Files modified:** 16

## Accomplishments

- Created src/rpki/ module with ValidationState, VrpTable, RpkiPolicy, validate_ipv4/v6, origin_as() — 22 passing tests covering all RFC 6811 behavior
- Added rpki_validity: ValidationState field to Route and RouteV6, with all ~50+ construction sites updated across 9 files
- Inserted step_rpki_validity tiebreaker in both compare_routes and compare_routes_v6 chains (after eBGP/iBGP, before oldest_route)
- Added RouterConfig::rpki_cache and PeerConfig::rpki_policy config fields with serde defaults
- Full test suite: 607 tests passing (up from 561 baseline: +22 rpki::types, +4 decision tiebreaker, +20 updated existing tests)

## Task Commits

1. **Task 1: RPKI types module (TDD)** - `c5d4f2f7` (feat)
2. **Task 2: rpki_validity field, tiebreaker, config** - `e66a976b` (feat)

## Files Created/Modified

- `src/rpki/mod.rs` — Module declaration: pub mod types
- `src/rpki/types.rs` — ValidationState, VrpEntry, VrpTable, RpkiPolicy, validate_ipv4, validate_ipv6, origin_as, 22 tests
- `src/main.rs` — mod rpki declaration
- `src/lib.rs` — pub mod rpki declaration
- `src/rib/types.rs` — rpki_validity field on Route/RouteV6, origin_as() method, use ValidationState import
- `src/rib/manager.rs` — ~30 Route/RouteV6 construction sites updated
- `src/decision/select.rs` — step_rpki_validity, step_rpki_validity_v6, inserted in both chains, 4 new tests
- `src/config/types.rs` — RouterConfig::rpki_cache, PeerConfig::rpki_policy, RpkiPolicy import
- `src/management/server.rs` — rpki_policy: None, rpki_cache: None in struct literals
- `src/config/persistence.rs` — rpki_cache: None in test construction sites
- `src/policy/mod.rs`, `src/policy/route_map.rs` — rpki_policy: None, rpki_validity: Default::default()
- `src/rib/adj_rib_in.rs`, `src/rib/adj_rib_in_v6.rs`, `src/rib/adj_rib_out.rs`, `src/rib/adj_rib_out_v6.rs`, `src/rib/loc_rib.rs`, `src/rib/loc_rib_v6.rs` — rpki_validity: Default::default() in test helpers

## Decisions Made

- HashMap-based VRP table (not iptrie) — avoids ipnetwork/ipnet type mismatch; O(32) covering-prefix scan is correct and sufficient
- serde_json not available; used toml crate for RpkiPolicy serde roundtrip tests
- RPKI step 6.5 placed between step_ebgp_over_ibgp (5) and step_oldest_route (7) per RFC 6811 §5

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added pub mod rpki to src/lib.rs (not just src/main.rs)**
- **Found during:** Task 1 (running cargo test --lib)
- **Issue:** cargo test --lib only discovers tests through lib.rs; mod rpki in main.rs is for the binary crate but lib crate tests needed lib.rs declaration
- **Fix:** Added `pub mod rpki;` to src/lib.rs
- **Files modified:** src/lib.rs
- **Verification:** cargo test --lib -- rpki ran 22 tests
- **Committed in:** c5d4f2f7

**2. [Rule 3 - Blocking] Used toml instead of serde_json for RpkiPolicy serde tests**
- **Found during:** Task 1 (compilation)
- **Issue:** serde_json not in Cargo.toml dev-dependencies; test used it
- **Fix:** Rewrote serde roundtrip tests using toml (already in Cargo.toml)
- **Files modified:** src/rpki/types.rs
- **Verification:** rpki_policy_serde_roundtrip_* tests pass
- **Committed in:** c5d4f2f7

---

**Total deviations:** 2 auto-fixed (both Rule 3 — blocking)
**Impact on plan:** Both fixes necessary to make tests run. No scope creep.

## Issues Encountered

- `gr_state::tests::detect_restart_returns_true_when_file_exists` flaked once during full test run; verified pre-existing flaky test (file race condition), not related to our changes. Passes on re-run.

## Next Phase Readiness

- Plan 28-02 (RTR client): VrpTable type ready, insert_v4/insert_v6/remove_v4/remove_v6/clear methods all implemented. RpkiManager can populate the table and send RibCommand::RpkiVrpUpdate.
- Plan 28-03 (re-validation/policy): rpki_validity field on Route/RouteV6 ready for batch revalidation. RpkiPolicy on PeerConfig ready for reject-invalid gate.
- Blocker resolved: batch re-validation design confirmed — scan all Adj-RIB-In on VRP EoD (per research recommendation).

---
*Phase: 28-origin-security*
*Completed: 2026-03-27*
