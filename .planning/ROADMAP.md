# Roadmap: OpenRouter v1

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** — Phases 1–9 (shipped 2026-03-19)
- 🚧 **v1.1 BGP Production Readiness** — Phases 10–12 (in progress)

---

<details>
<summary>✅ v1.0 BGP Router in ISP Lab Topology (Phases 1–9) — SHIPPED 2026-03-19</summary>

### Phase 1: BGP Types, Codec, and FSM
**Goal:** Establish a correct, complete BGP session with an FRR peer — all message types handled, FSM exhaustive, framing cancel-safe.
**Requirements:** SES-01, SES-02, SES-03, SES-04, SES-05, SES-06, SES-07, SES-08, SES-09, SES-10, SES-11, TST-01
**Depends on:** —
**Plans:** 4/4 plans complete

Plans:
- [x] 01-01-PLAN.md — Workspace scaffold, BGP message types, BgpCodec, capabilities
- [x] 01-02-PLAN.md — BGP FSM (exhaustive match, all 6 states, RFC 6608 subcodes)
- [x] 01-03-PLAN.md — Peer session task (Tokio actor) + Peer Manager (whitelist, collision)
- [x] 01-04-PLAN.md — Lab topology document + Containerlab FRR smoke test

---

### Phase 2: UPDATE Parsing and RIB Pipeline
**Goal:** Receive UPDATE messages from FRR, parse all path attributes correctly, store routes in the three-table RIB, and select the best path via the full 9-step decision process.
**Requirements:** RTE-01, RTE-02, RTE-03, RTE-04, RTE-05, RTE-06, RTE-07, RTE-08, RTE-09, TST-02, TST-03
**Depends on:** Phase 1
**Plans:** 4/4 plans complete

Plans:
- [x] 02-01-PLAN.md — Path attribute types, UPDATE wire parser, RFC 7606 error handling
- [x] 02-02-PLAN.md — Three-table RIB data structures (AdjRibIn, LocRib, AdjRibOut)
- [x] 02-03-PLAN.md — 9-step BGP decision process as pure functions (TDD)
- [x] 02-04-PLAN.md — RibManager Tokio actor + session wiring + UPDATE packing

---

### Phase 3: Policy Engine
**Goal:** Filter and transform routes through prefix lists and route maps so FRR's RFC 8212 enforcement is satisfied and real ISP policy can be expressed.
**Requirements:** POL-01, POL-02, POL-03, POL-04, POL-05
**Depends on:** Phase 2
**Plans:** 2/2 plans complete

Plans:
- [x] 03-01-PLAN.md — Policy module (prefix_list, route_map, mod) with full TDD + config type extensions
- [x] 03-02-PLAN.md — RibManager integration (apply_inbound/apply_outbound wiring) + FRR lab config update

---

### Phase 4: FIB and Packet Forwarding
**Goal:** Install best-path routes into the Linux kernel FIB via Netlink so packets are actually forwarded — turning a BGP speaker into a router.
**Requirements:** FWD-01, FWD-02, FWD-03, FWD-04, FWD-05
**Depends on:** Phase 3
**Plans:** 3/3 plans complete

Plans:
- [x] 04-01-PLAN.md — FibSink trait + FibSyncTask reconcile actor with unit tests
- [x] 04-02-PLAN.md — NetlinkFib (rtnetlink 0.20) + RibManager FIB wiring + next-hop reachability filter
- [x] 04-03-PLAN.md — Router wiring + Containerlab end-to-end forwarding validation

---

### Phase 5: eBGP Peering
**Goal:** Exchange routes with external AS peers correctly — AS_PATH prepended, NEXT_HOP set to local interface, multiple simultaneous eBGP sessions operating independently.
**Requirements:** EBG-01, EBG-02, EBG-03, EBG-04
**Depends on:** Phase 4
**Plans:** 2/2 plans complete

Plans:
- [x] 05-01-PLAN.md — eBGP attribute transformation (AS_PATH prepend, NEXT_HOP rewrite) + outbound UPDATE pipeline wiring
- [x] 05-02-PLAN.md — Containerlab two-peer eBGP validation (frr-1 AS 65001 + frr-2 AS 65002)

---

### Phase 6: iBGP Peering
**Goal:** Exchange routes with internal AS peers correctly — no AS path modification, LOCAL_PREF propagated within the AS, next-hop-self applied so iBGP-learned routes reach the FIB.
**Requirements:** IBG-01, IBG-02, IBG-03, IBG-04
**Depends on:** Phase 5
**Plans:** 2/2 plans complete

Plans:
- [x] 06-01-PLAN.md — iBGP attribute processing: normalize_local_pref, apply_ibgp_outbound_attrs, split horizon, LOCAL_PREF eBGP strip
- [x] 06-02-PLAN.md — Containerlab topology extension: add frr-3 iBGP peer (AS 65000, 10.0.0.9)

---

