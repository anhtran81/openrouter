---
phase: 05-ebgp-peering
verified: 2026-03-19T10:45:00Z
status: human_needed
score: 11/11 automated must-haves verified
re_verification: false
human_verification:
  - test: "Both eBGP sessions reach Established state in Containerlab"
    expected: "frr-1 and frr-2 both show State=Established in 'show bgp summary'"
    why_human: "Requires live Containerlab deployment with real network interfaces and TCP connectivity"
  - test: "frr-1 receives 10.101.0.0/24 with AS_PATH 65000 65002 and NEXT_HOP 10.0.0.2"
    expected: "'show bgp ipv4 unicast 10.101.0.0/24' on frr-1 shows correct AS_PATH and NEXT_HOP"
    why_human: "End-to-end UPDATE forwarding pipeline requires live BGP sessions; cannot verify without running containers"
  - test: "frr-2 receives 10.100.0.0/24 with AS_PATH 65000 65001 and NEXT_HOP 10.0.0.6"
    expected: "'show bgp ipv4 unicast 10.100.0.0/24' on frr-2 shows correct AS_PATH and NEXT_HOP"
    why_human: "Same as above — requires running Containerlab topology"
  - test: "Hold timer expiry on frr-1 does not disrupt frr-2 session"
    expected: "After stopping frr-1 and waiting 35s, frr-2 session remains Established"
    why_human: "Session isolation under real timer expiry and TCP teardown requires live containers"
---

# Phase 5: eBGP Peering Verification Report

**Phase Goal:** Exchange routes with external AS peers correctly — AS_PATH prepended, NEXT_HOP set to local interface, multiple simultaneous eBGP sessions operating independently.
**Verified:** 2026-03-19T10:45:00Z
**Status:** human_needed (all automated checks pass; Containerlab integration not run)
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|---------|
| 1 | AS_PATH prepend inserts own AS at front of AS_SEQUENCE for eBGP peers | VERIFIED | `apply_ebgp_outbound_attrs` function at manager.rs:317; test `apply_ebgp_outbound_attrs_prepends_own_as_to_existing_sequence` passes |
| 2 | AS_PATH absent on a route gets a new AS_SEQUENCE([local_as]) before sending to eBGP peer | VERIFIED | manager.rs:340-344 creates new `AsPath(vec![AsPathSegment::Sequence(vec![local_as])])`; test `apply_ebgp_outbound_attrs_creates_as_path_when_absent` passes |
| 3 | NEXT_HOP is rewritten to local_address (or router_id fallback) before encoding for eBGP | VERIFIED | manager.rs:332-335 rewrites NextHop; `local_address_for_peer` helper at manager.rs:160-179 with router_id fallback; tests `apply_ebgp_outbound_attrs_rewrites_next_hop` and `apply_ebgp_outbound_attrs_adds_next_hop_when_absent` pass |
| 4 | PeerUp handler immediately calls populate_adj_rib_out + send_outbound_updates | VERIFIED | manager.rs:101-106: `peer_senders.insert`, then `self.populate_adj_rib_out()`, then `self.send_outbound_updates()` — correct sequence confirmed |
| 5 | RibManager sends PeerCommand::SendUpdate to real peer task (not a dropped dummy channel) | VERIFIED | No dummy_tx/dummy_rx in any source file; session.rs:157-164 sends `PeerEvent::SessionEstablished` with `cmd_tx: cmd_tx.clone()`; peer_manager.rs:249-252 forwards that cmd_tx in `RibCommand::PeerUp` |
| 6 | iBGP peers receive routes with no AS_PATH modification | VERIFIED | manager.rs:145-150: `if peer_policy.is_ebgp { apply_ebgp_outbound_attrs(...) } else { out_route }` — iBGP path returns unmodified route |
| 7 | local_address: Option<Ipv4Addr> on PeerConfig with serde(default) | VERIFIED | config/types.rs:36: `#[serde(default)] pub local_address: Option<Ipv4Addr>`; tests `local_address_field_deserializes_from_toml` and `local_address_absent_deserializes_to_none` pass |
| 8 | send_outbound_updates dispatches PeerCommand::SendUpdate to all connected peers | VERIFIED | manager.rs:270-288; tests `send_outbound_updates_sends_to_all_connected_peers` and `send_outbound_updates_skips_peers_with_empty_adj_rib_out` pass |
| 9 | Two-peer Containerlab topology files exist and are correctly configured | VERIFIED (static) | topology.clab.yml has 2 links (eth1+eth2); openrouter.toml has 2 peers with local_address 10.0.0.2 and 10.0.0.6; frr-2/frr.conf and frr-2/daemons created |
| 10 | frr-1 config advertises 10.100.0.0/24 with RFC 8212-compliant route maps | VERIFIED | labs/frr/frr.conf: `network 10.100.0.0/24`, PERMIT-ALL inbound + EXPORT-CUSTOMER outbound |
| 11 | frr-2 config advertises 10.101.0.0/24 with RFC 8212-compliant route maps | VERIFIED | labs/frr-2/frr.conf: `network 10.101.0.0/24`, PERMIT-ALL inbound + EXPORT-CUSTOMER outbound |

