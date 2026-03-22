# Roadmap: OpenRouter

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** - Phases 1-9 (shipped 2026-03-19)
- ✅ **v1.1 BGP Production Readiness** - Phases 10-12 (shipped 2026-03-20)
- ✅ **v2.0 Graceful Restart & Session Hardening** - Phases 13-16 (shipped 2026-03-22)
- 🚧 **v2.1 IPv6 Unicast MP-BGP** - Phases 17-22 (in progress)

## Phases

<details>
<summary>✅ v1.0 BGP Router in ISP Lab Topology (Phases 1-9) - SHIPPED 2026-03-19</summary>

Phases 1-9 delivered the core BGP-4 implementation: FSM, wire codec, RIB pipeline, policy engine,
FIB sync, eBGP/iBGP peering, route reflector, gRPC management interface, and Containerlab lab
validation with FRR peers. 55 requirements, 24 plans.

</details>

<details>
<summary>✅ v1.1 BGP Production Readiness (Phases 10-12) - SHIPPED 2026-03-20</summary>

Phases 10-12 delivered production-grade attribute handling: unknown attribute forwarding, Extended
and Large Communities, AS4 interop, per-session capability tracking, MRAI timer enforcement,
Route Refresh with Enhanced markers, and BIRD interop. 29 requirements.

</details>

<details>
<summary>✅ v2.0 Graceful Restart & Session Hardening (Phases 13-16) - SHIPPED 2026-03-22</summary>

Phases 13-16 delivered TCP-MD5 session authentication, Graceful Restart helper and restarting
speaker roles, NOTIFICATION-based GR with Hard Reset, Enhanced Route Refresh (code 70) atomically
with GR (code 64), and GR/Auth observability via gRPC. 364 tests, 13,530 LOC.

</details>

### 🚧 v2.1 IPv6 Unicast MP-BGP (In Progress)

**Milestone Goal:** Extend OpenRouter from IPv4-only to multiprotocol BGP with IPv6 unicast support
(RFC 4760, AFI=2/SAFI=1). A router peering over IPv6 TCP, exchanging IPv6 routes with FRR and BIRD,
installing them into the kernel FIB, with policy engine and Graceful Restart fully IPv6-aware.

#### Phase 17: Wire Codec

**Goal**: The router can parse and encode RFC 4760 MP_REACH_NLRI and MP_UNREACH_NLRI attributes correctly for IPv6, with no type-3 NEXT_HOP emitted for IPv6 routes
**Depends on**: Phase 16 (v2.0 shipped codebase)
**Requirements**: CODEC-01, CODEC-02, CODEC-03, CODEC-04, CODEC-05
**Success Criteria** (what must be TRUE):
  1. Router parses an UPDATE containing MP_REACH_NLRI (type 14) with IPv6 AFI/SAFI and produces typed `MpReachNlri` path attribute with correct prefix list and next-hop
  2. Router parses an UPDATE containing MP_UNREACH_NLRI (type 15) with IPv6 AFI/SAFI and produces typed `MpUnreachNlri` path attribute with correct withdrawn prefix list
  3. Router encodes outbound IPv6 UPDATEs with 16-byte global-only next-hop for iBGP/multihop sessions and 32-byte global+link-local for eBGP direct sessions per RFC 2545
  4. Router encodes outbound IPv6 withdrawal UPDATEs using MP_UNREACH_NLRI, not the legacy withdrawn NLRI field
  5. A unit test confirms no type-3 NEXT_HOP attribute (attribute code 3) appears in any encoded IPv6 UPDATE
**Plans:** 2/2 plans complete

Plans:
- [x] 17-01-PLAN.md — Parse MP_REACH_NLRI/MP_UNREACH_NLRI with IPv6 types and CODEC-05 conflict check
- [x] 17-02-PLAN.md — Encode MP_REACH_NLRI/MP_UNREACH_NLRI with round-trip verification

#### Phase 18: Capability Negotiation

**Goal**: BGP sessions correctly advertise and gate IPv6 multiprotocol capability so peers know the router supports AFI=2/SAFI=1 before any IPv6 routes are exchanged
**Depends on**: Phase 17
**Requirements**: CAP-01, CAP-02, CAP-03
**Success Criteria** (what must be TRUE):
  1. OPEN message sent to an IPv6-configured peer includes `MultiprotocolExtensions { afi: 2, safi: 1 }` capability code 1
  2. Router sets `peer_supports_ipv6_unicast` flag only when peer's OPEN includes AFI=2/SAFI=1 and gates all IPv6 UPDATE dispatch on this flag — a peer without the capability receives no IPv6 routes
  3. GR capability (code 64) carried in OPEN includes the `(2, 1, false)` AFI tuple alongside `(1, 1, false)` when GR and IPv6 are both configured
**Plans:** 2/2 plans complete

Plans:
- [x] 18-01-PLAN.md — Add enable_ipv6 config, conditional IPv6 MP + GR capability in build_open()
- [x] 18-02-PLAN.md — Extract peer_supports_ipv6_unicast from OPEN, gate IPv6 dispatch

#### Phase 19: IPv6 RIB Tables

**Goal**: The router maintains separate per-AFI/SAFI RIB tables for IPv6 unicast, runs the 9-step decision process on IPv6 routes, and detects IPv6 End-of-RIB correctly for Graceful Restart convergence
**Depends on**: Phase 18
**Requirements**: RIB-01, RIB-02, RIB-03, RIB-04
**Success Criteria** (what must be TRUE):
  1. IPv6 routes received from a peer appear in a separate `AdjRibInV6` table — they do not contaminate the IPv4 Adj-RIB-In and all 364 existing IPv4 tests continue to pass
  2. `LocRibV6` contains the best IPv6 path selected by the same 9-step decision process used for IPv4, verifiable by inspecting Loc-RIB state after receiving competing advertisements
  3. Router detects IPv6 EoR as an UPDATE containing `MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] }` — not an empty UPDATE — and dispatches `EorReceived` with the correct AFI/SAFI
  4. IPv6 routes in `AdjRibOutV6` are dispatched only to peers that negotiated AFI=2/SAFI=1 per Phase 18 capability flag