### Phase 7: Route Reflector
**Goal:** Eliminate the iBGP full-mesh requirement by operating as a route reflector — reflecting routes between clients and non-clients with correct loop prevention attributes.
**Requirements:** RR-01, RR-02, RR-03, RR-04, RR-05, RR-06
**Depends on:** Phase 6
**Plans:** 2/2 plans complete

Plans:
- [x] 07-01-PLAN.md — RFC 4456 code: PathAttribute variants, config fields, UPDATE parser/encoder, loop prevention, reflection logic, ORIGINATOR_ID decision tiebreaker
- [x] 07-02-PLAN.md — Containerlab topology extension: add frr-rr RR client, openrouter.toml cluster_id

---

### Phase 8: NETCONF/YANG Management Interface
**Goal:** Provide a programmatic gRPC management interface so BGP configuration can be applied and queried without restarting the daemon or tearing down sessions.
**Requirements:** MGT-01, MGT-02, MGT-03, MGT-04
**Depends on:** Phase 7
**Plans:** 3/3 plans complete

Plans:
- [x] 08-01-PLAN.md — Proto schema, tonic deps, ManagementCommand enum, ManagementServer stub, AdjRibIn::all_routes_cloned()
- [x] 08-02-PLAN.md — RibCommand::SoftReconfig + handle_soft_reconfig in RibManager
- [x] 08-03-PLAN.md — Wire gRPC server into Router::run() + RibCommand::GetLocRib + management_addr config field

---

### Phase 9: Integration Lab Validation
**Goal:** Validate OpenRouter in a complete ISP topology against FRR peers — all protocol behaviour verified end-to-end, test suite reproducible.
**Requirements:** TST-04, TST-05, TST-06, TST-07
**Depends on:** Phase 8
**Plans:** 2/2 plans complete

Plans:
- [x] 09-01-PLAN.md — Finalize ISP topology (rename to openrouter-isp, management_addr, labs/README.md)
- [x] 09-02-PLAN.md — Integration test suite labs/run-tests.sh (eBGP, iBGP/RR, forwarding, smoke test)

</details>

---

## 🚧 v1.1 BGP Production Readiness (In Progress)

**Milestone Goal:** Make the BGP implementation production-grade by correctly handling all RFC-defined attributes, tracking per-session negotiated capabilities, and implementing Route Refresh and MRAI — enabling real-world interoperability with FRR and BIRD peers.

### Phase Details

### Phase 10: Attribute Completeness
**Goal:** Routes carry all RFC-defined attributes correctly through the router — unknown optional-transitive attributes forwarded (not discarded), Extended and Large Communities parsed and re-advertised, ATOMIC_AGGREGATE and AGGREGATOR encoded on re-advertisement, AS4_PATH/AS4_AGGREGATOR decoded and canonical AS_PATH reconstructed.
**Depends on:** Phase 9
**Requirements:** ATTR-01, ATTR-02, ATTR-03, ATTR-04, ATTR-05, ATTR-06, ATTR-07, ATTR-08, SESS-01, SESS-02, SESS-03
**Success Criteria** (what must be TRUE):
  1. A route carrying Extended Communities (type 16) received from an FRR peer is re-advertised to other peers with the communities intact and unchanged
  2. A route carrying Large Communities (type 32) received from an FRR peer is re-advertised to other peers with the communities intact and unchanged
  3. A route received with unknown optional-transitive attributes is re-advertised with those attributes forwarded and the PARTIAL bit set, not silently dropped
  4. ATOMIC_AGGREGATE and AGGREGATOR attributes present on a received route appear in the UPDATE re-advertised to peers
  5. In a topology with a simulated 2-byte ASN intermediate peer, AS_PATH reconstruction per RFC 6793 SS4.2.3 produces the correct canonical path, and AS4_PATH/AS4_AGGREGATOR are stripped before sending to 4-byte peers
**Plans:** 3/3 plans complete

Plans:
- [ ] 10-01-PLAN.md — Fix unknown optional-transitive forwarding + PARTIAL bit + ATOMIC_AGGREGATE/AGGREGATOR pass-through tests
- [ ] 10-02-PLAN.md — Extended Communities (type 16) and Large Communities (type 32) parse/encode
- [ ] 10-03-PLAN.md — AS4_PATH/AS4_AGGREGATOR parsing, RFC 6793 reconstruction, outbound stripping

---

### Phase 11: Capability Tracking and Session State
**Goal:** Each BGP session tracks what the peer actually negotiated — Route Refresh support, 4-byte ASN support, and hold time — so that per-session encoding decisions and operational queries reflect real negotiated state rather than assumptions.
**Depends on:** Phase 10
**Requirements:** SESS-04, SESS-05, SESS-06, SESS-07
**Success Criteria** (what must be TRUE):
  1. GetOperationalState gRPC response includes the negotiated hold time for each peer session
  2. A peer that did not advertise Route Refresh capability (code 2) in its OPEN does not receive ROUTE-REFRESH messages from the router
  3. Per-peer connect-retry interval is configurable and the router uses the configured value when reconnecting after a session drop
  4. When always-compare-med is enabled, the router selects the correct best path across routes from different ASes based on MED comparison
**Plans:** 2/2 plans complete

