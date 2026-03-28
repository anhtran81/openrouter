# OpenRouter — Open Standards Network Router

## What This Is

A software-based network router written in Rust that implements open standard routing protocols (BGP, OSPF/IS-IS, MPLS/Segment Routing, NETCONF/YANG). Built for learning — deeply understanding how internet routing works by implementing it from scratch. Targets ISP/carrier-grade protocol correctness on commodity x86 hardware.

## Core Value

A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology — proving real understanding of how the internet works.

## Requirements

### Validated

<!-- Shipped in v1.0 and confirmed working -->

- ✓ BGP session establishment (OPEN, UPDATE, KEEPALIVE, NOTIFICATION) — v1.0
- ✓ eBGP peering with external peers — v1.0
- ✓ iBGP peering with internal peers — v1.0
- ✓ Route reflector support for iBGP scalability — v1.0
- ✓ BGP path selection algorithm (full decision process) — v1.0
- ✓ Route filtering (prefix lists, route maps) — v1.0
- ✓ BGP RIB management (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) — v1.0
- ✓ Next-hop-self for iBGP — v1.0
- ✓ Local preference for iBGP path selection — v1.0
- ✓ Multiple simultaneous BGP peers — v1.0
- ✓ Packet forwarding based on learned routes (FIB) — v1.0
- ✓ NETCONF/YANG management interface for configuration — v1.0
- ✓ Unit and integration test suite for protocol correctness — v1.0
- ✓ Virtual lab topology (Containerlab) for end-to-end testing with FRR peers — v1.0

<!-- Shipped in v1.1 and confirmed working -->

- ✓ Unknown optional-transitive attribute forwarding with PARTIAL bit (RFC 4271 §5.1.8) — v1.1
- ✓ Extended Communities parsing and re-advertisement (RFC 4360) — v1.1
- ✓ Large Communities parsing and re-advertisement (RFC 8092) — v1.1
- ✓ ATOMIC_AGGREGATE and AGGREGATOR re-advertisement — v1.1
- ✓ AS4_PATH/AS4_AGGREGATOR canonical reconstruction (RFC 6793) — v1.1
- ✓ Per-session capability tracking (Route Refresh, 4-byte ASN, hold time) — v1.1
- ✓ Negotiated hold time exposed via gRPC GetOperationalState — v1.1
- ✓ Configurable per-peer connect-retry interval — v1.1
- ✓ Always-compare-med MED comparison across different ASes — v1.1
- ✓ Route Refresh lifecycle (RFC 2918, Enhanced RFC 7313 BoRR/EoRR) — v1.1
- ✓ gRPC SoftReconfigIn for Route Refresh without session teardown — v1.1
- ✓ Per-peer MRAI timer enforcement with withdrawal bypass (RFC 4271) — v1.1
- ✓ Extended and Large Community match/set in route maps — v1.1
- ✓ BIRD peer interop in Containerlab topology — v1.1

<!-- Shipped in v2.0 and confirmed working -->

- ✓ TCP-MD5 signature option for BGP session authentication (RFC 2385) — v2.0
- ✓ Graceful Restart helper role — maintain stale routes during peer restart (RFC 4724) — v2.0
- ✓ Graceful Restart restarting speaker role — defer route selection during own restart (RFC 4724) — v2.0
- ✓ End-of-RIB marker detection per AFI/SAFI (RFC 4724) — v2.0
- ✓ GR capability advertisement and negotiation in OPEN message — v2.0
- ✓ Stale route retention with configurable stalepath timer — v2.0
- ✓ Enhanced Route Refresh capability (code 70) alongside GR (code 64) — v2.0
- ✓ NOTIFICATION-based Graceful Restart with Hard Reset (RFC 8538) — v2.0
- ✓ GR and auth observability via gRPC GetOperationalState — v2.0

<!-- Shipped in v2.1 and confirmed working -->

- ✓ MP_REACH_NLRI / MP_UNREACH_NLRI (RFC 4760) for IPv6/multiprotocol BGP — v2.1
- ✓ Multiprotocol capability negotiation (AFI=2/IPv6, SAFI=1/Unicast) — v2.1
- ✓ Per-AFI/SAFI RIB tables — v2.1
- ✓ IPv6 FIB sync via netlink — v2.1
- ✓ IPv6 peer transport and Containerlab lab validation — v2.1

<!-- Shipped in v2.2 and confirmed working -->

- ✓ Interactive CLI with tab completion and show commands — v2.2
- ✓ Configuration persistence (save/load/diff running vs startup) — v2.2
- ✓ BFD session management for fast failure detection (RFC 5880) — v2.2

