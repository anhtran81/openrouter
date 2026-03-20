---
phase: 06-ibgp-peering
verified: 2026-03-19T00:00:00Z
status: passed
score: 7/7 must-haves verified
re_verification: false
---

# Phase 6: iBGP Peering Verification Report

**Phase Goal:** Exchange routes with internal AS peers correctly — no AS path modification, LOCAL_PREF propagated within the AS, next-hop-self applied so iBGP-learned routes reach the FIB.
**Verified:** 2026-03-19
**Status:** PASSED
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | eBGP-learned routes entering Loc-RIB carry LOCAL_PREF=100 as an explicit PathAttribute | VERIFIED | `normalize_local_pref` at manager.rs:323 strips any peer-sent LOCAL_PREF and pushes `LocalPref(100)` for eBGP sources; called in `handle_update` at line 225 before `adj_rib_in.insert`. Four dedicated unit tests at lines 1466–1531 cover all cases. |
| 2 | iBGP-learned routes propagate their existing LOCAL_PREF unchanged through the pipeline | VERIFIED | `normalize_local_pref` returns iBGP routes untouched (only the `is_ebgp()` branch modifies attributes). `apply_ibgp_outbound_attrs` also leaves LOCAL_PREF alone. Tests `normalize_local_pref_ibgp_preserves_value` and `normalize_local_pref_ibgp_no_addition_when_absent` confirm both cases. |
| 3 | iBGP outbound advertisements do not modify AS_PATH | VERIFIED | `apply_ibgp_outbound_attrs` (manager.rs:337) only iterates attributes to rewrite `PathAttribute::NextHop`; it has no AS_PATH match arm and does not call any AS prepend logic. Test `apply_ibgp_outbound_attrs_preserves_as_path` verifies AS_PATH `[65001, 65002]` survives outbound transformation unchanged. |
| 4 | iBGP outbound advertisements rewrite NEXT_HOP to the local interface address (next-hop-self) | VERIFIED | `apply_ibgp_outbound_attrs` rewrites existing `NextHop` in-place or pushes a new one when absent, using `local_address` resolved by `local_address_for_peer`. Called in the `else` branch of `populate_adj_rib_out` at line 154. Tests `apply_ibgp_outbound_attrs_rewrites_next_hop` and `apply_ibgp_outbound_attrs_adds_next_hop_when_absent` confirm both paths. |
| 5 | iBGP-learned routes are not readvertised to other iBGP peers (split horizon) | VERIFIED | Guard at manager.rs:144-147: `if !peer_policy.is_ebgp && matches!(best_route.source, RouteSource::Ibgp { .. }) { continue; }`. Test `ibgp_split_horizon_not_readvertised_to_ibgp_peer` inserts an iBGP-sourced route and asserts `adj_rib_out` for an iBGP peer is empty. Counter-test `ibgp_learned_route_readvertised_to_ebgp_peer` confirms eBGP peers do receive iBGP-learned routes. |
| 6 | eBGP outbound advertisements strip LOCAL_PREF before sending | VERIFIED | `apply_ebgp_outbound_attrs` (manager.rs:388-389) calls `route.attributes.retain(|a| !matches!(a, PathAttribute::LocalPref(_)))` as its last step. Test `apply_ebgp_outbound_attrs_strips_local_pref` asserts no `LocalPref` attribute remains after outbound processing. |
| 7 | Containerlab topology has frr-3 iBGP peer wired end-to-end (topology + config + openrouter.toml) | VERIFIED | `labs/topology.clab.yml` includes frr-3 node with bind mounts for frr.conf and daemons, and an `openrouter:eth3 <-> frr-3:eth1` link. `labs/openrouter.toml` has peer `address="10.0.0.9"`, `remote_as=65000`, `local_address="10.0.0.10"`, and `connected_prefixes` includes `10.0.0.8/30`. `labs/frr-3/frr.conf` peers with `10.0.0.10` as `remote-as 65000` and advertises `10.102.0.0/24`. |

