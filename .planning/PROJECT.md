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

### Active

<!-- v2.0 scope -->

- ✓ Graceful Restart helper role — maintain stale routes during peer restart (RFC 4724) — v2.0
- ✓ Graceful Restart restarting speaker role — defer route selection during own restart (RFC 4724) — v2.0
- ✓ End-of-RIB marker detection per AFI/SAFI (RFC 4724) — v2.0
- ✓ GR capability advertisement and negotiation in OPEN message — v2.0
- ✓ Stale route retention with configurable stalepath timer — v2.0
- ✓ TCP-MD5 signature option for BGP session authentication (RFC 2385) — v2.0
- [ ] TCP-AO authentication for BGP sessions (RFC 5925)

### Out of Scope

- OSPF/IS-IS — deferred to v2 (BGP first approach)
- MPLS/Segment Routing — deferred to v2+
- Custom hardware/ASIC/FPGA acceleration — software only
- IPv6 / multiprotocol BGP — v2.1 (focus on IPv4 BGP first)
- BMP/RPKI — advanced BGP features for later
- Route Dampening (RFC 2439) — RIPE-580 discourages; over-suppresses legitimate routes
- Enhanced Route Refresh capability code 70 — FRR bug #16126 breaks refresh without GR capability
- CLI / config persistence — v2.2
- BFD (RFC 5880) — v2.2

## Context

- This is a learning project motivated by wanting to deeply understand routing protocols
- Rust chosen for memory safety and performance without GC overhead
- Peers with FRRouting (FRR) and BIRD in virtual lab environments (Containerlab)
- Success means running as a router in a simulated ISP topology handling real traffic flows
- BGP is the starting protocol — it's the most interesting for ISP operations and holds the internet together
- Testing strategy: unit tests for protocol logic + virtual lab for end-to-end validation
- Shipped v1.0 (core BGP) and v1.1 (production readiness) — 11,209 LOC Rust, 306 tests passing

## Constraints

- **Language**: Rust — non-negotiable, part of the learning goal
- **Hardware**: Commodity x86 servers — no custom hardware
- **Testing**: Must be testable against real BGP implementations (FRR, BIRD) in virtual labs
- **Standards**: RFC-compliant — BGP-4 (RFC 4271), Route Reflection (RFC 4456), Route Refresh (RFC 2918), Extended Communities (RFC 4360), Large Communities (RFC 8092), AS4 (RFC 6793), Graceful Restart (RFC 4724), TCP-MD5 (RFC 2385), TCP-AO (RFC 5925)

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| BGP first, other protocols later | Most interesting for ISP work, manageable scope | ✓ Good |
| Rust for implementation | Memory safety + performance + learning Rust networking | ✓ Good |
| Software-only on commodity hardware | Keeps scope to code, no hardware complexity | ✓ Good |
| eBGP + iBGP with route reflector in v1 | Deep enough to be meaningful, covers real ISP patterns | ✓ Good |
| Containerlab for integration testing | Industry standard for network lab testing | ✓ Good |
| Harden BGP before new protocols in v1.1 | Missing attributes/features limit interop with production peers | ✓ Good — 29 requirements shipped |
| Skip Enhanced Route Refresh capability code 70 | FRR bug #16126 breaks without GR capability; send BoRR/EoRR without advertising | ✓ Good — interop validated |
| Skip Graceful Restart capability | Advertising without full EoR causes 120s+ stale route retention | ✓ Good — deferred to v2 |
| BIRD added alongside FRR for interop | Strict RFC validation from a second implementation | ✓ Good |
| GR + TCP auth before MP-BGP | GR for IPv4-only is simpler, extends naturally when MP-BGP lands in v2.1 | — Pending |
| Split v2 into three milestones | v2.0 GR+auth, v2.1 MP-BGP, v2.2 CLI+BFD — keeps milestones shippable | — Pending |

## Current Milestone: v2.0 Graceful Restart & Session Hardening

**Goal:** Production-viable session resilience — Graceful Restart (helper + restarting speaker) and TCP-based peer authentication.

**Target features:**
- Graceful Restart with full EoR, helper and restarting roles (RFC 4724)
- TCP-MD5 (RFC 2385) / TCP-AO (RFC 5925) peer authentication

## Current State

v2.0 complete — Graceful Restart & Session Hardening shipped. The router is a fully RFC-compliant BGP speaker with:
- Complete attribute pipeline (unknown forwarding, Extended/Large Communities, AS4 interop)
- Per-session capability tracking and negotiated state
- Route Refresh with Enhanced markers
- MRAI timer enforcement
- Community-based policy matching
- Multi-vendor interop (FRR + BIRD)
- TCP-MD5 session authentication (RFC 2385) with FRR + BIRD interop validated
- Graceful Restart helper role (RFC 4724) — stale route retention, stalepath timer, EoR detection
- GR capability (code 64) and Enhanced Route Refresh (code 70) advertised atomically
- Graceful Restart restarting speaker (RFC 4724) — R bit, Selection Deferral Timer, EoR broadcast
- NOTIFICATION-based GR (RFC 8538) — Hard Reset distinction, graceful CEASE handling
- GR and Auth observability via gRPC GetOperationalState (stale counts, timer remaining, auth status)

---
*Last updated: 2026-03-21 after v2.0 milestone complete*