<!-- Shipped in v2.3 and confirmed working -->

- ✓ GTSM/TTL Security for eBGP session hardening (RFC 5082) — v2.3
- ✓ Shutdown Communication with human-readable reason (RFC 9003) — v2.3
- ✓ BGP Roles and OTC attribute for route leak prevention (RFC 9234) — v2.3
- ✓ RPKI Route Origin Validation via RTR client (RFC 6811, RFC 8210) — v2.3
- ✓ BGP Add-Path for multiple paths per prefix (RFC 7911) — v2.3

### Active

<!-- v3.0 GitHub Publishing Readiness -->

- README with architecture overview, feature matrix, getting started guide, and lab topology diagram
- GitHub Actions CI pipeline (build, test, clippy, fmt)
- Binary packaging via GitHub Releases and `cargo install` support
- One-command Containerlab demo topology
- Code cleanup — dead code removal, `pub` audit, consistent error handling
- Cargo.toml polish — description, license, categories, keywords, repository link
- CHANGELOG consolidated from 6 milestones
- License file (MIT/Apache-2.0 dual license)
- Example configs for common BGP topologies
- Repo hygiene — `.gitignore`, no binaries/build artifacts/planning files in published repo

### Out of Scope

- OSPF/IS-IS — deferred to v3+ (BGP first approach)
- MPLS/Segment Routing — deferred to v3+
- Custom hardware/ASIC/FPGA acceleration — software only
- BMP — advanced BGP monitoring for later
- Route Dampening (RFC 2439) — RIPE-580 discourages; over-suppresses legitimate routes
- TCP-AO authentication (RFC 5925) — deferred until FRR interop verified and kernel 6.7+ stabilizes
- Long-lived Graceful Restart (LLGR, RFC 9494) — beyond v2.0 scope

## Context

- This is a learning project motivated by wanting to deeply understand routing protocols
- Rust chosen for memory safety and performance without GC overhead
- Peers with FRRouting (FRR) and BIRD in virtual lab environments (Containerlab)
- Success means running as a router in a simulated ISP topology handling real traffic flows
- BGP is the starting protocol — it's the most interesting for ISP operations and holds the internet together
- Testing strategy: unit tests for protocol logic + virtual lab for end-to-end validation
- Shipped v1.0 (core BGP), v1.1 (production readiness), v2.0 (GR + auth), v2.1 (IPv6 MP-BGP), v2.2 (CLI + BFD), v2.3 (security + path diversity) — 27,500 LOC Rust, 734 tests passing
- 6 milestones shipped, 29 phases, 57 plans executed
- v3.0 focus: polish and package for public GitHub publishing — README, CI, releases, code cleanup

## Constraints