**Plans:** 2/2 plans complete

Plans:
- [x] 19-01-PLAN.md — RouteV6 type, V6 RIB structs (AdjRibInV6/LocRibV6/AdjRibOutV6), select_best_v6, RibManager V6 fields
- [x] 19-02-PLAN.md — IPv6 EoR detection with AFI/SAFI, inbound dispatch from MpReachNlri/MpUnreachNlri, outbound V6 gating, GR stale mirroring

#### Phase 20: Policy Engine IPv6

**Goal**: Prefix lists and route maps apply correctly to IPv6 routes with address-family isolation, so IPv4 policy entries cannot silently drop or match IPv6 routes
**Depends on**: Phase 19
**Requirements**: POL-01, POL-02, POL-03
**Success Criteria** (what must be TRUE):
  1. A prefix list entry configured with an IPv6 CIDR (e.g., `2001:db8::/32`) matches an IPv6 route and does not match any IPv4 route
  2. A route map with IPv4 prefix-list entries applied to an IPv6 route evaluates as non-matching (address-family guard prevents cross-family hits) — confirmed by unit test
  3. A route map `set` action targeting IPv6 next-hop updates the next-hop field in an IPv6 route without affecting IPv4 routes processed in the same pipeline
**Plans:** 2/2 plans complete

Plans:
- [x] 20-01-PLAN.md — IPv6 prefix list types, matching functions, PolicyDb V6 field
- [x] 20-02-PLAN.md — Route map V6 evaluation with AF guard, manager wiring

#### Phase 21: FIB IPv6 Sync

**Goal**: IPv6 routes learned via BGP are installed into and withdrawn from the kernel FIB via netlink, with link-local next-hops resolved correctly using the interface index
**Depends on**: Phase 19
**Requirements**: FIB-01, FIB-02, FIB-03
**Success Criteria** (what must be TRUE):
  1. After best-path selection installs an IPv6 prefix into `LocRibV6`, `ip -6 route show` on the host shows the route with the correct next-hop gateway and metric
  2. After the advertising peer withdraws an IPv6 prefix (or the session drops), `ip -6 route show` confirms the route is removed from the kernel FIB
  3. An IPv6 route with a link-local next-hop (e.g., `fe80::1`) is installed with `RTA_OIF` set to the correct interface index — the route is resolvable and netlink does not return `ENODEV` or `EINVAL`
**Plans:** 2/2 plans complete

Plans:
- [x] 21-01-PLAN.md — FibSinkV6 trait, NetlinkFibV6, FibSyncTaskV6 with unit tests
- [x] 21-02-PLAN.md — RibManager V6 FIB wiring, PeerConfig interface_index, Router actor spawn

#### Phase 22: Transport and Containerlab Validation

**Goal**: The router can establish BGP sessions over IPv6 TCP transport and end-to-end IPv6 route exchange with FRR and BIRD peers is validated in Containerlab
**Depends on**: Phase 21, Phase 20
**Requirements**: XPORT-01, XPORT-02, XPORT-03, XPORT-04
**Success Criteria** (what must be TRUE):
  1. Router establishes a BGP session with a peer configured via IPv6 address — FSM reaches ESTABLISHED over an IPv6 TCP connection
  2. Router listens simultaneously on `0.0.0.0:179` (IPv4) and `[::]:179` (IPv6, `IPV6_V6ONLY=true`) — both listeners accept incoming connections concurrently
  3. Containerlab FRR peer configured with `address-family ipv6 unicast` successfully exchanges IPv6 prefixes with the router in both directions, and `ip -6 route show` on the router node confirms FIB installation
  4. Containerlab BIRD peer configured with `channel ipv6` successfully exchanges IPv6 prefixes with the router in both directions, confirming multi-vendor IPv6 interop
**Plans:** 2/2 plans complete

Plans:
- [x] 22-01-PLAN.md — Dual-stack transport: PeerConfig IpAddr migration, IPv6 listener with IPV6_V6ONLY, outbound connect dispatch
- [x] 22-02-PLAN.md — Containerlab IPv6 validation: FRR-v6 and BIRD-v6 topology, integration test script

## Progress

**Execution Order:**
Phases execute in numeric order: 17 → 18 → 19 → 20 → 21 → 22

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 1-9. v1.0 Phases | v1.0 | 24/24 | Complete | 2026-03-19 |
| 10-12. v1.1 Phases | v1.1 | 9/9 | Complete | 2026-03-20 |
| 13-16. v2.0 Phases | v2.0 | 9/9 | Complete | 2026-03-22 |
| 17. Wire Codec | v2.1 | 2/2 | Complete    | 2026-03-22 |
| 18. Capability Negotiation | v2.1 | 2/2 | Complete    | 2026-03-22 |
| 19. IPv6 RIB Tables | v2.1 | 2/2 | Complete    | 2026-03-22 |
| 20. Policy Engine IPv6 | v2.1 | 2/2 | Complete    | 2026-03-22 |
| 21. FIB IPv6 Sync | v2.1 | 2/2 | Complete    | 2026-03-22 |
| 22. Transport and Containerlab Validation | v2.1 | 2/2 | Complete    | 2026-03-22 |
