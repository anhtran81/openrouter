# Roadmap: OpenRouter

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** - Phases 1-9 (shipped 2026-03-19)
- ✅ **v1.1 BGP Production Readiness** - Phases 10-12 (shipped 2026-03-20)
- ✅ **v2.0 Graceful Restart & Session Hardening** - Phases 13-16 (shipped 2026-03-22)
- ✅ **v2.1 IPv6 Unicast MP-BGP** - Phases 17-22 (shipped 2026-03-22)
- ✅ **v2.2 CLI & Operational Tooling** - Phases 23-25 (shipped 2026-03-23)
- 🚧 **v2.3 BGP Security & Path Diversity** - Phases 26-29 (in progress)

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

<details>
<summary>✅ v2.1 IPv6 Unicast MP-BGP (Phases 17-22) — SHIPPED 2026-03-22</summary>

Phases 17-22 delivered full IPv6 unicast MP-BGP support: wire codec (RFC 4760/2545), capability
negotiation (AFI=2/SAFI=1), parallel IPv6 RIB tables with 9-step decision process, IPv6 policy engine
with AF guards, FIB netlink sync with link-local OIF, and dual-stack transport with FRR/BIRD
Containerlab validation. 18 requirements, 12 plans, 476 tests.

</details>

<details>
<summary>✅ v2.2 CLI & Operational Tooling (Phases 23-25) — SHIPPED 2026-03-23</summary>

Phases 23-25 delivered config persistence (save/load/diff with atomic writes), an interactive
Cisco-style CLI (reedline REPL, tab completion, show commands, config mode), and BFD sub-second
failure detection (RFC 5880 async mode, timer negotiation, BGP teardown via RFC 9384 subcode 10).
18 requirements, 7 plans, 561 tests, ~21K LOC.

</details>

### 🚧 v2.3 BGP Security & Path Diversity (In Progress)

**Milestone Goal:** Close the highest-value gaps between OpenRouter and production BGP implementations — RPKI origin validation, multi-path advertisement, route leak prevention, and session hardening.

- [x] **Phase 26: Session Hardening** - GTSM TTL security and operator shutdown communication (completed 2026-03-24)
- [x] **Phase 27: Route Leak Prevention** - BGP Roles capability and OTC attribute enforcement (completed 2026-03-24)
- [x] **Phase 28: Origin Security** - RPKI/ROV with RTR client and VRP-driven decision process (completed 2026-03-27)
- [x] **Phase 29: Path Diversity** - Add-Path multi-path advertisement and RIB storage (completed 2026-03-27)

## Phase Details

### Phase 26: Session Hardening
**Goal**: eBGP sessions are hardened against off-path attacks and operators can communicate human-readable shutdown reasons
**Depends on**: Phase 25
**Requirements**: GTSM-01, GTSM-02, GTSM-03, GTSM-04, SHUT-01, SHUT-02, SHUT-03
**Success Criteria** (what must be TRUE):
  1. A GTSM-enabled peer configured with `ttl_security` receives packets with TTL=255 and drops any inbound BGP TCP connection arriving with TTL < 255
  2. IPv6 GTSM peers have `IPV6_MINHOPCOUNT` enforced at the kernel level via the listener socket
  3. A peer without `ttl_security` configured behaves identically to v2.2 (default off, no regression)
  4. `clear bgp peer X shutdown reason "maintenance window"` sends a Cease NOTIFICATION with the UTF-8 reason encoded per RFC 9003
  5. Received Cease NOTIFICATION shutdown reasons are decoded and visible in logs and `show bgp peer` output
**Plans**: 2 plans

Plans:
- [x] 26-01: GTSM socket options (IP_TTL=255 outbound + IP_MINTTL inbound, IPv4 and IPv6)
- [x] 26-02: Shutdown Communication encoder/decoder and CLI/gRPC integration

### Phase 27: Route Leak Prevention
**Goal**: BGP Roles capability is negotiated and the OTC attribute is enforced at ingress and egress to prevent route leaks
**Depends on**: Phase 26
**Requirements**: ROLE-01, ROLE-02, ROLE-03, ROLE-04, ROLE-05, ROLE-06
**Success Criteria** (what must be TRUE):
  1. OPEN messages include BGP Role capability (code 9) when a peer has a role configured; FRR `neighbor X role` interop passes
  2. Routes received from a Customer or RS-Client peer that carry the OTC attribute are rejected at ingress with a log entry
  3. Routes sent to Customer, Peer, or RS-Client peers have the OTC attribute set on egress when not already present
  4. Mismatched role pairs (e.g., Provider-to-Provider) produce a Role Mismatch NOTIFICATION (error 2, subcode 11) and tear down the session
  5. Peers without BGP Role capability proceed normally in opportunistic mode; strict-mode peers that require the capability reject uncapable peers
