---
phase: 20-policy-engine-ipv6
verified: 2026-03-22T08:00:00Z
status: passed
score: 8/8 must-haves verified
re_verification: false
---

# Phase 20: Policy Engine IPv6 Verification Report

**Phase Goal:** Prefix lists and route maps apply correctly to IPv6 routes with address-family isolation, so IPv4 policy entries cannot silently drop or match IPv6 routes
**Verified:** 2026-03-22
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

| #  | Truth | Status | Evidence |
|----|-------|--------|----------|
| 1  | IPv6 prefix list entry with ge/le correctly matches IPv6 CIDR prefixes | VERIFIED | `entry_matches_v6` in `src/policy/prefix_list.rs:21` — correct network containment + prefix length range logic; 7 unit tests |
| 2  | IPv6 prefix list does NOT match IPv4 routes (type separation at compile time) | VERIFIED | `PrefixListEntryV6.prefix: Ipv6Network` — compiler enforces type separation; IPv4 `PrefixListEntry.prefix: Ipv4Network` cannot be passed to V6 functions |
| 3  | PolicyDb contains separate prefix_lists_v6 map populated from config | VERIFIED | `src/policy/mod.rs:12` field; `from_config` at line 21 populates it; `empty()` at line 33 initializes it |
| 4  | A route map with IPv4 prefix-list entries evaluates as non-matching for RouteV6 (AF guard) | VERIFIED | `entry_matches_route_v6` at `src/policy/route_map.rs:194-199`: `MatchClause::PrefixList` looks up in `prefix_lists_v6` only — if name absent (IPv4-only list), returns false |
| 5  | A route map set action NextHopV6 rewrites MpReachNlri.next_hop_global in RouteV6 | VERIFIED | `apply_set_actions_v6` at `src/policy/route_map.rs:268-273` rewrites `next_hop_global` in-place; `SetAction::NextHop` (IPv4) is explicit no-op |
| 6  | apply_inbound_v6 is wired at the Phase 20 TODO site in handle_update | VERIFIED | `src/rib/manager.rs:612` — `policy::apply_inbound_v6` replaces the old TODO comment; routes filtered by `continue` on None |
| 7  | apply_outbound_v6 replaces the pass-through in populate_adj_rib_out_v6 | VERIFIED | `src/rib/manager.rs:492` — `policy::apply_outbound_v6` wraps best_route before push; no pass-through comment remains |
| 8  | RFC 8212 enforcement applies to IPv6: eBGP V6 routes without inbound policy are rejected | VERIFIED | `apply_inbound_v6` at `src/policy/mod.rs:89-90`: `is_ebgp && inbound_route_map.is_none() => return None`; test `apply_inbound_v6_ebgp_no_policy_rejected` confirms |

**Score:** 8/8 truths verified

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/config/types.rs` | PrefixListEntryV6, PrefixListV6, SetAction::NextHopV6 types | VERIFIED | Lines 169, 178, 204; TOML deserialization tests present |
| `src/policy/prefix_list.rs` | entry_matches_v6 and evaluate_prefix_list_v6 functions | VERIFIED | Lines 21 and 37; 7 V6-specific unit tests |
| `src/policy/mod.rs` | PolicyDb.prefix_lists_v6 field populated from config; apply_inbound_v6; apply_outbound_v6 | VERIFIED | Lines 12, 21, 88, 106; 5 RFC-8212 tests |
| `src/policy/route_map.rs` | evaluate_route_map_v6, entry_matches_route_v6, apply_set_actions_v6 | VERIFIED | Lines 187, 254, 373; AF guard test and NextHopV6 rewrite test present |
| `src/rib/manager.rs` | Policy wiring at inbound and outbound V6 sites | VERIFIED | Lines 612 (inbound) and 492 (outbound); integration test `test_v6_inbound_policy_filters_route` at line 5192 |

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/policy/route_map.rs` | `src/policy/prefix_list.rs` | `evaluate_prefix_list_v6` call in `entry_matches_route_v6` | WIRED | Import at line 4; called at line 197 inside AF guard block |
| `src/policy/mod.rs` | `src/policy/route_map.rs` | `evaluate_route_map_v6` call in `apply_inbound_v6`/`apply_outbound_v6` | WIRED | Import at line 7; called at lines 96 and 114 |
| `src/rib/manager.rs` | `src/policy/mod.rs` | `policy::apply_inbound_v6` at inbound handle_update site | WIRED | Line 612; result drives `continue` on None (RFC 8212) |
| `src/rib/manager.rs` | `src/policy/mod.rs` | `policy::apply_outbound_v6` in `populate_adj_rib_out_v6` | WIRED | Line 492; routes filtered before push to peer_routes |

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| POL-01 | 20-01 | Prefix lists can match IPv6 prefixes | SATISFIED | `PrefixListEntryV6`, `entry_matches_v6`, `evaluate_prefix_list_v6` — all present with unit tests; `PolicyDb.prefix_lists_v6` populated |
| POL-02 | 20-02 | Route maps apply address-family guards (IPv4 rules skip IPv6 routes and vice versa) | SATISFIED | `entry_matches_route_v6` only looks up in `prefix_lists_v6` map — IPv4-only list names return false; compile-time type separation between V6 and V4 prefix-list entries |
| POL-03 | 20-02 | Route maps can set/match IPv6 next-hop | SATISFIED | `SetAction::NextHopV6 { addr }` in `apply_set_actions_v6` rewrites `MpReachNlri.next_hop_global`; `SetAction::NextHop` (IPv4) is explicit no-op in V6 path |