**Score:** 7/7 truths verified

---

## Required Artifacts

### Plan 01 (src/rib/manager.rs)

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/rib/manager.rs` | `fn normalize_local_pref` | VERIFIED | Line 323; substantive 6-line implementation using `is_ebgp()` + `retain` + `push`. |
| `src/rib/manager.rs` | `fn apply_ibgp_outbound_attrs` | VERIFIED | Line 337; substantive 13-line implementation with next-hop rewrite loop. |
| `src/rib/manager.rs` | iBGP split horizon in `populate_adj_rib_out` | VERIFIED | Line 144-147; guard using `!peer_policy.is_ebgp && matches!(RouteSource::Ibgp)`. |
| `src/rib/manager.rs` | LOCAL_PREF strip in `apply_ebgp_outbound_attrs` | VERIFIED | Line 388-389; `retain` call strips `LocalPref` before returning. |
| `src/rib/manager.rs` | 12 new unit tests | VERIFIED | Tests at lines 1466–1803; `cargo test --lib` reports 200 passed, 0 failed. |

### Plan 02 (Containerlab topology)

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `labs/topology.clab.yml` | frr-3 node + eth3 link | VERIFIED | Lines 29-34 define frr-3 node; line 39 defines `openrouter:eth3 <-> frr-3:eth1`. Topology name is `openrouter-phase6`. |
| `labs/openrouter.toml` | iBGP peer 10.0.0.9 + 10.0.0.8/30 prefix | VERIFIED | Third `[[peers]]` entry: `address="10.0.0.9"`, `remote_as=65000`, `local_address="10.0.0.10"`. `connected_prefixes` includes `10.0.0.8/30`. |
| `labs/frr-3/frr.conf` | FRR iBGP config AS 65000 | VERIFIED | `router bgp 65000`, `bgp router-id 192.168.0.13`, `neighbor 10.0.0.10 remote-as 65000`, `network 10.102.0.0/24`. |
| `labs/frr-3/daemons` | bgpd=yes | VERIFIED | `bgpd=yes`, `zebra=yes`, `staticd=yes` — mirrors existing frr-1/frr-2 pattern. |

---

## Key Link Verification

### Plan 01 Key Links

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `handle_update` | `normalize_local_pref` | call after `apply_inbound`, before `adj_rib_in.insert` | WIRED | Line 225: `let route = normalize_local_pref(route);` immediately precedes `adj_rib_in.insert` at line 226. |
| `populate_adj_rib_out` | `apply_ibgp_outbound_attrs` | `else` branch for iBGP peers | WIRED | Lines 152-155: `else { let local_address = self.local_address_for_peer(peer_addr); apply_ibgp_outbound_attrs(out_route, local_address) }`. |
| `populate_adj_rib_out` | split horizon check (`RouteSource::Ibgp` continue) | guard before `apply_outbound` | WIRED | Lines 144-147: guard runs before `policy::apply_outbound`, preventing unnecessary policy evaluation on skipped routes. |

### Plan 02 Key Links

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `labs/topology.clab.yml` | `labs/frr-3/frr.conf` | bind mount | WIRED | Line 33: `- ./frr-3/frr.conf:/etc/frr/frr.conf:ro`. |
| `labs/openrouter.toml` peers[2] | frr-3 at 10.0.0.9 | `address = "10.0.0.9"`, `remote_as = 65000` | WIRED | Lines 24-28 of openrouter.toml confirm peer address, AS, and local_address=10.0.0.10. |

---

## Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|----------|
| IBG-01 | 06-01, 06-02 | Router peers with internal AS neighbors | SATISFIED | iBGP split horizon implemented (manager.rs:144-147). frr-3 topology provides the actual iBGP peer configuration at the Containerlab level. |
| IBG-02 | 06-01 | Router does not prepend AS_PATH for iBGP advertisements | SATISFIED | `apply_ibgp_outbound_attrs` has no AS_PATH modification. Unit test `apply_ibgp_outbound_attrs_preserves_as_path` explicitly verifies this. |
| IBG-03 | 06-01, 06-02 | Router implements next-hop-self for iBGP peers | SATISFIED | `apply_ibgp_outbound_attrs` rewrites NEXT_HOP to `local_address_for_peer` result. openrouter.toml peer entry has `local_address="10.0.0.10"` enabling FIB-reachable next-hop for frr-3 routes. |
| IBG-04 | 06-01 | Router propagates LOCAL_PREF within the AS | SATISFIED | `normalize_local_pref` adds LOCAL_PREF=100 for eBGP inbound; iBGP routes pass through with existing value. `apply_ibgp_outbound_attrs` preserves LOCAL_PREF. `apply_ebgp_outbound_attrs` strips it. Test `ibgp_outbound_includes_local_pref_attribute` validates end-to-end. |

All four IBG requirements are satisfied. No orphaned requirements found — REQUIREMENTS.md traceability table maps IBG-01..04 exactly to Phase 6.

---

## Anti-Patterns Found

None. Grep for `TODO`, `FIXME`, `XXX`, `HACK`, `PLACEHOLDER` in `src/rib/manager.rs` and all lab files returned no results. No stub implementations found — all functions have substantive bodies.

---

## Test Count Note

The PLAN frontmatter specified 13 new tests; the PLAN's own `<action>` section listed exactly 12 test functions, and 12 were implemented. The SUMMARY (plan 01) documents this discrepancy: "the plan had a miscounted spec." The 12 tests comprehensively cover all specified behaviors. All 200 tests pass (`cargo test --lib`; 40 `#[test]` blocks in manager.rs).

