---
gsd_state_version: 1.0
milestone: v1.0
milestone_name: — BGP Router in ISP Lab Topology
status: unknown
stopped_at: Completed 09-02-PLAN.md
last_updated: "2026-03-19T11:08:11.950Z"
progress:
  total_phases: 9
  completed_phases: 9
  total_plans: 24
  completed_plans: 24
---

# Project State: OpenRouter

## Current Phase

Phase 9: Integration Lab Validation — **Complete** (Plan 02 complete)

## Progress

- [x] PROJECT.md created
- [x] Research completed (Stack, Features, Architecture, Pitfalls)
- [x] REQUIREMENTS.md defined (55 v1 requirements)
- [x] ROADMAP.md created (9 phases)
- [x] Phase 1 planned
- [x] Phase 1 Plan 01 executed (BGP wire types, BgpCodec, capabilities)
- [x] Phase 1 Plan 02 executed (BGP FSM — pure state machine with 21 tests)
- [x] Phase 1 Plan 03 executed (Session task + Peer Manager + collision detection)
- [x] Phase 1 Plan 04 executed (Lab topology plan + Containerlab FRR smoke test files)
- [x] Phase 1 executed
- [x] Phase 2 Plan 01 executed (UPDATE wire parser + PathAttribute types, RFC 7606 error handling, 19 new tests)
- [x] Phase 2 Plan 02 executed (RIB tables: AdjRibIn, LocRib, AdjRibOut with 28 unit tests)
- [x] Phase 2 Plan 03 executed (BGP decision process: compare_routes + select_best, RFC 4271 §9.1.2 nine-step algorithm, 18 unit tests)
- [x] Phase 2 Plan 04 executed (RibManager Tokio actor + session.rs UPDATE pipeline wiring, 6 new tests, full RFC 7606 error handling)
- [x] Phase 2 executed
- [x] Phase 3 Plan 01 executed (Policy engine: prefix list ge/le matching, route map evaluation, RFC 8212 eBGP enforcement, 24 new tests)
- [x] Phase 3 Plan 02 executed (RibManager wired to policy engine: apply_inbound/apply_outbound in pipeline, RFC 8212 live enforcement, FRR workaround removed, 7 new tests)
- [x] Phase 4 Plan 01 executed (FibSink trait + FibSyncTask reconcile actor, MockFibSink, 7 unit tests, rtnetlink = 0.20 added)
- [x] Phase 4 Plan 02 executed (NetlinkFib via rtnetlink 0.20 RouteMessageBuilder, RibManager FIB wiring with connected_prefixes reachability filter, 6 new tests, 176 total)
- [x] Phase 4 Plan 03 executed (Router::run() wired FibSyncTask + NetlinkFib + RibManager, PeerManager carries rib_tx to peer_session_task, complete BGP-to-kernel-FIB pipeline)
- [x] Phase 5 Plan 01 executed (eBGP outbound UPDATE pipeline: AS_PATH prepend + NEXT_HOP rewrite via apply_ebgp_outbound_attrs, send_outbound_updates dispatching to real peer session tasks, real cmd_tx wired through PeerManager, 188 total tests)
- [x] Phase 5 Plan 02 executed (Two-peer Containerlab topology: frr-1 AS 65001 + frr-2 AS 65002, openrouter.toml with local_address + PERMIT-ALL route map, RFC 8212-compliant FRR configs, EBG-01 + EBG-04 satisfied)
- [x] Phase 6 Plan 01 executed (iBGP route processing: normalize_local_pref IBG-04, apply_ibgp_outbound_attrs IBG-02+IBG-03, split horizon IBG-01, LOCAL_PREF strip eBGP outbound, 12 new tests, 200 total)
- [x] Phase 6 Plan 02 executed (Containerlab topology extended: frr-3 iBGP peer AS 65000 on 10.0.0.8/30, openrouter.toml iBGP peer + connected_prefixes, IBG-01 + IBG-03 satisfied)
- [x] Phase 6 executed
- [x] Phase 7 Plan 01 executed (RFC 4456 Route Reflector: OriginatorId/ClusterList attrs, loop prevention, should_reflect three-case matrix, apply_rr_outbound_attrs, eBGP strip, effective_bgp_id tiebreaker, 225 tests)
- [x] Phase 7 Plan 02 executed (Containerlab topology extended: frr-rr RR client AS 65000 on 10.0.0.12/30, cluster_id=10.0.0.1, both iBGP peers marked rr_client=true, RR-01/RR-03/RR-05/RR-06 satisfied)
- [x] Phase 7 executed
- [x] Phase 8 Plan 01 executed (gRPC ManagementService: GetOperationalState + ApplyConfig via tonic 0.14, proto/openrouter.proto, ManagementServer actor with management_tx channel)
- [x] Phase 8 Plan 02 executed (NETCONF soft-reconfig: handle_soft_reconfig rebuilds PolicyDb + replays Adj-RIB-In, GetLocRib oneshot query, select_and_install_best_for_prefix helper)
- [x] Phase 8 Plan 03 executed (Router::run() wires ManagementServer with management_addr from config, management module added to binary mod tree)
- [x] Phase 8 executed
- [x] Phase 9 Plan 01 executed (topology.clab.yml renamed to openrouter-isp, management_addr=[::]:50051 added to openrouter.toml, labs/README.md written with 149 lines)
- [x] Phase 9 Plan 02 executed (labs/run-tests.sh — 326-line integration test suite covering TST-04 eBGP, TST-05 iBGP RR, TST-06 FIB, TST-07 smoke)
- [x] Phase 9 executed

