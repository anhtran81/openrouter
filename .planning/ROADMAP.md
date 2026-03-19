# Roadmap: OpenRouter v1

## Milestone: v1.0 — BGP Router in ISP Lab Topology

**Target:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology.
**Granularity:** Fine (9 phases — derived from natural implementation boundaries)
**Coverage:** 55/55 v1 requirements mapped

---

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
**Key deliverables:**
- BGP wire types: `Prefix`, `PathAttributes`, `OpenMessage`, `UpdateMessage`, `KeepaliveMessage`, `NotificationMessage` structs
- `BgpCodec` implementing `tokio_util::codec::Decoder/Encoder` — cancel-safe framing (addresses Pitfall 7)
- 6-state FSM as exhaustive `match (state, event) -> (state, Vec<Action>)` — covers all 28 RFC 4271 §8 events (addresses Pitfall 3)
- Capabilities negotiation in OPEN: 4-byte ASN (RFC 6793), unknown capabilities silently ignored per RFC 5492 (addresses Pitfall 12)
- Hold timer negotiated to `min(local, peer)`, keepalive at 1/3 negotiated hold time (addresses Pitfall 13)
- SendHoldTimer implementation per RFC 9687 (addresses Pitfall 9)
- Connection collision detection per RFC 4271 §6.8 (addresses Pitfall 6)
- FSM error subcodes per RFC 6608
- Peer task as Tokio actor: `Framed<TcpStream, BgpCodec>` + `tokio::select!` over FSM events, timers, and admin commands
- Peer Manager: spawns/restarts peer tasks, accepts incoming TCP on port 179, whitelists configured peer addresses
- Unit test suite: exhaustive FSM state/event coverage (TST-01) — every state transition verified before integration
- Containerlab IP/AS addressing scheme documented in `labs/topology-plan.md` for use in all subsequent phases
- FRR session reaches `Established` in Containerlab single-peer smoke test

---

### Phase 2: UPDATE Parsing and RIB Pipeline
**Goal:** Receive UPDATE messages from FRR, parse all path attributes correctly, store routes in the three-table RIB, and select the best path via the full 9-step decision process.
**Requirements:** RTE-01, RTE-02, RTE-03, RTE-04, RTE-05, RTE-06, RTE-07, RTE-08, RTE-09, TST-02, TST-03
**Depends on:** Phase 1
**Plans:** 4/4 plans complete

Plans:
- [ ] 02-01-PLAN.md — Path attribute types, UPDATE wire parser, RFC 7606 error handling
- [ ] 02-02-PLAN.md — Three-table RIB data structures (AdjRibIn, LocRib, AdjRibOut)
- [ ] 02-03-PLAN.md — 9-step BGP decision process as pure functions (TDD)
- [ ] 02-04-PLAN.md — RibManager Tokio actor + session wiring + UPDATE packing
**Key deliverables:**
- UPDATE parser: mandatory attributes (ORIGIN, AS_PATH, NEXT_HOP), well-known discretionary (LOCAL_PREF, ATOMIC_AGGREGATE), optional (MED, COMMUNITY, AGGREGATOR)
- RFC 7606 error handling built into the parser from the first commit — treat-as-withdraw for optional-transitive attributes, not session reset (addresses Pitfall 1)
- No `unwrap()` or `expect()` in any parsing code path (addresses Pitfall 2)
- BGP communities (RFC 1997): parse, store, propagate
- Three-table RIB: `AdjRibIn` (raw per-peer), `LocRib` (best-path), `AdjRibOut` (per-peer to-advertise)
- RIB Manager as Tokio actor: receives `RibCommand` from peer tasks, owns all three tables, never accessed via `Mutex`
- Decision process: RFC 4271 §9.1 full 9-step comparator as pure functions in `decision/` module — MED compared only within same neighbouring AS (addresses Pitfall 8), LOCAL_PREF iBGP-only, WEIGHT never wire-encoded
- UPDATE packing: batch NLRI with identical attributes into single UPDATE messages (addresses Pitfall 17)
- Withdrawal correctly removes all stored attributes from Adj-RIB-In (addresses Pitfall 18)
- AS_PATH length counting: AS_SEQUENCE segments only, AS_SET counts as 1 (addresses Pitfall 19)
- Unit tests: every decision process step with constructed route sets (TST-02), UPDATE parsing including malformed attributes (TST-03)

---

