# Roadmap: OpenRouter

## Milestones

- ✅ **v1.0 BGP Router in ISP Lab Topology** - Phases 1-9 (shipped 2026-03-19)
- ✅ **v1.1 BGP Production Readiness** - Phases 10-12 (shipped 2026-03-20)
- ✅ **v2.0 Graceful Restart & Session Hardening** - Phases 13-16 (shipped 2026-03-22)
- ✅ **v2.1 IPv6 Unicast MP-BGP** - Phases 17-22 (shipped 2026-03-22)
- ✅ **v2.2 CLI & Operational Tooling** - Phases 23-25 (shipped 2026-03-23)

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