---

## Human Verification Required

The following items cannot be verified by static code analysis and require a live Containerlab environment:

### 1. iBGP Session Establishment

**Test:** `cd labs/ && clab deploy -t topology.clab.yml`, then exec into frr-3: `docker exec clab-openrouter-phase6-frr-3 vtysh -c "show bgp summary"`
**Expected:** Neighbor 10.0.0.10 shows state `Established` and `Up/Down` timer running
**Why human:** Session establishment requires running daemons, kernel networking, and TCP; cannot be verified from static config files alone.

### 2. next-hop-self FIB Installation

**Test:** After `clab deploy`, on frr-3: `vtysh -c "show ip route 10.101.0.0/24"` (route originated by frr-1/frr-2) should show NEXT_HOP as 10.0.0.10 (openrouter's interface), not the original eBGP next-hop.
**Expected:** Route installs in FIB with reachable next-hop 10.0.0.10
**Why human:** FIB installation requires kernel route programming and live BGP UPDATE exchange; cannot be simulated statically.

### 3. LOCAL_PREF Propagation in Live Session

**Test:** On frr-3 after receiving eBGP-originated routes through openrouter: `vtysh -c "show bgp ipv4 unicast 10.101.0.0/24"` should show `locpref 100`.
**Expected:** LOCAL_PREF=100 appears in the BGP table entry for routes originated from eBGP peers
**Why human:** Requires live BGP UPDATE messages with LOCAL_PREF attribute to be sent and received.

---

## Gaps Summary

No gaps. All automated checks pass.

- All four iBGP behaviors are implemented as substantive (non-stub) functions in `src/rib/manager.rs`
- Both key functions (`normalize_local_pref`, `apply_ibgp_outbound_attrs`) are wired into the processing pipeline at the correct positions
- The iBGP split horizon guard runs before policy evaluation, preventing iBGP-to-iBGP readvertisement
- LOCAL_PREF stripping for eBGP outbound is present in `apply_ebgp_outbound_attrs`
- The Containerlab topology is complete: frr-3 node, eth3 link, FRR config, and openrouter.toml peer entry all present and consistent
- 200 unit tests pass; 12 new iBGP-specific tests provide behavioral coverage of all four IBG requirements

---

_Verified: 2026-03-19_
_Verifier: Claude (gsd-verifier)_