### Phase 3: Policy Engine
**Goal:** Filter and transform routes through prefix lists and route maps so FRR's RFC 8212 enforcement is satisfied and real ISP policy can be expressed.
**Requirements:** POL-01, POL-02, POL-03, POL-04, POL-05
**Depends on:** Phase 2
**Plans:** 2/2 plans complete

Plans:
- [ ] 03-01-PLAN.md — Policy module (prefix_list, route_map, mod) with full TDD + config type extensions
- [ ] 03-02-PLAN.md — RibManager integration (apply_inbound/apply_outbound wiring) + FRR lab config update
**Key deliverables:**
- `policy/` module: pure functions `apply_inbound(route, config) -> Option<Route>` and `apply_outbound` — no state, independently unit-testable
- Prefix list matching: inbound and outbound, with ge/le prefix-length range operators
- Route map evaluation: ordered match/set clauses, default deny at end
- Route map match conditions: prefix-list, community, AS path
- Route map set actions: local-pref, community, next-hop, MED
- RFC 8212 enforcement: eBGP routes rejected without explicit inbound policy — FRR will not produce usable routes without this
- Policy integrated into RIB Manager pipeline: Adj-RIB-In → inbound policy → decision process → Loc-RIB → outbound policy → Adj-RIB-Out
- FRR eBGP session with route exchange validated in Containerlab: routes flow through policy, appear in Loc-RIB

---

### Phase 4: FIB and Packet Forwarding
**Goal:** Install best-path routes into the Linux kernel FIB via Netlink so packets are actually forwarded — turning a BGP speaker into a router.
**Requirements:** FWD-01, FWD-02, FWD-03, FWD-04, FWD-05
**Depends on:** Phase 3
**Plans:** 3/3 plans complete

Plans:
- [ ] 04-01-PLAN.md — FibSink trait + FibSyncTask reconcile actor with unit tests
- [ ] 04-02-PLAN.md — NetlinkFib (rtnetlink 0.20) + RibManager FIB wiring + next-hop reachability filter
- [ ] 04-03-PLAN.md — Router wiring + Containerlab end-to-end forwarding validation
**Key deliverables:**
- `fib/` module with `FibInterface` trait — `MockFib` for tests, `NetlinkFib` for production
- FIB Sync Task as Tokio actor: owns `rtnetlink::Handle`, maintains "last-pushed" snapshot, issues only necessary `RTM_NEWROUTE`/`RTM_DELROUTE` diffs — idempotent and recoverable
- Next-hop reachability validated before kernel installation — routes with unresolvable next-hops excluded from FIB with explicit log message ("route X/Y rejected: next-hop Z not reachable") (addresses Pitfall 14)
- Withdrawn routes deleted from kernel FIB promptly
- FIB installation failures logged with reason code (FWD-05)
- Separation between BGP RIB (all learned routes) and kernel FIB (forwarding-ready subset) maintained explicitly
- End-to-end forwarding validated in Containerlab: `ip route show` on OpenRouter shows FRR-advertised prefixes; `ping` across topology succeeds (FWD-04)

---

### Phase 5: eBGP Peering
**Goal:** Exchange routes with external AS peers correctly — AS_PATH prepended, NEXT_HOP set to local interface, multiple simultaneous eBGP sessions operating independently.
**Requirements:** EBG-01, EBG-02, EBG-03, EBG-04
**Depends on:** Phase 4
**Plans:** 2/2 plans complete

Plans:
- [ ] 05-01-PLAN.md — eBGP attribute transformation (AS_PATH prepend, NEXT_HOP rewrite) + outbound UPDATE pipeline wiring
- [ ] 05-02-PLAN.md — Containerlab two-peer eBGP validation (frr-1 AS 65001 + frr-2 AS 65002)
**Key deliverables:**
- eBGP peer configuration: `remote-as` in different AS, TTL=1 on outbound TCP (interface IP peering in Containerlab — no loopback/multihop complexity in v1)
- AS_PATH prepend: own AS prepended to AS_SEQUENCE on every eBGP advertisement (EBG-02)
- NEXT_HOP set to outbound interface address for eBGP peers (EBG-03)
- Peer isolation verified: hold timer expiry on peer A does not disrupt peers B and C
- Multiple simultaneous eBGP sessions in Containerlab: OpenRouter peers with two FRR nodes in different ASes simultaneously, both sessions stable, routes from both peers appear in Loc-RIB with correct AS paths

---

### Phase 6: iBGP Peering
**Goal:** Exchange routes with internal AS peers correctly — no AS path modification, LOCAL_PREF propagated within the AS, next-hop-self applied so iBGP-learned routes reach the FIB.
**Requirements:** IBG-01, IBG-02, IBG-03, IBG-04
**Depends on:** Phase 5
**Plans:** 2/2 plans complete