**Score:** 11/11 automated truths verified

---

## Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/config/types.rs` | `local_address: Option<Ipv4Addr>` on PeerConfig with `serde(default)` | VERIFIED | Line 36: field present with correct annotation and doc comment; 2 new TOML deserialization tests |
| `src/rib/manager.rs` | `apply_ebgp_outbound_attrs()`, `send_outbound_updates()`, updated PeerUp handler | VERIFIED | All three present and substantive: `apply_ebgp_outbound_attrs` at line 317 (free function, 34 lines), `send_outbound_updates` at line 270, PeerUp at line 101; 12 new unit tests cover all cases |
| `src/router.rs` | Real cmd_tx wiring; dummy sender removed | VERIFIED | No dummy_tx/dummy_rx found; SessionEstablished arm at line 47 is observer-only; PeerUp handled by PeerManager |
| `src/session.rs` | `cmd_tx` field in `PeerEvent::SessionEstablished`; passed through `execute_actions` | VERIFIED | Line 33: `cmd_tx: tokio::sync::mpsc::Sender<PeerCommand>` in enum variant; line 161: `cmd_tx: cmd_tx.clone()` in `ReportSessionEstablished` action handler |
| `src/peer_manager.rs` | PeerManager owns `pm_event_tx`; `handle_peer_event` sends `RibCommand::PeerUp` with real cmd_tx | VERIFIED | `pm_event_tx: Option<mpsc::Sender<PeerEvent>>` at line 65; `run()` creates channel at line 91; `handle_peer_event` sends `RibCommand::PeerUp { peer: peer_addr, sender: cmd_tx.clone() }` at line 249-252 |
| `labs/topology.clab.yml` | Two-node topology with openrouter + frr-1 + frr-2 | VERIFIED | Two links: `openrouter:eth1 — frr-1:eth1` and `openrouter:eth2 — frr-2:eth1` |
| `labs/openrouter.toml` | Two peers with per-link local_address and PERMIT-ALL route map | VERIFIED | local_address = "10.0.0.2" for frr-1, "10.0.0.6" for frr-2; PERMIT-ALL defined once at top level |
| `labs/frr/frr.conf` | frr-1 (AS 65001) advertising 10.100.0.0/24 with PERMIT-ALL policy | VERIFIED | `network 10.100.0.0/24`, PERMIT-ALL inbound, EXPORT-CUSTOMER outbound (prefix-list match) |
| `labs/frr-2/frr.conf` | frr-2 (AS 65002) advertising 10.101.0.0/24 with PERMIT-ALL policy | VERIFIED | `network 10.101.0.0/24`, PERMIT-ALL inbound, EXPORT-CUSTOMER outbound (prefix-list match) |
| `labs/frr-2/daemons` | FRR daemons file for frr-2 container | VERIFIED | File exists with `bgpd=yes`, `zebra=yes`, `staticd=yes` |

