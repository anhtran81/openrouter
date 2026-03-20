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

### Active

<!-- v1.1 scope — BGP production readiness -->

(Defining requirements for v1.1)

### Out of Scope

- OSPF/IS-IS — deferred to v2 (BGP first approach)
- MPLS/Segment Routing — deferred to v2+
- Custom hardware/ASIC/FPGA acceleration — software only
- High availability / graceful restart — v2 concern
- IPv6 / multiprotocol BGP — v2 (focus on IPv4 BGP first)
- BMP/RPKI — advanced BGP features for later

## Context

- This is a learning project motivated by wanting to deeply understand routing protocols
- Rust chosen for memory safety and performance without GC overhead
- Will peer with FRRouting (FRR) in virtual lab environments (Containerlab/GNS3)
- Success means running as a router in a simulated ISP topology handling real traffic flows
- BGP is the starting protocol — it's the most interesting for ISP operations and holds the internet together
- Testing strategy: unit tests for protocol logic + virtual lab for end-to-end validation

## Constraints

- **Language**: Rust — non-negotiable, part of the learning goal
- **Hardware**: Commodity x86 servers — no custom hardware
- **Testing**: Must be testable against real BGP implementations (FRR, BIRD) in virtual labs
- **Standards**: RFC-compliant — BGP-4 (RFC 4271), Route Reflection (RFC 4456)

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| BGP first, other protocols later | Most interesting for ISP work, manageable scope | ✓ Good |
| Rust for implementation | Memory safety + performance + learning Rust networking | ✓ Good |
| Software-only on commodity hardware | Keeps scope to code, no hardware complexity | ✓ Good |
| eBGP + iBGP with route reflector in v1 | Deep enough to be meaningful, covers real ISP patterns | ✓ Good |
| Containerlab for integration testing | Industry standard for network lab testing | ✓ Good |
| Harden BGP before new protocols in v1.1 | Missing attributes/features limit interop with production peers | — Pending |

## Current Milestone: v1.1 BGP Production Readiness

**Goal:** Make the BGP implementation production-grade by adding missing attributes, capabilities, and protocol features needed for real-world interoperability.

**Target features:**
- Additional BGP path attributes (ATOMIC_AGGREGATE, AGGREGATOR, extended communities, etc.)
- Missing BGP capabilities and protocol features
- Production-grade error handling and edge cases
- Enhanced interoperability with FRR/BIRD peers

---
*Last updated: 2026-03-20 after v1.1 milestone start*