Plans:
- [ ] 06-01-PLAN.md — iBGP attribute processing: normalize_local_pref, apply_ibgp_outbound_attrs, split horizon, LOCAL_PREF eBGP strip (13 new unit tests)
- [ ] 06-02-PLAN.md — Containerlab topology extension: add frr-3 iBGP peer (AS 65000, 10.0.0.9)
**Key deliverables:**
- iBGP peer configuration: `remote-as` matching local AS
- AS_PATH not prepended for iBGP advertisements (IBG-02)
- LOCAL_PREF propagated within the AS: received from iBGP peers, reflected in path selection, included in iBGP advertisements (IBG-04)
- next-hop-self implemented as a required iBGP feature — not optional (IBG-03): iBGP advertisements use local interface address as NEXT_HOP so eBGP-learned next-hops are reachable (addresses Pitfall 4)
- FIB installation validated for iBGP-learned routes: routes appear in kernel FIB with reachable next-hops, not just in BGP RIB (addresses Pitfall 4 "looks done but isn't")
- Containerlab test: OpenRouter with two FRR iBGP clients — routes from one client visible in the other, FIB populated, pings succeed

---

### Phase 7: Route Reflector
**Goal:** Eliminate the iBGP full-mesh requirement by operating as a route reflector — reflecting routes between clients and non-clients with correct loop prevention attributes.
**Requirements:** RR-01, RR-02, RR-03, RR-04, RR-05, RR-06
**Depends on:** Phase 6
**Plans:** 2/2 plans complete

Plans:
- [ ] 07-01-PLAN.md — RFC 4456 code: PathAttribute variants, config fields, UPDATE parser/encoder, loop prevention, reflection logic, ORIGINATOR_ID decision tiebreaker
- [ ] 07-02-PLAN.md — Containerlab topology extension: add frr-rr RR client, openrouter.toml cluster_id
**Key deliverables:**
- Route reflector role configurable per-peer: distinguish RR clients from non-clients
- ORIGINATOR_ID (type 9): added on first reflection, set to BGP ID of route originator (RR-02)
- CLUSTER_LIST (type 10): own CLUSTER_ID prepended on each reflection (RR-03)
- ORIGINATOR_ID loop prevention: drop route if ORIGINATOR_ID matches own BGP Identifier (RR-04)
- CLUSTER_LIST loop prevention: drop route if own CLUSTER_ID is in CLUSTER_LIST (RR-05)
- Correct reflection rules: client routes reflected to all peers (clients + non-clients); non-client routes reflected to clients only (RR-06)
- Explicit cluster-id configuration: never rely on router-id as cluster-id default (addresses Pitfall 5)
- Containerlab test with two RRs: both sharing the same cluster-id, routes correctly reflected, no double-reflection, CLUSTER_LIST verified on received routes (addresses Pitfall 5 two-RR requirement)

---

### Phase 8: NETCONF/YANG Management Interface
**Goal:** Provide a programmatic gRPC management interface so BGP configuration can be applied and queried without restarting the daemon or tearing down sessions. (Research determined gRPC/tonic is the v1 implementation; NETCONF/YANG is deferred to v2 — libyang4 not in stable repos, yang4 too new.)
**Requirements:** MGT-01, MGT-02, MGT-03, MGT-04
**Depends on:** Phase 7
**Plans:** 3/3 plans complete
**Key deliverables:**
- gRPC service definition: `proto/openrouter.proto` — GetConfig, EditConfig, Get RPCs covering all RouterConfig fields (serves as schema contract equivalent to YANG — MGT-02)
- `tonic` gRPC server spawned in `Router::run()` on configurable address (default `[::]:50051`) — MGT-01
- ManagementCommand actor channel: gRPC handlers send commands to Router event loop; never touch RIB or FSM directly
- GetConfig and EditConfig RPC handlers with `RouterConfig` ↔ proto conversion (MGT-03)
- Get RPC returns operational state: BGP neighbor summary + Loc-RIB dump (MGT-03)
- `RibCommand::SoftReconfig`: replays Adj-RIB-In through new inbound policy without tearing down BGP sessions (MGT-04)
- `AdjRibIn::all_routes_cloned()` for snapshot-and-replay in soft reconfiguration
- `management_addr` field in RouterConfig for configurable gRPC listen address