## Phase Status

| Phase | Status | Started | Completed |
|-------|--------|---------|-----------|
| 1 - BGP Types, Codec, and FSM | Complete | 2026-03-19 | 2026-03-19 |
| 2 - UPDATE Parsing and RIB Pipeline | Complete | 2026-03-19 | 2026-03-19 |
| 3 - Policy Engine | Complete | 2026-03-19 | 2026-03-19 |
| 4 - FIB and Packet Forwarding | Complete | 2026-03-19 | 2026-03-19 |
| 5 - eBGP Peering | Complete | 2026-03-19 | 2026-03-19 |
| 6 - iBGP Peering | Complete | 2026-03-19 | 2026-03-19 |
| 7 - Route Reflector | Complete | 2026-03-19 | 2026-03-19 |
| 8 - NETCONF/YANG Management Interface | Complete | 2026-03-19 | 2026-03-19 |
| 9 - Integration Lab Validation | Complete | 2026-03-19 | 2026-03-19 |

## Decisions Log

| Date | Decision | Rationale |
|------|----------|-----------|
| 2026-03-19 | BGP first, other protocols later | Most interesting for ISP work, manageable scope |
| 2026-03-19 | Rust implementation | Memory safety + performance + learning goal |
| 2026-03-19 | Software-only on commodity hardware | Keeps scope to code |
| 2026-03-19 | 9-phase fine granularity | Split at natural seams: UPDATE/Policy, FIB/eBGP, iBGP/RR |
| 2026-03-19 | NETCONF/YANG deferred to Phase 8 | Highest-risk component, needs stable BGP data structures first |
| 2026-03-19 | Single binary crate with lib.rs (not workspace) | Keeps it simple; lib.rs needed for cargo test --lib |
| 2026-03-19 | anyhow pinned to 1.x (plan said 2.x) | anyhow v2 does not exist on crates.io; 1.x is current stable |
| 2026-03-19 | UPDATE opaque Vec<u8> in Phase 1 | Phase 2 will parse UPDATE path attributes |
| 2026-03-19 | FSM clones state at top of handle() | Avoids Rust borrow conflicts in exhaustive match on (State, Event) |
| 2026-03-19 | ManualStop in Idle is a no-op | No TCP connection exists, so no messages or cleanup needed |
| 2026-03-19 | TcpConnectionFails in OpenSent → Active | Preserves retry possibility per RFC 4271 (not → Idle) |
| 2026-03-19 | futures = 0.3 added for StreamExt/SinkExt on Framed | tokio-util 0.7 Framed implements Stream via futures-core but .next() requires external StreamExt |
| 2026-03-19 | CloseTcpConnection deferred to end of action batch | FSM already orders Notification before Close; deferred close guarantees async send completes first |
| 2026-03-19 | InitiateTcpConnect no-op in session task | PeerManager retry loop owns reconnect; session task does not self-reconnect |
| 2026-03-19 | IP/AS scheme pinned in labs/topology-plan.md | AS 65000 openrouter, AS 65001 frr-1, AS 65002 frr-2 — do not change in subsequent phases |
| 2026-03-19 | no bgp ebgp-requires-policy in FRR is Phase 1-2 workaround | RFC 8212 satisfied by Phase 3 policy engine; must be removed from frr.conf when Phase 3 is complete |
| 2026-03-19 | RFC 7606 three-way error handling in UPDATE parser | SessionReset for ORIGIN/AS_PATH, TreatAsWithdraw for NEXT_HOP/LOCAL_PREF, AttributeDiscard for MED/COMMUNITY/AGGREGATOR — per RFC 7606 §2 table |
| 2026-03-19 | AS_SET counts as 1 in as_path_length() | RFC 4271 §9.1.2.2 spec; plan acceptance criterion of 3 for mixed path appears to be a typo (correct is 2) |
| 2026-03-19 | 4-byte ASN format assumed for all AS_PATH parsing | peer_has_4byte_asn=true always; 2-byte AS_PATH not supported in Phase 2 |
| 2026-03-19 | HashMap<(Ipv4Addr, u8), Route> for AdjRibIn inner table | Avoids iptrie API uncertainty from research; correct at lab scale |
| 2026-03-19 | HashMap<Ipv4Network, Route> for LocRib | Ipv4Network is Hash+Eq in ipnetwork 0.20; direct use as key avoids reconstruction |
| 2026-03-19 | Option<Ordering> chain for compare_routes | Each step returns None (tie) or Some(ord); .or_else() composes all 9 steps cleanly, each independently readable |
| 2026-03-19 | Missing MED treated as 0 in step_med | No-MED route beats MED=100 route from same AS — explicit plan requirement |
| 2026-03-19 | RibManager synchronous inner handlers | handle_update/handle_peer_down are sync methods enabling unit testing without Tokio runtime |
| 2026-03-19 | pack_updates uses encode_update() as fingerprint | Deterministic attribute grouping for NLRI packing without manual serialization |
| 2026-03-19 | SessionState struct in session.rs | Tracks peer_is_ibgp and PeerInfo set from ReportSessionEstablished action for UPDATE routing |
| 2026-03-19 | rib_tx: None in peer_manager.rs for now | Phase 3 Router will wire the RibManager channel to peer_session_task calls |
| 2026-03-19 | Policy types in config/types.rs; logic in src/policy/ | Clean separation: TOML deserialization in config, pure function engine in policy/ |
| 2026-03-19 | Set actions mutate a clone, not the original route | apply_inbound/apply_outbound have no side effects on caller's Route |
| 2026-03-19 | RFC 8212: eBGP with no route map → reject; iBGP with no policy → pass-through | Enforced in apply_inbound and apply_outbound at the policy engine boundary |
| 2026-03-19 | Named route map not found in PolicyDb → implicit deny | Misconfiguration treated as reject to avoid silent policy bypass |
| 2026-03-19 | populate_adj_rib_out does full Loc-RIB rebuild per call | Acceptable at lab scale; simpler correctness reasoning than incremental updates |
| 2026-03-19 | Unknown peer in peer_policy_config defaults to eBGP=true | Conservative RFC 8212 enforcement — unknown peers get full policy requirement |
| 2026-03-19 | handle_peer_down removes from peer_senders before populate_adj_rib_out | Ensures downed peer gets no adj_rib_out entry in the same call |
| 2026-03-19 | async-trait used for FibSink instead of RPITIT | mockall 0.12 does not support return-position impl Trait in traits on stable Rust 2021 |
| 2026-03-19 | MockFibSink .returning() returns Result directly (not Box::pin) | async_trait desugars trait so mock sees sync return type |
| 2026-03-19 | No del_route on gateway change — add_route overwrites | del_route only for prefixes absent from new snapshot |
| 2026-03-19 | async_trait applied on NetlinkFib FibSink impl | matches Plan 01 trait definition using async-trait crate; mockall 0.12 requires it |
| 2026-03-19 | try_send in trigger_fib_sync — channel-full drops sync | pending sync means reconcile is already queued; coalescing intentional at lab scale |
| 2026-03-19 | connected_prefixes serde(default) → empty Vec | existing configs work; empty vec means all next-hops excluded with tracing::warn |
| 2026-03-19 | Dummy PeerCommand sender in PeerUp at Router level | RibManager needs sender for adj_rib_out tracking; actual outbound UPDATE sending is Phase 5+; dummy acceptable for Phase 4 FIB validation |
| 2026-03-19 | rib_tx via PeerManager.with_rib() not Router event loop forwarding | peer_session_task sends RibCommand::UpdateReceived directly; avoids double-hop through Router |
| 2026-03-19 | mod fib + mod policy added to main.rs binary crate | missing from binary's module tree; lib.rs already had them; caused unresolved import in router.rs |
| 2026-03-19 | apply_ebgp_outbound_attrs as free function in manager.rs | enables direct unit testing without constructing a full RibManager; eBGP gate lives in populate_adj_rib_out |
| 2026-03-19 | PeerManager uses own pm_event_tx channel (created in run()) | session tasks send to PeerManager first; PeerManager extracts cmd_tx from SessionEstablished and sends real RibCommand::PeerUp to RibManager |
| 2026-03-19 | Dummy PeerCommand sender in router.rs removed | PeerManager.handle_peer_event now sends RibCommand::PeerUp with real cmd_tx; Router coordinator is observer only |
| 2026-03-19 | send_outbound_updates uses try_send | non-blocking; full channel means next Loc-RIB change retries; no backpressure needed at lab scale |
| 2026-03-19 | router_id updated to 192.168.0.1 in openrouter.toml | Per topology-plan.md pinned scheme; old single-peer config had 10.0.0.2 which was incorrect |
| 2026-03-19 | frr-1 and frr-2 use EXPORT-CUSTOMER outbound map (prefix-list match) | More operationally correct than PERMIT-ALL out; only advertises owned customer prefix |
| 2026-03-19 | normalize_local_pref as free function in manager.rs | adds LOCAL_PREF=100 for eBGP inbound, passes iBGP unchanged — IBG-04 |
| 2026-03-19 | iBGP split horizon check before apply_outbound in populate_adj_rib_out | skips iBGP-learned routes for iBGP peers (RFC 4271 §9.1.3), allows for eBGP peers — IBG-01 |
| 2026-03-19 | apply_ibgp_outbound_attrs rewrites NEXT_HOP to local interface address without touching AS_PATH | IBG-02 + IBG-03; free function for direct unit testability |
| 2026-03-19 | LOCAL_PREF strip added to apply_ebgp_outbound_attrs before return | MUST NOT be sent to eBGP peers per RFC 4271 §5.1.5 — IBG-04 completeness |
| 2026-03-19 | iBGP peer in openrouter.toml has no route map | RFC 8212 does not apply to iBGP sessions; iBGP is pass-through by design |
| 2026-03-19 | topology renamed from openrouter-phase5 to openrouter-phase6 | reflects expanded three-peer scope with frr-3 iBGP peer |
| 2026-03-19 | RouteSource::Ibgp carries peer_addr for RFC 4456 reflection | enables source identification in should_reflect() without PeerConfig lookup at decision time |
| 2026-03-19 | effective_cluster_id() falls back to router_id with warning | safe for single-RR deployments; operators must configure cluster_id for multi-RR setups |
| 2026-03-19 | should_reflect() replaces iBGP split horizon entirely | RFC 4456 §8 three-case matrix handles both RR and non-RR configs correctly |
| 2026-03-19 | frr-rr advertises 10.103.0.0/24 to provide testable prefix flowing through RR | Ensures routes flow frr-3 → openrouter RR → frr-rr and vice versa |
| 2026-03-19 | cluster_id=10.0.0.1 set explicitly in openrouter.toml for multi-RR safety | Avoids two-RR pitfall where implicit cluster_id equals router_id |
| 2026-03-19 | frr-3 also marked rr_client=true so all iBGP peers exercise RFC 4456 three-case matrix | Both clients trigger full RR reflection path in should_reflect() |
| 2026-03-19 | tonic-prost-build and tonic-prost required separately for tonic 0.14 | tonic 0.14 split Prost codec integration into distinct crates; tonic-prost needed at runtime for ProstCodec |
| 2026-03-19 | ManagementServer holds only management_tx (no RIB access) | All data flows through command channel to router actor; clean separation enforced by design |
| 2026-03-19 | prefix_lists and route_maps omitted from proto v1 | These config fields stay TOML-only for v1; zeroed out in router_config_from_proto |
| 2026-03-19 | handle_soft_reconfig rebuilds PolicyDb before replay | Prevents stale policy applying to replayed Adj-RIB-In routes (Pitfall 3); config swap + PolicyDb rebuild must be first action |
| 2026-03-19 | Snapshot via all_routes_cloned() before LocRib::clear() | Avoids borrow conflict between adj_rib_in (read) and loc_rib (mutate) during soft-reconfig replay |
| 2026-03-19 | select_and_install_best_for_prefix as private helper | Encapsulates per-prefix policy re-application + decision process; reuses existing pipeline without code duplication |
| 2026-03-19 | management module added to main.rs binary mod tree | Was in lib.rs only; router.rs in binary crate could not import ManagementServer without it |
| 2026-03-19 | management_addr: Option<String> not Option<SocketAddr> | Simpler serde without custom deserializer; parsed at runtime in Router::run() |
| 2026-03-19 | GetOperationalState queries Loc-RIB via GetLocRib oneshot | Keeps RibManager as single data owner; no shared state needed for management queries |
| 2026-03-19 | Topology renamed from openrouter-phase7 to openrouter-isp | Stable canonical name for TST-07; not tied to a phase number |
| 2026-03-19 | management_addr inserted as second line in openrouter.toml | Placed after router_id for logical grouping of daemon-level settings; enables gRPC server binding at [::]:50051 |
| 2026-03-19 | PASS/FAIL counter in run-tests.sh instead of set -e | Individual test failures must not abort the suite; all assertions run unconditionally |
| 2026-03-19 | grpcurl tests guarded by command -v in run-tests.sh | gRPC tests skip rather than fail when grpcurl absent; prevents tool availability from blocking CI |

## Notes

- Phase 8 (NETCONF/YANG) flagged for deeper research — no off-the-shelf Rust NETCONF server
- FRR enforces RFC 8212 by default — policy engine (Phase 3) must be complete before useful eBGP testing
- Holo routing suite (holo-routing/holo) is the primary Rust reference implementation
- Rust toolchain installed during Plan 01 execution (was not pre-installed)

## Last Session

- **Stopped at:** Completed 09-02-PLAN.md
- **Timestamp:** 2026-03-19T11:10:00Z

---
*Last updated: 2026-03-19*
