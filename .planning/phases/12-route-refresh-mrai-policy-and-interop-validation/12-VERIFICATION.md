---
phase: 12-route-refresh-mrai-policy-and-interop-validation
verified: 2026-03-20T07:30:00Z
status: human_needed
score: 14/14 automated must-haves verified
re_verification: false
human_verification:
  - test: "Deploy Containerlab topology with BIRD peer and run integration tests"
    expected: "BIRD session reaches Established, routes exchange bidirectionally (INTOP-01/02/03 all PASS in run-tests.sh)"
    why_human: "Live network deployment required — BIRD BGP peering, FRR route propagation, and route refresh correctness cannot be verified without a running Containerlab environment. Plan 12-04 has an explicit checkpoint:human-verify gate for this."
notes:
  - "REQUIREMENTS.md POL-01 through POL-04 checkboxes still show [ ] (Pending) but code is fully implemented. This is a documentation discrepancy — the checksums in REQUIREMENTS.md were not updated after plan 12-03 completed."
---

# Phase 12: Route Refresh, MRAI, Policy, and Interop Validation — Verification Report

**Phase Goal:** The router handles the full Route Refresh lifecycle (receive, re-advertise, send), enforces MRAI per peer, supports Extended and Large Community match/set in route maps, and is validated against both FRR and BIRD peers in Containerlab.
**Verified:** 2026-03-20T07:30:00Z
**Status:** HUMAN NEEDED (all automated checks pass; live Containerlab test pending)
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | Incoming ROUTE-REFRESH triggers full Adj-RIB-Out re-advertisement for that peer | VERIFIED | `handle_route_refresh_received` in `src/rib/manager.rs:566` sends BoRR → pack_updates(adj_rib_out) → EoRR → End-of-RIB |
| 2 | BoRR is sent before re-advertisement and EoRR + End-of-RIB after | VERIFIED | Sequence hardcoded in `handle_route_refresh_received`: subtype=1 (BoRR), updates, subtype=2 (EoRR), empty UPDATE |
| 3 | gRPC SoftReconfigIn sends ROUTE-REFRESH to a capable peer without tearing down the session | VERIFIED | Full relay chain: `proto` → `server.rs:78` → `ManagementCommand::SoftReconfigIn` → `router.rs:135` → `RibCommand::SoftReconfigIn` → `handle_soft_reconfig_in` |
| 4 | ROUTE-REFRESH send is gated on peer_supports_route_refresh capability | VERIFIED | `manager.rs:628`: `if !peer_info.peer_supports_route_refresh { return Err(...) }` |
| 5 | UPDATE advertisements respect configured MRAI interval per peer | VERIFIED | `send_outbound_updates` checks elapsed vs `effective_mrai()`, defers if not elapsed |
| 6 | Rapid route changes are batched and flushed when MRAI timer expires | VERIFIED | `mrai_pending` flag + `flush_mrai_pending()` called from `tokio::select!` timer branch in `run()` |
| 7 | Withdrawals bypass MRAI and are sent immediately | VERIFIED | Snapshot-diff pattern: withdrawn prefixes encoded and sent before MRAI check; comment at `manager.rs:67` |
| 8 | MRAI defaults to 30s eBGP and 5s iBGP | VERIFIED | `effective_mrai()` at `manager.rs:149`: returns 30s for eBGP, 5s for iBGP when `mrai_interval` is None |
| 9 | Route map can match on Extended Community type/subtype bytes | VERIFIED | `MatchClause::ExtCommunity` in `route_map.rs:44`, checks `ec[0] == type_byte && ec[1] == subtype_byte` |
| 10 | Route map can set Extended Community values | VERIFIED | `SetAction::ExtCommunityReplace` and `SetAction::ExtCommunityAdd` in `route_map.rs:110-125` |
| 11 | Route map can match on Large Community global_admin and optional local_data | VERIFIED | `MatchClause::LargeCommunity` in `route_map.rs:53`, wildcard on None fields via `is_none_or()` |
| 12 | Route map can set Large Community values | VERIFIED | `SetAction::LargeCommunityReplace`, `LargeCommunityAdd`, `LargeCommunityRemove` in `route_map.rs:127-175` |
| 13 | BIRD peer + integration test scripts are present and wired in topology | VERIFIED | `labs/bird/bird.conf` exists; `labs/topology.clab.yml` has `bird-1` node + `openrouter:eth5` link; `labs/run-tests.sh` has INTOP-01/02/03 sections |
| 14 | BIRD peer reaches Established and routes exchange bidirectionally | HUMAN NEEDED | Test scripts written but require live Containerlab deployment |