- **Language**: Rust — non-negotiable, part of the learning goal
- **Hardware**: Commodity x86 servers — no custom hardware
- **Testing**: Must be testable against real BGP implementations (FRR, BIRD) in virtual labs
- **Standards**: RFC-compliant — BGP-4 (RFC 4271), Route Reflection (RFC 4456), Route Refresh (RFC 2918), Extended Communities (RFC 4360), Large Communities (RFC 8092), AS4 (RFC 6793), Graceful Restart (RFC 4724), NOTIFICATION GR (RFC 8538), TCP-MD5 (RFC 2385), MP-BGP (RFC 4760), IPv6 next-hop (RFC 2545), BFD (RFC 5880/5881), BFD Cease subcode (RFC 9384), RPKI ROV (RFC 6811), RTR (RFC 8210), Add-Path (RFC 7911), BGP Roles (RFC 9234), GTSM (RFC 5082), Shutdown Communication (RFC 8203)

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| BGP first, other protocols later | Most interesting for ISP work, manageable scope | ✓ Good |
| Rust for implementation | Memory safety + performance + learning Rust networking | ✓ Good |
| Software-only on commodity hardware | Keeps scope to code, no hardware complexity | ✓ Good |
| eBGP + iBGP with route reflector in v1 | Deep enough to be meaningful, covers real ISP patterns | ✓ Good |
| Containerlab for integration testing | Industry standard for network lab testing | ✓ Good |
| Harden BGP before new protocols in v1.1 | Missing attributes/features limit interop with production peers | ✓ Good — 29 requirements shipped |
| Skip Enhanced Route Refresh capability code 70 in v1.1 | FRR bug #16126 breaks without GR capability | ✓ Good — shipped with GR in v2.0 |
| Skip Graceful Restart capability in v1.1 | Advertising without full EoR causes 120s+ stale route retention | ✓ Good — full GR shipped in v2.0 |
| BIRD added alongside FRR for interop | Strict RFC validation from a second implementation | ✓ Good |
| GR + TCP auth before MP-BGP | GR for IPv4-only is simpler, extends naturally when MP-BGP lands | ✓ Good — v2.0 shipped cleanly |
| Split v2 into three milestones | v2.0 GR+auth, v2.1 MP-BGP, v2.2 CLI+BFD — keeps milestones shippable | ✓ Good — v2.0 shipped in 1 day |
| TCP-MD5 before GR | Validates socket2 listener infrastructure with simpler independent feature | ✓ Good — clean Phase 13 foundation |
| GR capability + helper atomically (Phase 14) | Code 64 without retention causes 120s+ stale routes on every session drop | ✓ Good — no half-implemented GR |
| Enhanced Route Refresh (code 70) with GR (code 64) | FRR bug #16126 breaks code 70 without code 64 in same OPEN | ✓ Good — atomic advertisement |
| GrState in RibManager not PeerManager | Stalepath timer fires route flushes which only RibManager can perform | ✓ Good — clean state machine |
| TCP-AO deferred beyond v2.2 | FRR interop status unverified; kernel 6.7+ only | — Pending |
| Additive parallel V6 structs, not generics | Preserves 364-test IPv4 suite untouched | ✓ Good — zero IPv4 regressions |
| AFI dispatch at RibManager boundary | Session/FSM actors stay fully AFI-agnostic | ✓ Good — clean separation |
| TCP-MD5 short-circuited for IPv6 peers | TCP-AO is the proper IPv6 auth solution | ✓ Good — deferred to v2.2 |
| OTC type 35 explicit match before Unknown fallthrough | Prevents route leak protection bypass via transitive passthrough | ✓ Good — critical RFC 9234 guard |
| HashMap VRP table not iptrie for RPKI | iptrie only does LPM; RFC 6811 requires covering-prefix scan (O(32)) | ✓ Good — correct semantics |
| Parallel nlri_add_path field not type change | Preserves all existing ParsedUpdate callers untouched | ✓ Good — zero blast radius |
| Add-Path path IDs per-session not global | Two peers sending path_id=1 for same prefix produce distinct entries | ✓ Good — per RFC 7911 |
| IPv6 Add-Path deferred to future milestone | ParsedUpdate V6 add_path fields not yet needed | — Pending |

## Current State

Production-grade dual-stack BGP speaker with security, path diversity, and operational tooling:
- GTSM/TTL Security (RFC 5082) — TTL=255 enforcement for eBGP single-hop sessions
- Shutdown Communication (RFC 9003) — human-readable reasons in NOTIFICATION Cease
- BGP Roles/OTC (RFC 9234) — route leak prevention via capability negotiation and OTC enforcement
- RPKI/ROV (RFC 6811/8210) — RTR client connecting to Routinator, per-route validation state, reject-invalid policy
- Add-Path (RFC 7911) — multiple paths per prefix, path ID encoding, best-path guarantee
- Complete attribute pipeline (unknown forwarding, Extended/Large Communities, AS4 interop)
- Per-session capability tracking with IPv6 MP (AFI=2/SAFI=1) negotiation
- Route Refresh with Enhanced markers (code 70), MRAI timer enforcement
- Multi-vendor interop (FRR + BIRD) for both IPv4 and IPv6
- TCP-MD5 session authentication (RFC 2385) — IPv4 only
- Graceful Restart (RFC 4724 + RFC 8538) — fully IPv6-aware with per-AFI EoR and stale handling
- IPv6 MP-BGP (RFC 4760/2545) — parallel RIB tables, FIB sync, dual-stack transport
- BFD (RFC 5880/5881) — sub-second failure detection with BGP Cease subcode 10
- Interactive CLI (reedline REPL, tab completion, show commands, config mode)
- Configuration persistence (save/load/diff with atomic writes)
- gRPC management interface with operational state API

**Stats:** ~27,500 LOC Rust, 734 tests passing, 6 milestones shipped (v1.0 through v2.3)

## Evolution

This document evolves at phase transitions and milestone boundaries.

**After each phase transition** (via `/gsd:transition`):
1. Requirements invalidated? → Move to Out of Scope with reason
2. Requirements validated? → Move to Validated with phase reference
3. New requirements emerged? → Add to Active
4. Decisions to log? → Add to Key Decisions
5. "What This Is" still accurate? → Update if drifted

**After each milestone** (via `/gsd:complete-milestone`):
1. Full review of all sections
2. Core Value check — still the right priority?
3. Audit Out of Scope — reasons still valid?
4. Update Context with current state

---
*Last updated: 2026-03-28 after v3.0 milestone started*
