---
phase: 03-policy-engine
verified: 2026-03-19T00:00:00Z
status: passed
score: 12/12 must-haves verified
re_verification: false
---

# Phase 3: Policy Engine Verification Report

**Phase Goal:** Filter and transform routes through prefix lists and route maps so FRR's RFC 8212 enforcement is satisfied and real ISP policy can be expressed.
**Verified:** 2026-03-19
**Status:** PASSED
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

#### Plan 01 Truths

| #  | Truth                                                                                                       | Status     | Evidence                                                                                            |
|----|-------------------------------------------------------------------------------------------------------------|------------|-----------------------------------------------------------------------------------------------------|
| 1  | A prefix list entry with ge/le permits or denies a route prefix by length range                             | VERIFIED   | `entry_matches` in prefix_list.rs lines 5-16 implements ge/le range logic; 5 dedicated tests pass  |
| 2  | A prefix list entry with neither ge nor le matches only the exact prefix length                             | VERIFIED   | `(None, None) => plen == entry.prefix.prefix()` at line 12; test `exact_match_same_prefix_length`  |
| 3  | A route map evaluates entries in seq order, applies set actions on first match, default deny                | VERIFIED   | `evaluate_route_map` sorts by seq, returns None on no match; `seq_order_deny_fires_before_permit`   |
| 4  | eBGP routes are rejected by apply_inbound when the peer has no inbound route map (RFC 8212)                 | VERIFIED   | `apply_inbound` lines 44-46; test `apply_inbound_ebgp_no_policy_rejected`                          |
| 5  | iBGP routes pass through apply_inbound when the peer has no policy configured                               | VERIFIED   | `apply_inbound` lines 48-50; test `apply_inbound_ibgp_no_policy_passes_through`                    |
| 6  | eBGP routes are rejected by apply_outbound when the peer has no outbound route map (RFC 8212)               | VERIFIED   | `apply_outbound` lines 62-64; test `apply_outbound_ebgp_no_policy_rejected`                        |
| 7  | Set actions (local-pref, community add/remove/replace, next-hop, MED) mutate a clone, not the original route | VERIFIED  | `apply_set_actions` operates on `&mut Vec<PathAttribute>` passed from cloned route; test `set_actions_apply_to_clone_original_unchanged` |

#### Plan 02 Truths

| #  | Truth                                                                                                        | Status     | Evidence                                                                                                      |
|----|--------------------------------------------------------------------------------------------------------------|------------|---------------------------------------------------------------------------------------------------------------|
| 8  | RibManager calls apply_inbound on every received NLRI before inserting into Adj-RIB-In                       | VERIFIED   | manager.rs lines 134-147: `policy::apply_inbound` called in NLRI loop with `continue` on None                |
| 9  | RibManager populates Adj-RIB-Out from Loc-RIB via apply_outbound after each Loc-RIB change                   | VERIFIED   | `populate_adj_rib_out` at lines 95-108 called at end of `handle_update` (line 160) and `handle_peer_down` (line 185) |
| 10 | eBGP routes without inbound policy are silently dropped (never reach Adj-RIB-In)                              | VERIFIED   | test `handle_update_ebgp_no_policy_rejected`: adj_rib_in empty after eBGP route with no policy               |
| 11 | eBGP outbound routes without outbound policy are silently dropped (never reach Adj-RIB-Out)                   | VERIFIED   | test `populate_adj_rib_out_ebgp_no_policy_excluded`: adj_rib_out empty for eBGP peer with no outbound policy  |
| 12 | labs/frr/frr.conf no longer contains 'no bgp ebgp-requires-policy'                                           | VERIFIED   | frr.conf contains only Phase 3+ config; `no bgp ebgp-requires-policy` line is absent                        |

**Score:** 12/12 truths verified

---

### Required Artifacts

| Artifact                        | Expected                                                                  | Status     | Details                                                                              |
|---------------------------------|---------------------------------------------------------------------------|------------|--------------------------------------------------------------------------------------|
| `src/policy/prefix_list.rs`     | PrefixListEntry, PolicyAction, entry_matches, evaluate_prefix_list        | VERIFIED   | All 4 exports present; 10 tests; functions are substantive (not stubs)               |
| `src/policy/route_map.rs`       | MatchClause, SetAction, RouteMapEntry, evaluate_route_map                 | VERIFIED   | All present (types from config/types.rs, function defined line 97); 16 tests         |
| `src/policy/mod.rs`             | PolicyDb, PeerPolicyConfig, apply_inbound, apply_outbound                 | VERIFIED   | All 4 exports present; substantive implementations; 8 tests                          |
| `src/config/types.rs`           | PrefixList, RouteMap added to RouterConfig; inbound/outbound_route_map on PeerConfig | VERIFIED | Lines 13-16 (RouterConfig), lines 30-31 (PeerConfig); 7 new tests covering TOML deserialization |
| `src/lib.rs`                    | `pub mod policy` declared                                                 | VERIFIED   | Line 4: `pub mod policy;`                                                            |
| `src/rib/manager.rs`            | config/policy_db fields; apply_inbound in handle_update; populate_adj_rib_out | VERIFIED | Lines 35-36 (fields); line 144 (apply_inbound); lines 95-108 (populate_adj_rib_out); 7 new RFC 8212 tests |
| `labs/frr/frr.conf`             | FRR config with RFC 8212 workaround removed                               | VERIFIED   | `neighbor 10.0.0.2 remote-as 65000` present; no `ebgp-requires-policy` anywhere     |