---

## Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/router.rs PeerEvent::SessionEstablished` | `src/rib/manager.rs RibCommand::PeerUp` | `cmd_tx from PeerManager` | WIRED | session.rs:157-164 sends `PeerEvent::SessionEstablished { cmd_tx: cmd_tx.clone() }`; peer_manager.rs:249-252 calls `rib_tx.try_send(RibCommand::PeerUp { peer: peer_addr, sender: cmd_tx.clone() })` |
| `src/rib/manager.rs send_outbound_updates` | `src/session.rs PeerCommand::SendUpdate handler` | `try_send on peer_senders` | WIRED | manager.rs:285: `sender.try_send(crate::session::PeerCommand::SendUpdate(msg))` — send path confirmed; session.rs handles `PeerCommand::SendUpdate` (existing handler) |
| `labs/openrouter.toml peer[0].local_address` | NEXT_HOP in UPDATE sent to frr-1 | `apply_ebgp_outbound_attrs in RibManager` | WIRED (static) | `local_address = "10.0.0.2"` present in openrouter.toml; `local_address_for_peer` reads it via `cfg.local_address`; `apply_ebgp_outbound_attrs` rewrites NEXT_HOP |
| `labs/openrouter.toml peer[1].local_address` | NEXT_HOP in UPDATE sent to frr-2 | `apply_ebgp_outbound_attrs in RibManager` | WIRED (static) | `local_address = "10.0.0.6"` present; same wiring path as above |

---

## Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|----------|
| EBG-01 | 05-01-PLAN, 05-02-PLAN | Router peers with external AS neighbors | SATISFIED | eBGP outbound pipeline implemented; Containerlab topology with two external AS peers configured. Live session verification is human-only. |
| EBG-02 | 05-01-PLAN | Router prepends own AS to AS_PATH on eBGP advertisements | SATISFIED | `apply_ebgp_outbound_attrs` verified: inserts `local_as` at position 0 of AS_SEQUENCE (or creates new Sequence if absent or leading Set); 6 unit tests cover all cases |
| EBG-03 | 05-01-PLAN | Router sets NEXT_HOP to own interface address for eBGP peers | SATISFIED | `apply_ebgp_outbound_attrs` rewrites or inserts NEXT_HOP from `local_address_for_peer()`; falls back to `router_id` with `tracing::warn`; 2 unit tests confirm |
| EBG-04 | 05-01-PLAN, 05-02-PLAN | Router exchanges routes with multiple eBGP peers simultaneously | SATISFIED (automated) | `peer_senders` HashMap supports N peers; `send_outbound_updates` iterates all; `send_outbound_updates_sends_to_all_connected_peers` test verifies two concurrent peers receive SendUpdate. Session isolation under live failure requires Containerlab. |

No orphaned requirements: REQUIREMENTS.md maps EBG-01..04 to Phase 5; all four are claimed by plans 05-01 and 05-02 and verified above.

---

## Anti-Patterns Found

No anti-patterns found in any modified file.

Scan of `src/config/types.rs`, `src/rib/manager.rs`, `src/router.rs`, `src/peer_manager.rs`, `src/session.rs`, and all `labs/` files revealed:
- No TODO, FIXME, HACK, PLACEHOLDER comments
- No empty implementations (`return null`, `return {}`, `=> {}`)
- No stub handlers (form handlers that only call `preventDefault`, routes returning static JSON)
- No dropped channels (dummy_tx pattern fully removed)

---

## Human Verification Required

### 1. Both eBGP sessions reach Established state

**Test:** Build binary (`cargo build --release && cp target/release/openrouter labs/openrouter-binary`), deploy topology (`cd labs && sudo containerlab deploy -t topology.clab.yml`), wait 30s, then run `sudo docker exec clab-openrouter-phase5-frr-1 vtysh -c "show bgp summary"` and the same for frr-2.