Plans:
- [ ] 08-01-PLAN.md — Proto schema, tonic deps, ManagementCommand enum, ManagementServer stub, AdjRibIn::all_routes_cloned()
- [ ] 08-02-PLAN.md — RibCommand::SoftReconfig + handle_soft_reconfig in RibManager
- [ ] 08-03-PLAN.md — Wire gRPC server into Router::run() + RibCommand::GetLocRib + management_addr config field

---

### Phase 9: Integration Lab Validation
**Goal:** Validate OpenRouter in a complete ISP topology against FRR peers — all protocol behaviour verified end-to-end, test suite reproducible.
**Requirements:** TST-04, TST-05, TST-06, TST-07
**Depends on:** Phase 8
**Plans:** 1/2 plans executed
**Key deliverables:**
- Containerlab topology YAML: multi-AS ISP scenario — two eBGP upstream FRR peers (different ASes), iBGP full mesh or RR topology, customer prefixes, using the addressing scheme from Phase 1
- Automated test assertions on route tables: FRR's `show bgp summary` and OpenRouter's Loc-RIB compared programmatically (TST-04)
- iBGP + route reflector integration test: two FRR RR clients receive each other's routes via OpenRouter RR, ORIGINATOR_ID and CLUSTER_LIST verified (TST-05)
- End-to-end packet forwarding test: ping from one container through OpenRouter's FIB to a prefix advertised by an eBGP peer (TST-06)
- ISP topology smoke test: all eBGP and iBGP sessions stable, routes from all sources in Loc-RIB, traffic forwarded correctly (TST-07)
- Regression test suite for pitfall scenarios: malformed-attribute session resilience (RFC 7606), hold timer expiry peer isolation, CLUSTER_LIST loop prevention with two RRs
- Topology design pinned in `labs/isp-topology/` with README covering IP/AS assignments

Plans:
- [ ] 09-01-PLAN.md — Finalize ISP topology (rename to openrouter-isp, management_addr, labs/README.md)
- [ ] 09-02-PLAN.md — Integration test suite labs/run-tests.sh (eBGP, iBGP/RR, forwarding, smoke test)

---

## Phase Dependency Graph

```
Phase 1 (Types + Codec + FSM)
  └─► Phase 2 (UPDATE Parsing + RIB)
        └─► Phase 3 (Policy Engine)
              └─► Phase 4 (FIB + Forwarding)
                    └─► Phase 5 (eBGP Peering)
                          └─► Phase 6 (iBGP Peering)
                                └─► Phase 7 (Route Reflector)
                                      └─► Phase 8 (NETCONF/YANG)
                                            └─► Phase 9 (Integration Lab)
```

Each phase has an independently verifiable output. Phases 1-4 can be tested without real BGP peers (unit tests + mock FIB). Phases 5-7 use Containerlab with FRR. Phases 8-9 validate the complete system.

---

## Requirement Coverage

| Requirement Group | Count | Phase |
|-------------------|-------|-------|
| SES-01..11 | 11 | Phase 1 |
| TST-01 | 1 | Phase 1 |
| TST-02..03 | 2 | 4/4 | Complete   | 2026-03-19 | 5 | 2/2 | Complete   | 2026-03-19 | 5 | Phase 4 |
| EBG-01..04 | 4 | 3/3 | Complete   | 2026-03-19 | 4 | Phase 6 |
| RR-01..06 | 6 | 2/2 | Complete   | 2026-03-19 | 4 | Phase 8 |
| TST-04..07 | 4 | Phase 9 |
| **Total** | **55** | — |

All 55 v1 requirements mapped. No orphans.

Note: SES(11) + RTE(9) + POL(5) + FWD(5) + EBG(4) + IBG(4) + RR(6) + MGT(4) + TST(7) = 55. The prior count of 50 in REQUIREMENTS.md undercounted TST (7 items: TST-01 through TST-07).

---

## Success Criteria

From PROJECT.md — the project is done when:

1. OpenRouter establishes BGP sessions with FRR peers in a Containerlab ISP topology and does not drop sessions spuriously
2. OpenRouter exchanges routes with eBGP peers — routes appear in Loc-RIB with correct AS_PATH, NEXT_HOP, and path attributes
3. OpenRouter exchanges routes with iBGP peers via a route reflector — ORIGINATOR_ID and CLUSTER_LIST loop prevention verified
4. OpenRouter installs best-path routes into the Linux kernel FIB via Netlink — `ip route show` reflects the BGP routing table
5. Traffic is forwarded end-to-end through OpenRouter in the ISP topology — pings succeed through the router's kernel FIB
6. Route filtering with prefix lists and route maps works correctly — RFC 8212 satisfied, routes can be permitted/denied/modified by policy
7. NETCONF `edit-config` can add and configure peers, and `get-config` returns current state — no session restart required
8. Soft reconfiguration applies policy changes without tearing down BGP sessions