Plans:
- [ ] 11-01-PLAN.md — Expand PeerInfo capabilities + fix hardcoded peer_is_4byte + gRPC hold time
- [ ] 11-02-PLAN.md — Configurable connect-retry interval + always-compare-med

---

### Phase 12: Route Refresh, MRAI, Policy, and Interop Validation
**Goal:** The router handles the full Route Refresh lifecycle (receive, re-advertise, send), enforces MRAI per peer, supports Extended and Large Community match/set in route maps, and is validated against both FRR and BIRD peers in Containerlab.
**Depends on:** Phase 11
**Requirements:** RFRSH-01, RFRSH-02, RFRSH-03, RFRSH-04, RFRSH-05, RFRSH-06, RFRSH-07, POL-01, POL-02, POL-03, POL-04, INTOP-01, INTOP-02, INTOP-03
**Success Criteria** (what must be TRUE):
  1. After `clear bgp soft in` on an FRR peer, the router receives a ROUTE-REFRESH message and re-advertises its full Adj-RIB-Out for that peer followed by an End-of-RIB marker
  2. A gRPC soft-reconfig-in call causes the router to send a ROUTE-REFRESH to the peer (if the peer supports it) without tearing down the session
  3. UPDATE advertisements to a peer respect the configured MRAI — rapid route changes are batched and flushed when the MRAI timer expires, not sent immediately for every change
  4. A route map can match on and set Extended Community and Large Community values, and the resulting policy is applied correctly to routes passing through the RIB pipeline
  5. BIRD peer added to Containerlab topology sessions as Established, and integration tests confirm attribute pass-through and route refresh behavior with both FRR and BIRD peers
**Plans:** 4/4 plans complete

Plans:
- [ ] 12-01-PLAN.md — Route Refresh message type + receive handler + gRPC SoftReconfigIn
- [ ] 12-02-PLAN.md — MRAI timer enforcement per peer
- [ ] 12-03-PLAN.md — ExtCommunity and LargeCommunity match/set in route maps
- [ ] 12-04-PLAN.md — BIRD interop topology + integration tests

---

## Phases

- [x] **Phase 1: BGP Types, Codec, and FSM** — BGP wire types, FSM, framing, session task
- [x] **Phase 2: UPDATE Parsing and RIB Pipeline** — Attribute parsing, three-table RIB, 9-step decision
- [x] **Phase 3: Policy Engine** — Prefix lists, route maps, RFC 8212 enforcement
- [x] **Phase 4: FIB and Packet Forwarding** — Netlink FIB sync, next-hop reachability, end-to-end forwarding
- [x] **Phase 5: eBGP Peering** — AS_PATH prepend, NEXT_HOP rewrite, multi-peer
- [x] **Phase 6: iBGP Peering** — LOCAL_PREF, next-hop-self, split horizon
- [x] **Phase 7: Route Reflector** — ORIGINATOR_ID, CLUSTER_LIST, reflection rules
- [x] **Phase 8: NETCONF/YANG Management Interface** — gRPC management, soft-reconfig
- [x] **Phase 9: Integration Lab Validation** — Full ISP topology, automated test suite
- [x] **Phase 10: Attribute Completeness** — Fix unknown attr forwarding, Extended/Large Communities, AS4 interop (completed 2026-03-20)
- [x] **Phase 11: Capability Tracking and Session State** — Per-session negotiated state, hold time, connect-retry, MED (completed 2026-03-20)
- [x] **Phase 12: Route Refresh, MRAI, Policy, and Interop Validation** — Route Refresh lifecycle, MRAI, community policy, BIRD validation (completed 2026-03-20)

## Progress

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 1. BGP Types, Codec, and FSM | v1.0 | 4/4 | Complete | 2026-03-19 |
| 2. UPDATE Parsing and RIB Pipeline | v1.0 | 4/4 | Complete | 2026-03-19 |
| 3. Policy Engine | v1.0 | 2/2 | Complete | 2026-03-19 |
| 4. FIB and Packet Forwarding | v1.0 | 3/3 | Complete | 2026-03-19 |
| 5. eBGP Peering | v1.0 | 2/2 | Complete | 2026-03-19 |
| 6. iBGP Peering | v1.0 | 2/2 | Complete | 2026-03-19 |
| 7. Route Reflector | v1.0 | 2/2 | Complete | 2026-03-19 |
| 8. NETCONF/YANG Management Interface | v1.0 | 3/3 | Complete | 2026-03-19 |
| 9. Integration Lab Validation | v1.0 | 2/2 | Complete | 2026-03-19 |
| 10. Attribute Completeness | v1.1 | 3/3 | Complete | 2026-03-20 |
| 11. Capability Tracking and Session State | v1.1 | 2/2 | Complete | 2026-03-20 |
| 12. Route Refresh, MRAI, Policy, and Interop Validation | 4/4 | Complete   | 2026-03-20 | - |

---

*Roadmap updated: 2026-03-20*
*v1.1 phases: 10-12 | Granularity: fine | v1.1 coverage: 29/29 requirements*
