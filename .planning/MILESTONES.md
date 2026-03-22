# Milestones: OpenRouter

## v2.1 IPv6 Unicast MP-BGP (Shipped: 2026-03-22)

**Phases completed:** 6 phases, 12 plans, 18 tasks

**Key accomplishments:**

- One-liner:
- IPv6 unicast MP capability (AFI=2/SAFI=1) and IPv6 GR AFI tuple conditionally advertised in OPEN via per-peer enable_ipv6 config flag
- peer_supports_ipv6_unicast flows from peer OPEN through SessionState to PeerInfo to RibManager, with CAP-02 gating guard for Phase 19 IPv6 dispatch
- One-liner:
- IPv6 full RIB pipeline wired: MpReachNlri/MpUnreachNlri into V6 RIBs with best-path selection, AFI-aware EoR/GR stale handling, and per-peer IPv6 outbound gating
- IPv6 prefix list types (PrefixListEntryV6, PrefixListV6), entry_matches_v6/evaluate_prefix_list_v6 with ge/le semantics, and PolicyDb.prefix_lists_v6 with compile-time AF isolation
- IPv6 route map evaluation with AF guard (POL-02), NextHopV6 set action (POL-03), and apply_inbound_v6/apply_outbound_v6 wired into RIB manager with RFC 8212 enforcement for IPv6 eBGP routes
- FibSinkV6 trait with mockall, NetlinkFibV6 using RouteMessageBuilder::<Ipv6Addr> with conditional output_interface() for link-local next-hops, and FibSyncTaskV6 diff-reconcile actor with 9 unit tests
- V6 FIB end-to-end path completed: LocRibV6 changes now trigger kernel IPv6 route installation via NetlinkFibV6 with link-local OIF resolution from PeerConfig.interface_index
- BGP transport migrated from IPv4-only to dual-stack: PeerConfig.address is IpAddr, dual-stack listeners on port 179 with IPV6_V6ONLY, AF-dispatched outbound connect, TCP-MD5 guarded against IPv6 peers
- One-liner:

---

## v2.0 Graceful Restart & Session Hardening (Shipped: 2026-03-22)

**Phases completed:** 4 phases (13–16), 9 plans, 15 tasks
**Tests:** 306 → 364 (+58 new tests)
**LOC:** 11,209 → 13,530 Rust (+2,321 LOC)
**Timeline:** 3 days (2026-03-19 → 2026-03-22)
**Git range:** `feat(13-01)` → `feat(16-01)`

**Key accomplishments:**

- TCP-MD5 session authentication (RFC 2385) — per-peer password, socket2 setsockopt, FRR+BIRD interop
- Graceful Restart helper role (RFC 4724) — stale route retention, stalepath timer, EoR detection
- GR capability (code 64) and Enhanced Route Refresh (code 70) advertised atomically
- Graceful Restart restarting speaker (RFC 4724) — R bit, Selection Deferral Timer, EoR broadcast
- NOTIFICATION-based GR (RFC 8538) — Hard Reset distinction, graceful CEASE handling
- GR/Auth observability — per-peer GR state and TCP-MD5 status in gRPC GetOperationalState

**Known gaps (tech debt):**

- GR-15: BoRR/EoRR handler doesn't gate on peer_supports_enhanced_route_refresh (operationally benign per RFC 7313 §4)
- Containerlab GR integration tests deferred (test infrastructure complete)

---

## v1.1 BGP Production Readiness (Shipped: 2026-03-20)

**Phases completed:** 3 phases, 9 plans, 10 tasks

**Key accomplishments:**

- (none recorded)

---

## v1.0 — BGP Router in ISP Lab Topology

**Completed:** 2026-03-19

**What shipped:**

- BGP-4 FSM + wire codec (RFC 4271)
- UPDATE parsing with RFC 7606 error handling
- RIB pipeline (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) with 9-step decision process
- Policy engine (prefix lists, route maps, RFC 8212 enforcement)
- FIB sync to kernel via Netlink
- eBGP peering (AS_PATH prepend, NEXT_HOP rewrite, multi-peer)
- iBGP peering (LOCAL_PREF, next-hop-self, split horizon)
- Route Reflector (RFC 4456, loop prevention)
- gRPC management interface (GetOperationalState, ApplyConfig, soft-reconfig)
- Containerlab integration lab with FRR peers + automated test suite

**Phases:** 1–9 (24 plans)
**Requirements:** 55 v1 requirements

---
*Last updated: 2026-03-20*