---

## Risk Register

| Risk | Impact | Mitigation | Phase |
|------|--------|------------|-------|
| `tokio::select!` cancel-unsafe framing causes sporadic message loss | HIGH — requires I/O layer rewrite if missed | Use `tokio_util::codec::Framed` from first commit; never switch architecture mid-project | Phase 1 |
| Incomplete FSM (missing error transitions) causes silent state corruption | HIGH — requires FSM rewrite if found late | Implement as exhaustive `match (state, event)`; compiler enforces completeness; test all 28 RFC §8 events | Phase 1 |
| RFC 7606 not implemented — malformed optional attributes cause permanent session-flap with FRR | MEDIUM — targeted fix but requires revisiting parser | Build RFC 7606 into UPDATE parser before any FRR integration test | Phase 2 |
| RFC 8212 enforcement blocks eBGP route exchange until policy engine exists | MEDIUM — FRR sessions Established but no routes flow | Use `no bgp ebgp-requires-policy` stub in FRR during Phases 1-2 testing; Phase 3 removes the workaround | Phases 2-3 |
| Wrong BGP decision process — MED compared across ASes or LOCAL_PREF applied to eBGP routes | MEDIUM — wrong best-path, hard to detect without FRR cross-validation | Unit-test every decision step before integration; explicit tests for MED same-AS rule | Phase 2 |
| iBGP routes not installed in FIB — next-hop unresolvable, traffic silently blackholed | MEDIUM — invisible without explicit logging | next-hop-self is mandatory iBGP feature; log FIB installation failures with reason | Phase 6 |
| Route reflector CLUSTER_LIST loop prevention broken with two RRs | MEDIUM — only manifests with redundant RRs | Test with two RRs sharing same cluster-id before declaring RR complete | Phase 7 |
| No off-the-shelf Rust NETCONF server — `russh` + `yang4` + `libyang4` FFI is highest-risk stack component | HIGH — may require fallback to gRPC | Run proof-of-concept spike before Phase 8 planning; fallback plan: `tonic` gRPC interface for v1 | Phase 8 |
| `libyang4` not available as package in Containerlab container base image | MEDIUM — blocks Phase 8 testing | Verify package availability before Phase 8; if missing, build from source in Dockerfile | Phase 8 |
| Containerlab topology IP/AS numbering inconsistency across phases | LOW — confusing debugging | Sketch topology IP/AS scheme in Phase 1 and pin it in `labs/topology-plan.md` for all subsequent phases | Phase 1 |

---

## Research Flags

Phases requiring deeper research before planning:

- **Phase 8 (NETCONF/YANG):** Verify `russh` crate maintenance status (last release date, open issues). Run a standalone proof-of-concept integrating `yang4` + `libyang4` FFI before committing to YANG model scope. Define YANG schema scope before Phase 8 planning — covering only what is needed to configure all v1 BGP features. Confirm `libyang4` is installable in the target Containerlab Docker base image.

Phases with well-documented patterns (no additional research needed):

- **Phase 1:** RFC 4271 §8 FSM table is the specification. Holo (`holo-routing/holo`) is the Rust code reference. `tokio_util::codec` docs cover Framed usage.
- **Phase 2:** RFC 4271 §9.1 decision process fully specified. RFC 7606 error table is explicit. Pitfall research documents all edge cases.
- **Phase 3:** FRR docs explain RFC 8212 enforcement. Policy engine is pure functions — straightforward to implement and test.
- **Phase 4:** `rtnetlink` 0.14 API is well-documented. Holo shows the FIB sync pattern.
- **Phase 5:** eBGP behaviour is fully specified in RFC 4271. FRR Containerlab examples available.
- **Phase 6:** iBGP and next-hop-self are well-specified. Pitfall 4 documents the next-hop failure mode.
- **Phase 7:** RFC 4456 is unambiguous. ipSpace.net cluster-id analysis documents the two-RR pitfall.
- **Phase 9:** Containerlab + FRR integration is well-documented with multiple reference topologies (`martimy/clab-bgp-frr`).

---

*Roadmap created: 2026-03-19*
*Phases: 9 | Granularity: fine | Coverage: 55/55 requirements*
