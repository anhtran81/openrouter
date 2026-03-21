# Roadmap: OpenRouter

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** — Phases 1–9 (shipped 2026-03-19)
- ✅ **v1.1 BGP Production Readiness** — Phases 10–12 (shipped 2026-03-20)
- 🚧 **v2.0 Graceful Restart & Session Hardening** — Phases 13–16 (in progress)

---

<details>
<summary>✅ v1.0 BGP Router in ISP Lab Topology (Phases 1–9) — SHIPPED 2026-03-19</summary>

- [x] Phase 1: BGP Types, Codec, and FSM (4/4 plans) — completed 2026-03-19
- [x] Phase 2: UPDATE Parsing and RIB Pipeline (4/4 plans) — completed 2026-03-19
- [x] Phase 3: Policy Engine (2/2 plans) — completed 2026-03-19
- [x] Phase 4: FIB and Packet Forwarding (3/3 plans) — completed 2026-03-19
- [x] Phase 5: eBGP Peering (2/2 plans) — completed 2026-03-19
- [x] Phase 6: iBGP Peering (2/2 plans) — completed 2026-03-19
- [x] Phase 7: Route Reflector (2/2 plans) — completed 2026-03-19
- [x] Phase 8: NETCONF/YANG Management Interface (3/3 plans) — completed 2026-03-19
- [x] Phase 9: Integration Lab Validation (2/2 plans) — completed 2026-03-19

Full details: `.planning/milestones/v1.0-ROADMAP.md`

</details>

<details>
<summary>✅ v1.1 BGP Production Readiness (Phases 10–12) — SHIPPED 2026-03-20</summary>

- [x] Phase 10: Attribute Completeness (3/3 plans) — completed 2026-03-20
- [x] Phase 11: Capability Tracking and Session State (2/2 plans) — completed 2026-03-20
- [x] Phase 12: Route Refresh, MRAI, Policy, and Interop Validation (4/4 plans) — completed 2026-03-20

Full details: `.planning/milestones/v1.1-ROADMAP.md`

</details>

---

### 🚧 v2.0 Graceful Restart & Session Hardening (In Progress)

**Milestone Goal:** Production-viable session resilience — BGP peers can restart without route churn (GR helper + restarting speaker), and sessions are authenticated with TCP-MD5 as required for ISP peering.

## Phases

- [x] **Phase 13: TCP-MD5 Authentication** - Authenticated BGP sessions with TCP-MD5; FRR and BIRD interop confirmed (completed 2026-03-21)
- [x] **Phase 14: GR Capability, Helper Role, and Enhanced Route Refresh** - Stale route retention during peer restart; GR capability advertised atomically with helper behavior; Enhanced Route Refresh unblocked (completed 2026-03-21)
- [ ] **Phase 15: GR Restarting Speaker and NOTIFICATION GR** - Our own router restarts gracefully; defers route selection until peers converge; RFC 8538 NOTIFICATION handling
- [ ] **Phase 16: GR and Auth Observability** - Per-peer GR state and TCP-MD5 auth status visible in gRPC

## Phase Details

### Phase 13: TCP-MD5 Authentication
**Goal**: BGP sessions can be authenticated with TCP-MD5, making OpenRouter usable for ISP peering topologies that require session authentication
**Depends on**: Phase 12 (completed v1.1 baseline)
**Requirements**: AUTH-01, AUTH-02, AUTH-03, AUTH-04
**Success Criteria** (what must be TRUE):
  1. A peer config with a `password` field in TOML causes the outgoing TCP connection to carry TCP-MD5 signatures before the BGP OPEN is sent
  2. The listener socket applies TCP-MD5 validation before accepting connections, rejecting unauthenticated TCP handshakes from configured peers
  3. An FRR peer configured with `neighbor X password Y` establishes and holds a BGP session with OpenRouter without authentication errors in either side's logs
  4. A BIRD peer configured with `password "Y"` establishes and holds a BGP session with OpenRouter without authentication errors
**Plans:** 2/2 plans complete
Plans:
- [ ] 13-01-PLAN.md — Core TCP-MD5 implementation (config, tcp_md5 module, peer_manager integration)
- [ ] 13-02-PLAN.md — Containerlab interop validation (FRR auth, BIRD auth, mixed-auth topology)