---

### Key Link Verification

#### Plan 01 Key Links

| From                       | To                          | Via                                                                              | Status  | Details                                                                                |
|----------------------------|-----------------------------|----------------------------------------------------------------------------------|---------|----------------------------------------------------------------------------------------|
| `src/policy/mod.rs`        | `src/policy/prefix_list.rs` | `evaluate_prefix_list` called from `entry_matches_route` MatchClause::PrefixList | WIRED   | route_map.rs line 3 imports `evaluate_prefix_list`; called at line 18                 |
| `src/policy/mod.rs`        | `src/config/types.rs`       | `PolicyDb::from_config(config: &RouterConfig)` indexes prefix_lists and route_maps | WIRED  | mod.rs lines 16-24: iterates `config.prefix_lists` and `config.route_maps` into HashMaps |

#### Plan 02 Key Links

| From                    | To                      | Via                                                                                   | Status  | Details                                                                              |
|-------------------------|-------------------------|---------------------------------------------------------------------------------------|---------|--------------------------------------------------------------------------------------|
| `src/rib/manager.rs`    | `src/policy/mod.rs`     | `policy::apply_inbound` in handle_update NLRI loop; `policy::apply_outbound` in populate_adj_rib_out | WIRED | Lines 11 (import), 144 (apply_inbound), 102 (apply_outbound)        |
| `src/rib/manager.rs`    | `src/config/types.rs`   | `RibManager::new` accepts `RouterConfig`; `PolicyDb::from_config` at line 41          | WIRED   | Lines 10-11 (imports), 40 (new signature), 41 (from_config call)                    |

---

### Requirements Coverage

| Requirement | Source Plan | Description                                                              | Status    | Evidence                                                                                                       |
|-------------|-------------|--------------------------------------------------------------------------|-----------|----------------------------------------------------------------------------------------------------------------|
| POL-01      | 03-01       | Router supports prefix list filtering (inbound and outbound)             | SATISFIED | `evaluate_prefix_list` in prefix_list.rs; applied via MatchClause::PrefixList in route maps; called through apply_inbound/apply_outbound in manager.rs |
| POL-02      | 03-01       | Router supports route maps with match/set clauses                        | SATISFIED | `evaluate_route_map` with `entry_matches_route` (AND logic) and `apply_set_actions`; 16 tests across all clause/action types |
| POL-03      | 03-01, 03-02 | Router enforces RFC 8212 (no implicit eBGP route acceptance without policy) | SATISFIED | `apply_inbound`/`apply_outbound` reject eBGP with no route map; wired into RibManager; 6 integration tests verify enforcement end-to-end |
| POL-04      | 03-01       | Route maps can match on prefix-list, community, AS path                  | SATISFIED | `MatchClause::PrefixList`, `MatchClause::Community`, `MatchClause::AsPathContains` in route_map.rs; each tested |
| POL-05      | 03-01       | Route maps can set local-pref, community, next-hop, MED                  | SATISFIED | `SetAction::{LocalPref, Med, NextHop, CommunityAdd, CommunityRemove, CommunityReplace}` — 6 variants, all tested |

No orphaned requirements: REQUIREMENTS.md maps POL-01..05 to Phase 3 and all five are claimed and verified.

---

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| None | —    | No anti-patterns found in production code paths | — | — |

Notes:
- All `unwrap()` calls in policy files are inside `#[cfg(test)]` blocks (test fixtures). Production code paths use `match`, `Option` chaining, and `if let` exclusively.
- No `TODO`, `FIXME`, `placeholder`, or `return null`-equivalent stubs found in any policy or manager code.
- `src/policy/route_map.rs` stub mentioned in Plan 01 was never shipped — the final file contains the full implementation.

---

### Human Verification Required

None. All behaviors are directly unit-tested:
- Prefix list ge/le logic: covered by 10 deterministic unit tests.
- Route map seq ordering, AND clause logic, set actions: covered by 16 deterministic unit tests.
- RFC 8212 enforcement at pure-function level: 8 unit tests in mod.rs.
- RFC 8212 enforcement at RibManager integration level: 7 tests verifying adj_rib_in and adj_rib_out state.
- FRR config change: grep-verifiable (no `ebgp-requires-policy` in frr.conf).

---

### Test Count Summary

| Module                    | Tests | Minimum Required | Status |
|---------------------------|-------|------------------|--------|
| `policy::prefix_list`     | 10    | 9                | PASS   |
| `policy::route_map`       | 16    | 16               | PASS   |
| `policy` (mod.rs)         | 8     | 6                | PASS   |
| `rib::manager` (RFC 8212) | 13 total (7 new RFC 8212 tests) | 4 new RFC 8212 | PASS |

---

### Gaps Summary

No gaps. All 12 observable truths verified, all 7 required artifacts exist and are substantive, all 4 key links confirmed wired, all 5 requirements (POL-01..05) satisfied with implementation evidence.

The phase goal is fully achieved: routes are filtered through prefix lists and route maps, RFC 8212 eBGP enforcement is live in the processing pipeline (both inbound and outbound), and FRR's `no bgp ebgp-requires-policy` workaround has been removed.

---

_Verified: 2026-03-19_
_Verifier: Claude (gsd-verifier)_