**Score:** 13/14 truths verified automatically; 1 requires human verification

---

## Required Artifacts

| Artifact | Plan | Expected | Status | Details |
|----------|------|----------|--------|---------|
| `src/bgp/messages.rs` | 12-01 | RouteRefreshMessage struct + BgpMessage::RouteRefresh variant | VERIFIED | Lines 22, 73; `MSG_TYPE_ROUTE_REFRESH = 5` at line 15; encode/decode arms present |
| `src/rib/manager.rs` | 12-01 | RibCommand::RouteRefreshReceived + SoftReconfigIn handlers | VERIFIED | Enum variants at lines 42, 47; handlers at lines 566, 616 |
| `proto/openrouter.proto` | 12-01 | SoftReconfigIn RPC definition | VERIFIED | `rpc SoftReconfigIn` at line 8; request/response messages at lines 77-83 |
| `src/management/commands.rs` | 12-01 | ManagementCommand::SoftReconfigIn variant | VERIFIED | Line 25: `SoftReconfigIn { peer_addr, reply_tx }` |
| `src/management/server.rs` | 12-01 | soft_reconfig_in gRPC handler | VERIFIED | Handler at line 78; full response handling at lines 93-98 |
| `src/router.rs` | 12-01 | ManagementCommand::SoftReconfigIn relay to RibCommand | VERIFIED | Lines 135-140: relay with error handling |
| `src/config/types.rs` | 12-02, 12-03 | mrai_interval on PeerConfig; ExtCommunityHex; LargeCommunityConfig; new MatchClause/SetAction variants | VERIFIED | `mrai_interval: Option<u64>` at line 57; `ExtCommunityHex` at line 67; `LargeCommunityConfig` at line 111; all 7 new variants present |
| `src/policy/route_map.rs` | 12-03 | Match/set logic for ExtCommunity and LargeCommunity | VERIFIED | 5 match/set arms (lines 44-175); 16 unit tests covering all paths |
| `labs/bird/bird.conf` | 12-04 | BIRD 2.x BGP config peering with OpenRouter | VERIFIED | File exists; `protocol bgp openrouter_peer`, AS65005, neighbor 10.0.0.18 |
| `labs/topology.clab.yml` | 12-04 | bird-1 node + eth5 link | VERIFIED | `bird-1` node at line 56; `ghcr.io/srl-labs/bird:2.13`; link `openrouter:eth5 ↔ bird-1:eth1` at line 70 |
| `labs/openrouter.toml` | 12-04 | bird-1 peer config | VERIFIED | `address = "10.0.0.17"`, `remote_as = 65005`, `10.0.0.16/30` in connected_prefixes |
| `labs/run-tests.sh` | 12-04 | INTOP-01/02/03 test sections | VERIFIED | Sections 6/7/8 with `birdc show protocols`, `birdc show route`, `clear bgp * soft in` |

---

## Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/session.rs` | `src/rib/manager.rs` | `RibCommand::RouteRefreshReceived` on `BgpMessage::RouteRefresh` receive | VERIFIED | `session.rs:338-344`: matches RouteRefresh before FSM, sends `RibCommand::RouteRefreshReceived` |
| `src/management/server.rs` | `src/rib/manager.rs` | `ManagementCommand::SoftReconfigIn` → `RibCommand::SoftReconfigIn` via router.rs | VERIFIED | server.rs:93 → ManagementCommand; router.rs:135 relays to RibCommand |
| `src/rib/manager.rs run()` | `src/rib/manager.rs flush_mrai_pending()` | `tokio::select!` with `sleep_until` for earliest pending MRAI expiry | VERIFIED | `manager.rs:236-286`: `next_mrai_deadline()` feeds `sleep_until`, timer branch calls `flush_mrai_pending()` |
| `src/rib/manager.rs` | `src/config/types.rs` | `PeerConfig.mrai_interval` read in `effective_mrai()` | VERIFIED | `effective_mrai()` at line 149 iterates `self.config.peers` to find `mrai_interval` |
| `src/policy/route_map.rs entry_matches_route()` | `src/bgp/attributes.rs PathAttribute::ExtCommunity` | `MatchClause::ExtCommunity` matches against `Vec<[u8; 8]>` | VERIFIED | route_map.rs:44-52: `if let PathAttribute::ExtCommunity(communities)` pattern match |
| `src/policy/route_map.rs apply_set_actions()` | `src/bgp/attributes.rs PathAttribute::LargeCommunity` | `SetAction::LargeCommunityAdd` pushes to `LargeCommunity` vec | VERIFIED | route_map.rs:136-162 |
| `labs/topology.clab.yml` | `labs/bird/bird.conf` | bind mount `./bird/bird.conf:/etc/bird/bird.conf:ro` | VERIFIED | topology.clab.yml line 60: `- ./bird/bird.conf:/etc/bird/bird.conf:ro` |
| `labs/topology.clab.yml` | `labs/openrouter.toml` | openrouter reads peer config including bird-1 peer (10.0.0.17) | VERIFIED | openrouter.toml line 42: `address = "10.0.0.17"` |
| `labs/run-tests.sh` | `labs/topology.clab.yml` | `clab_exec bird-1 birdc show protocols` | VERIFIED | run-tests.sh line 324: `clab_exec bird-1 "birdc show protocols openrouter_peer"` |

---

## Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|------------|-------------|--------|----------|
| RFRSH-01 | 12-01 | Router handles incoming ROUTE-REFRESH by re-sending full Adj-RIB-Out | SATISFIED | `handle_route_refresh_received` sends all adj_rib_out routes via `pack_updates` |
| RFRSH-02 | 12-01 | Router sends End-of-RIB marker after route refresh re-advertisement | SATISFIED | Step 4 in handler: empty `ParsedUpdate` encoded via `encode_update` and sent |
| RFRSH-03 | 12-01 | Router gates ROUTE-REFRESH sends on per-peer capability negotiation | SATISFIED | `handle_soft_reconfig_in` checks `peer_supports_route_refresh` flag |
| RFRSH-04 | 12-01 | User can trigger soft-reconfig-in via gRPC | SATISFIED | Full gRPC chain: proto → server.rs → router.rs → RibManager |
| RFRSH-05 | 12-01 | Router supports Enhanced Route Refresh BoRR/EoRR markers (RFC 7313) | SATISFIED | BoRR (subtype=1) sent before UPDATEs; EoRR (subtype=2) sent after |
| RFRSH-06 | 12-02 | Router enforces configurable MRAI per peer (default 30s eBGP, 5s iBGP) | SATISFIED | `mrai_interval: Option<u64>` on PeerConfig; `effective_mrai()` returns correct defaults |
| RFRSH-07 | 12-02 | Router batches pending UPDATE changes and flushes when MRAI timer expires | SATISFIED | `mrai_pending` flag + `flush_mrai_pending()` in `tokio::select!` timer branch |
| POL-01 | 12-03 | User can match on Extended Community type/subtype in route maps | SATISFIED (code); STALE DOC | `MatchClause::ExtCommunity { type_byte, subtype_byte }` in route_map.rs:44; REQUIREMENTS.md still shows `[ ]` |
| POL-02 | 12-03 | User can set Extended Community values in route maps | SATISFIED (code); STALE DOC | `SetAction::ExtCommunityAdd` and `ExtCommunityReplace` in route_map.rs; REQUIREMENTS.md still shows `[ ]` |
| POL-03 | 12-03 | User can match on Large Community global_admin/local_data in route maps | SATISFIED (code); STALE DOC | `MatchClause::LargeCommunity` with `is_none_or()` wildcard in route_map.rs:53; REQUIREMENTS.md still shows `[ ]` |
| POL-04 | 12-03 | User can set Large Community values in route maps | SATISFIED (code); STALE DOC | `SetAction::LargeCommunityAdd/Replace/Remove` in route_map.rs; REQUIREMENTS.md still shows `[ ]` |
| INTOP-01 | 12-04 | BIRD peer added to Containerlab topology | SATISFIED (code); HUMAN for runtime | `bird-1` in topology.clab.yml, `bird.conf` present; runtime session establishment needs human test |
| INTOP-02 | 12-04 | Integration tests verify attribute pass-through with FRR and BIRD peers | SATISFIED (code); HUMAN for runtime | INTOP-02a/b/c in run-tests.sh; requires live Containerlab to validate |
| INTOP-03 | 12-04 | Integration tests verify route refresh works with FRR `clear bgp soft` | SATISFIED (code); HUMAN for runtime | INTOP-03a/b in run-tests.sh with `clear bgp * soft in` trigger |