**Expected:** Both neighbors show `Established` state with non-zero Up/Down time.

**Why human:** Requires live Containerlab deployment with real network namespace plumbing and TCP connectivity. Cannot be verified statically.

### 2. frr-1 receives 10.101.0.0/24 with correct AS_PATH and NEXT_HOP

**Test:** `sudo docker exec clab-openrouter-phase5-frr-1 vtysh -c "show bgp ipv4 unicast 10.101.0.0/24"`

**Expected:** Route present, AS_PATH shows `65000 65002`, NEXT_HOP = `10.0.0.2`.

**Why human:** Requires the full BGP UPDATE forwarding pipeline to execute across live network interfaces. The static code analysis confirms the transform is implemented and wired, but the end-to-end data-plane path requires running containers.

### 3. frr-2 receives 10.100.0.0/24 with correct AS_PATH and NEXT_HOP

**Test:** `sudo docker exec clab-openrouter-phase5-frr-2 vtysh -c "show bgp ipv4 unicast 10.100.0.0/24"`

**Expected:** Route present, AS_PATH shows `65000 65001`, NEXT_HOP = `10.0.0.6`.

**Why human:** Same as above.

### 4. Hold timer expiry on frr-1 does not disrupt frr-2 session (EBG-04 isolation)

**Test:** Stop frr-1 (`sudo containerlab stop --node clab-openrouter-phase5-frr-1`), wait 35s (hold=30s), then check frr-2: `sudo docker exec clab-openrouter-phase5-frr-2 vtysh -c "show bgp summary"`.

**Expected:** frr-2 session remains Established throughout.

**Why human:** Session isolation under real TCP teardown + hold timer FSM execution requires live containers.

---

## Test Suite Results

- **Total tests:** 188 passed, 0 failed
- **New tests added in Phase 5:** 14 tests
  - `apply_ebgp_outbound_attrs_*` (6 tests): AS_PATH prepend edge cases, NEXT_HOP rewrite
  - `send_outbound_updates_*` (2 tests): dispatch to all peers, skip empty adj_rib_out
  - `peer_up_triggers_*` (2 tests): populate+send pipeline, async PeerUp via channel
  - `local_address_*` (2 tests): TOML deserialization with and without field
- All existing tests (174) continue to pass — no regressions

---

## Commit Verification

| Commit | Description | Verified |
|--------|-------------|---------|
| `4e7fbb5` | feat(05-01): add local_address to PeerConfig and implement apply_ebgp_outbound_attrs | Present in git log |
| `02e20e6` | feat(05-01): outbound UPDATE dispatch and real sender wiring | Present in git log |
| `929278d` | feat(05-02): two-peer eBGP Containerlab topology | Present in git log |

---

## Summary

Phase 5 has fully implemented the eBGP outbound UPDATE pipeline in code:

- EBG-02 (AS_PATH prepend) and EBG-03 (NEXT_HOP rewrite) are fully implemented, tested, and wired into the dispatch path. The `apply_ebgp_outbound_attrs` free function covers all RFC 4271 edge cases (absent AS_PATH, leading AS_SET, absent NEXT_HOP).
- The dummy sender gap from Phase 4 is closed: `cmd_tx` flows from `peer_session_task` through `PeerEvent::SessionEstablished` to `PeerManager.handle_peer_event` which sends the real sender to `RibManager` via `RibCommand::PeerUp`.
- EBG-04 (multiple simultaneous sessions): the data structures and dispatch loop support N peers; the unit test `send_outbound_updates_sends_to_all_connected_peers` confirms parallel dispatch. Peer isolation under live failure is confirmed by the architecture (independent `peer_senders` entries, independent session tasks) but needs Containerlab validation.

The four human verification items are integration tests that require a live Containerlab environment. The code is ready; the lab topology is correctly configured.

---

_Verified: 2026-03-19T10:45:00Z_
_Verifier: Claude (gsd-verifier)_
