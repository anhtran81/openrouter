# Roadmap: OpenRouter

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** - Phases 1-9 (shipped 2026-03-19)
- ✅ **v1.1 BGP Production Readiness** - Phases 10-12 (shipped 2026-03-20)
- ✅ **v2.0 Graceful Restart & Session Hardening** - Phases 13-16 (shipped 2026-03-22)
- ✅ **v2.1 IPv6 Unicast MP-BGP** - Phases 17-22 (shipped 2026-03-22)
- 🚧 **v2.2 CLI & Operational Tooling** - Phases 23-25 (in progress)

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

### 🚧 v2.2 CLI & Operational Tooling (In Progress)

**Milestone Goal:** Make OpenRouter operationally usable with an interactive CLI, config persistence,
and BFD for sub-second failure detection. Phases 23-25.

- [x] **Phase 23: Config Persistence** - Router loads and saves configuration durably; running config survives restarts and diffs are visible (completed 2026-03-23)
- [x] **Phase 24: Interactive CLI** - Operator can inspect and control the router interactively from the terminal (completed 2026-03-23)
- [x] **Phase 25: BFD + BGP Integration** - BFD sessions track link liveness and tear down BGP within one detection interval (completed 2026-03-23)

## Phase Details

### Phase 23: Config Persistence
**Goal**: Router configuration survives restarts and operators can inspect, save, and diff it
**Depends on**: Phase 22 (v2.1 complete)
**Requirements**: CFG-01, CFG-02, CFG-03, CFG-04
**Success Criteria** (what must be TRUE):
  1. Router reads `startup.toml` on process start and applies the full peer and policy configuration without manual reconfiguration
  2. Operator runs `write` (or `save`) and the running config is written atomically to `startup.toml` (no data loss on crash mid-write)
  3. Operator runs `show diff` and sees a unified diff of changes made since the last `write`
  4. Operator reloads config from disk and the delta is applied to the running router without session restart
**Plans**: 2 plans

Plans:
- [x] 23-01-PLAN.md — Serialize derives + persistence module (load/save/diff)
- [ ] 23-02-PLAN.md — gRPC RPCs, router wiring, startup loading

### Phase 24: Interactive CLI
**Goal**: Operator can inspect router state and issue commands from an interactive terminal REPL
**Depends on**: Phase 23
**Requirements**: CLI-01, CLI-02, CLI-03, CLI-04, CLI-05, CLI-06, CLI-07, CLI-08, CLI-09
**Success Criteria** (what must be TRUE):
  1. Operator launches the CLI, sees a prompt, uses Tab to complete partial commands, and uses `?` for context help
  2. Operator runs `show bgp summary` and sees a neighbor table; runs `show bgp neighbors <addr>` for per-peer detail
  3. Operator runs `show ip route` and `show ipv6 route` and sees the current IPv4 and IPv6 routing tables
  4. Operator runs `show running-config` and sees the current router config; runs `write` and it persists to disk
  5. Operator enters `configure terminal`, issues `neighbor X shutdown` / `no shutdown`, and the BGP session goes admin-down or re-establishes
**Plans**: 3 plans

Plans:
- [x] 24-01-PLAN.md — Proto admin_down extension, Cargo.toml setup, binary scaffold with REPL loop and modal prompt
- [x] 24-02-PLAN.md — Display formatters (show commands) and context-sensitive tab completer
- [ ] 24-03-PLAN.md — Command dispatch and full REPL wiring (connects all pieces)

### Phase 25: BFD + BGP Integration
**Goal**: BFD sessions monitor link liveness per RFC 5880 and drive BGP teardown within one detection interval
**Depends on**: Phase 24
**Requirements**: BFD-01, BFD-02, BFD-03, BFD-04, BFD-05
**Success Criteria** (what must be TRUE):
  1. Router establishes BFD sessions in asynchronous mode (UDP 3784, AdminDown/Down/Init/Up) for all peers configured with `neighbor X bfd`
  2. Timer negotiation completes correctly — desired-min-tx, required-min-rx, and detect-mult are exchanged and the operational interval matches the negotiated minimum
  3. When a link failure is simulated in Containerlab, BGP sends a NOTIFICATION Cease (RFC 9384 subcode 10) and the session tears down within one detection interval (under 1 second at 300 ms x detect-mult 3), not after the 90-second hold timer
  4. `show bfd peers` in the CLI shows discriminators, state (Up/Down), operational timers, and packet counters for all BFD sessions
  5. BFD sessions come up and stay Up in the Containerlab topology against FRR; `show bfd peers` on both sides confirms the Up state
**Plans**: 2 plans

Plans:
- [x] 25-01-PLAN.md — BFD core module (packet codec, session state machine, BfdManager actor, config field, NOTIFICATION method)
- [ ] 25-02-PLAN.md — Router wiring, gRPC/CLI integration, and Containerlab validation against FRR

## Progress

**Execution Order:** 23 → 24 → 25

| Phase | Milestone | Plans Complete | Status | Completed |
|-------|-----------|----------------|--------|-----------|
| 23. Config Persistence | v2.2 | 1/2 | Complete    | 2026-03-23 |
| 24. Interactive CLI | v2.2 | 2/3 | Complete    | 2026-03-23 |
| 25. BFD + BGP Integration | v2.2 | 1/2 | Complete    | 2026-03-23 |