### Documentation Note

REQUIREMENTS.md shows POL-01 through POL-04 as `[ ]` (Pending) and status "Pending" in the traceability table. The code in commits `503c1a7` and `2fdbb8a` fully implements these requirements. This is a stale documentation issue — the REQUIREMENTS.md checkboxes were not updated when plan 12-03 completed. No code gap exists.

---

## Anti-Patterns Found

No blocking anti-patterns found in phase 12 modified files.

| File | Pattern | Severity | Impact |
|------|---------|----------|--------|
| None | — | — | — |

Scan covered: `src/bgp/messages.rs`, `src/rib/manager.rs`, `src/config/types.rs`, `src/policy/route_map.rs`, `src/management/server.rs`, `src/router.rs`, `labs/bird/bird.conf`, `labs/run-tests.sh`. Zero TODO/FIXME/placeholder hits.

---

## Test Results

All 306 unit tests pass:

```
test result: ok. 306 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

Test coverage includes:
- **Route Refresh (13 tests):** encode/decode roundtrips for all subtypes (0/1/2), BgpMessage::RouteRefresh framing, BoRR→UPDATEs→EoRR→End-of-RIB sequence, capability gating (capable/non-capable peer), SoftReconfigIn sends correct subtype
- **MRAI (9 tests):** eBGP 30s default, iBGP 5s default, custom mrai_interval override, deferral when MRAI not elapsed, immediate send when elapsed, withdrawal bypass, PeerUp initializes flush timestamp
- **Policy (21 tests):** ExtCommunityHex hex parse, wrong-length rejection, MatchClause TOML deserialization, LargeCommunityConfig deserialization, ExtCommunity match positive/negative, LargeCommunity global_admin-only/exact/mismatch, all 5 SetAction variants (ExtCommunityAdd/Replace, LargeCommunityAdd/Replace/Remove), integration test with combined match+set

---

## Human Verification Required

### 1. BIRD Interop — Containerlab Live Test

**Test:**
```bash
cargo build --release
cp target/release/openrouter labs/openrouter-binary
cd labs && sudo containerlab deploy -t topology.clab.yml --reconfigure
# Wait 30 seconds for all sessions to establish
sudo docker exec clab-openrouter-isp-bird-1 birdc show protocols
sudo docker exec clab-openrouter-isp-bird-1 birdc show route
sudo bash labs/run-tests.sh
cd labs && sudo containerlab destroy -t topology.clab.yml
```

**Expected:**
- `birdc show protocols openrouter_peer` shows `Established`
- `birdc show route` shows `10.100.0.0/24` (frr-1 route received via OpenRouter)
- run-tests.sh: INTOP-01 PASS (BIRD session Established)
- run-tests.sh: INTOP-02a PASS (BIRD sees frr-1 route)
- run-tests.sh: INTOP-02b PASS (FRR-1 sees BIRD route 10.105.0.0/24)
- run-tests.sh: INTOP-03a PASS (FRR-1 session stays Established after `clear bgp soft`)
- run-tests.sh: INTOP-03b PASS (FRR-1 routes intact after route refresh)
- All prior TST-04 through TST-07 sections continue to PASS

**Why human:** BGP peering requires live network processes. BIRD session establishment, route propagation path (BIRD→OpenRouter→FRR and reverse), and route refresh triggering via `clear bgp soft` cannot be verified without deploying the Containerlab topology.

---

## Gaps Summary

No code gaps. All automated truths verified. One item blocked on human verification:

The BIRD interop infrastructure (topology config, bird.conf, openrouter.toml peer, and integration test sections) is complete and wired correctly. The only remaining work is a human running the live Containerlab deployment to confirm runtime behavior of INTOP-01, INTOP-02, and INTOP-03.

**Documentation gap (informational, not a code gap):** REQUIREMENTS.md POL-01 through POL-04 checkboxes were not updated after plan 12-03 completed. The implementation exists in commits `503c1a7` and `2fdbb8a`. This should be updated separately.

---

_Verified: 2026-03-20T07:30:00Z_
_Verifier: Claude (gsd-verifier)_