All 3 requirements satisfied. No orphaned requirements: REQUIREMENTS.md maps POL-01, POL-02, POL-03 to Phase 20; all three are claimed in plan frontmatter.

### Anti-Patterns Found

None. Scan of all modified files (`src/config/types.rs`, `src/policy/prefix_list.rs`, `src/policy/mod.rs`, `src/policy/route_map.rs`, `src/rib/manager.rs`) found:
- No TODO/FIXME/PLACEHOLDER comments related to V6 policy (the Phase 20 TODO and Phase 19 pass-through are both gone)
- No stub implementations (return null / empty returns without logic)
- No console.log equivalents

### Human Verification Required

None. All phase-20 behaviors are verifiable programmatically:
- Type separation enforced by the Rust compiler
- AF guard behavior covered by unit tests
- RFC 8212 enforcement covered by unit tests (`apply_inbound_v6_ebgp_no_policy_rejected`)
- Manager wiring covered by integration test (`test_v6_inbound_policy_filters_route`)
- Full test suite: 459 passed, 0 failed, 3 ignored

### Test Suite Result

```
running 462 tests
test result: ok. 459 passed; 0 failed; 3 ignored; finished in 0.03s
```

Pre-phase baseline was 433 tests (from v1.1 ship); Plan 01 added 12 tests (445 total); Plan 02 added 14 more tests (459 total). All pass.

### Commit Verification

All four commits referenced in summaries exist in git history:
- `4c7369c` feat(20-01): add IPv6 prefix list config types and SetAction::NextHopV6
- `030796a` feat(20-01): add IPv6 prefix list matching functions and PolicyDb V6 field
- `718ddba` feat(20-02): add evaluate_route_map_v6, apply_inbound_v6, apply_outbound_v6
- `68f4744` feat(20-02): wire apply_inbound_v6 and apply_outbound_v6 into RIB manager

### Summary

Phase 20 achieved its goal completely. The IPv6 policy pipeline is fully operational:

1. **Type safety (POL-01):** `PrefixListEntryV6` carries `Ipv6Network` — the Rust type system makes cross-family prefix assignment a compile error, not a runtime check.

2. **AF isolation (POL-02):** `entry_matches_route_v6` consults only `prefix_lists_v6`. An IPv4-only prefix list name simply returns `false` for V6 routes — it cannot silently match or drop them.

3. **V6 next-hop rewrite (POL-03):** `apply_set_actions_v6` correctly rewrites `MpReachNlri.next_hop_global` and explicitly ignores `SetAction::NextHop` (IPv4), preventing IPv4 next-hop injection into V6 routes.

4. **Full pipeline wiring:** Both inbound (handle_update) and outbound (populate_adj_rib_out_v6) V6 policy sites are wired. RFC 8212 is enforced for IPv6 eBGP peers. The Phase 20 TODO and Phase 19 pass-through are both removed.

---

_Verified: 2026-03-22T08:00:00Z_
_Verifier: Claude (gsd-verifier)_