**Plans**: 3 plans

Plans:
- [x] 27-01: BgpRole enum, Capability::BgpRole codec, OTC attribute type, PeerConfig fields, and wire codec
- [x] 27-02: FSM role negotiation (build_open/validate_open) and OTC ingress/egress enforcement in RibManager
- [x] 27-03: gRPC/CLI observability for BGP Roles and FRR interop validation

### Phase 28: Origin Security
**Goal**: Routes are annotated with RPKI validation state (Valid/Invalid/NotFound) derived from a live RTR cache connection, and configurable per-peer policy acts on that state
**Depends on**: Phase 27
**Requirements**: RPKI-01, RPKI-02, RPKI-03, RPKI-04, RPKI-05, RPKI-06, RPKI-07, RPKI-08
**Success Criteria** (what must be TRUE):
  1. Router connects to a Routinator RTR cache on startup and populates a VRP table via Reset Query; `show rpki` displays connection state and VRP count
  2. Every route in Loc-RIB has a `rpki_validity` field (Valid/Invalid/NotFound) derivable from the VRP table; `show bgp` output includes validation state
  3. When the RTR cache disconnects, the VRP table is retained (stale) and routes keep their last-known validation state rather than flipping to NotFound
  4. Configuring `rpki policy reject-invalid` on a peer causes routes with Invalid state to be dropped before entering Adj-RIB-In for that peer
  5. When the VRP table receives an incremental update, affected routes are re-validated and their validation state updated without clearing unaffected routes
**Plans**: 3 plans

Plans:
- [x] 28-01-PLAN.md — ValidationState type, VrpTable with RFC 6811 validation, Route::rpki_validity field, decision-process tiebreaker, config fields
- [x] 28-02-PLAN.md — RTR PDU codec, RpkiManager actor with Reset/Serial query, stale retention, router.rs wiring
- [x] 28-03-PLAN.md — Batch re-validation on VRP update, per-peer reject-invalid policy, gRPC/CLI observability

### Phase 29: Path Diversity
**Goal**: Multiple paths per prefix are advertised to and received from Add-Path-capable peers, preventing path hiding in route-reflector topologies
**Depends on**: Phase 28
**Requirements**: APATH-01, APATH-02, APATH-03, APATH-04, APATH-05, APATH-06
**Success Criteria** (what must be TRUE):
  1. OPEN messages include Add-Path capability (code 69) per-AFI/SAFI with negotiated send/receive direction when configured; FRR `neighbor X addpath-tx-all-paths` interop passes
  2. UPDATE messages sent to Add-Path send-capable peers include the 4-byte path ID prepended to each NLRI; non-Add-Path peers receive normal NLRI with no path ID
  3. UPDATE messages received from Add-Path receive-capable peers are decoded with path IDs and stored as multiple routes per prefix in Adj-RIB-In
  4. Path IDs are allocated per (peer, AFI, SAFI) — two peers sending path_id=1 for the same prefix produce distinct Loc-RIB entries keyed by peer address
  5. The best path is always included in the set of paths advertised to Add-Path peers
**Plans**: 3 plans

Plans:
- [x] 29-01-PLAN.md — Capability::AddPath codec, NLRI-with-path-ID decoders, PeerConfig fields, FSM/session negotiation
- [x] 29-02-PLAN.md — AdjRibIn key change to (addr, prefix_len, path_id), PathIdAllocator, RibManager wiring
- [x] 29-03-PLAN.md — AdjRibOut multi-path send with path ID encoding, best-path guarantee, populate/send gating

## Progress

**Execution Order:** 26 → 27 → 28 → 29

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 1-9. Core BGP | v1.0 | 24/24 | Complete | 2026-03-19 |
| 10-12. Production Readiness | v1.1 | 9/9 | Complete | 2026-03-20 |
| 13-16. GR & Auth | v2.0 | 9/9 | Complete | 2026-03-22 |
| 17-22. IPv6 MP-BGP | v2.1 | 12/12 | Complete | 2026-03-22 |
| 23-25. CLI & BFD | v2.2 | 7/7 | Complete | 2026-03-23 |
| 26. Session Hardening | v2.3 | 2/2 | Complete    | 2026-03-24 |
| 27. Route Leak Prevention | v2.3 | 3/3 | Complete    | 2026-03-27 |
| 28. Origin Security | v2.3 | 3/3 | Complete    | 2026-03-27 |
| 29. Path Diversity | v2.3 | 3/3 | Complete    | 2026-03-27 |