### Phase 14: GR Capability, Helper Role, and Enhanced Route Refresh
**Goal**: OpenRouter retains a restarting peer's routes as stale for the configured stalepath time, clearing them on EoR receipt — and advertises GR capability (code 64) and Enhanced Route Refresh (code 70) atomically so no session ever advertises capability without the backing behavior
**Depends on**: Phase 13
**Requirements**: GR-01, GR-02, GR-03, GR-04, GR-05, GR-06, GR-07, GR-14, GR-15
**Success Criteria** (what must be TRUE):
  1. After a GR-capable FRR peer's BGP process is killed, routes learned from that peer remain in OpenRouter's RIB marked stale (not withdrawn) for the duration of the stalepath timer
  2. When the FRR peer reconnects and sends EoR, stale marking is cleared and the routes continue to be advertised normally with no route churn visible downstream
  3. When the stalepath timer expires before the peer reconnects, stale routes are flushed and withdrawals are sent to other peers within one timer tick
  4. OpenRouter's OPEN message includes both capability code 64 (GR) and capability code 70 (Enhanced Route Refresh); a peer that advertises only code 70 without code 64 does not cause incorrect behavior
  5. BIRD (which applies stricter RFC validation than FRR on first failure) also retains stale routes correctly through a restart cycle
**Plans:** 3/3 plans complete
Plans:
- [ ] 14-01-PLAN.md — GR capability encoding, config fields, Route is_stale, AdjRibIn stale methods
- [ ] 14-02-PLAN.md — RibManager GR state machine, stalepath timer, EoR detection
- [ ] 14-03-PLAN.md — Containerlab GR integration tests (FRR + BIRD restart cycles)

### Phase 15: GR Restarting Speaker and NOTIFICATION GR
**Goal**: OpenRouter itself can restart gracefully — setting the R bit, deferring route selection until GR-capable peers send EoR, and treating NOTIFICATION messages from GR-capable peers as graceful events unless Hard Reset is signaled
**Depends on**: Phase 14
**Requirements**: GR-08, GR-09, GR-10, GR-11, GR-12, GR-13
**Success Criteria** (what must be TRUE):
  1. After OpenRouter restarts, it sets the R bit in its GR capability in the OPEN message it sends to reconnecting peers
  2. Route advertisements to non-GR peers are withheld until either all GR-capable peers have sent EoR or the Selection_Deferral_Timer fires — no premature route export during the deferral window
  3. OpenRouter sends EoR to all peers after completing initial route advertisement following restart, signaling convergence
  4. Sending a CEASE NOTIFICATION (without Hard Reset subcode) from a GR-capable peer causes OpenRouter to retain stale routes as if TCP dropped; a Hard Reset NOTIFICATION causes immediate stale flush
**Plans:** 3 plans
Plans:
- [ ] 14-01-PLAN.md — GR capability encoding, config fields, Route is_stale, AdjRibIn stale methods
- [ ] 14-02-PLAN.md — RibManager GR state machine, stalepath timer, EoR detection
- [ ] 14-03-PLAN.md — Containerlab GR integration tests (FRR + BIRD restart cycles)

### Phase 16: GR and Auth Observability
**Goal**: Per-peer GR state and TCP-MD5 authentication status are visible in gRPC GetOperationalState so operational behavior can be verified without inspecting internal state
**Depends on**: Phase 15
**Requirements**: OBS-01, OBS-02
**Success Criteria** (what must be TRUE):
  1. `GetOperationalState` for a GR-capable peer in the stale-retention window returns non-zero `stale_route_count` and a decreasing `stalepath_timer_remaining` value
  2. `GetOperationalState` for a peer with TCP-MD5 enabled returns `tcp_md5_enabled: true`; for a peer without authentication it returns `tcp_md5_enabled: false`
**Plans:** 3 plans
Plans:
- [ ] 14-01-PLAN.md — GR capability encoding, config fields, Route is_stale, AdjRibIn stale methods
- [ ] 14-02-PLAN.md — RibManager GR state machine, stalepath timer, EoR detection
- [ ] 14-03-PLAN.md — Containerlab GR integration tests (FRR + BIRD restart cycles)

## Progress

**Execution Order:** 13 → 14 → 15 → 16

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
| 12. Route Refresh, MRAI, Policy, and Interop Validation | v1.1 | 4/4 | Complete | 2026-03-20 |
| 13. TCP-MD5 Authentication | 2/2 | Complete    | 2026-03-21 | - |
| 14. GR Capability, Helper Role, and Enhanced Route Refresh | 3/3 | Complete   | 2026-03-21 | - |
| 15. GR Restarting Speaker and NOTIFICATION GR | v2.0 | 0/TBD | Not started | - |
| 16. GR and Auth Observability | v2.0 | 0/TBD | Not started | - |

---

*Roadmap updated: 2026-03-20*
