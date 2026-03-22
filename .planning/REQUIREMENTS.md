# Requirements: OpenRouter

**Defined:** 2026-03-22
**Core Value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology

## v2.1 Requirements

Requirements for IPv6 Unicast MP-BGP. Each maps to roadmap phases.

### Wire Codec

- [x] **CODEC-01**: Router can parse MP_REACH_NLRI (type 14) with IPv6 AFI/SAFI and variable-length next-hop
- [x] **CODEC-02**: Router can parse MP_UNREACH_NLRI (type 15) with IPv6 AFI/SAFI and withdrawn routes
- [x] **CODEC-03**: Router can encode MP_REACH_NLRI with 16-byte (global) or 32-byte (global+link-local) next-hop per RFC 2545
- [x] **CODEC-04**: Router can encode MP_UNREACH_NLRI for IPv6 route withdrawals
- [x] **CODEC-05**: Router rejects type-3 NEXT_HOP attribute in UPDATEs carrying MP_REACH_NLRI per RFC 4760

### Capability Negotiation

- [x] **CAP-01**: Router advertises Multiprotocol Extensions capability (AFI=2, SAFI=1) in OPEN message
- [x] **CAP-02**: Router gates IPv6 UPDATE dispatch on negotiated multiprotocol capability
- [x] **CAP-03**: Router includes IPv6 AFI/SAFI in GR capability per-AFI list when both GR and MP-BGP are configured

### RIB Tables

- [x] **RIB-01**: Router maintains separate Adj-RIB-In, Loc-RIB, Adj-RIB-Out tables for IPv6 unicast
- [x] **RIB-02**: Router runs best path selection on IPv6 routes using same 9-step decision process
- [x] **RIB-03**: Router detects IPv6 End-of-RIB via UPDATE with MP_UNREACH_NLRI {AFI=2, SAFI=1, withdrawn=[]}
- [x] **RIB-04**: Router dispatches IPv6 updates to peers that negotiated AFI=2/SAFI=1

### Policy Engine

- [x] **POL-01**: Prefix lists can match IPv6 prefixes
- [x] **POL-02**: Route maps apply address-family guards (IPv4 rules skip IPv6 routes and vice versa)
- [x] **POL-03**: Route maps can set/match IPv6 next-hop

### FIB Sync

- [x] **FIB-01**: Router installs IPv6 routes into kernel FIB via netlink
- [x] **FIB-02**: Router withdraws IPv6 routes from kernel FIB via netlink
- [x] **FIB-03**: Router sets RTA_OIF (interface index) for link-local IPv6 next-hops

### Transport & Lab

- [x] **XPORT-01**: Router can establish BGP session over IPv6 TCP transport
- [x] **XPORT-02**: Router listens on both IPv4 (0.0.0.0:179) and IPv6 ([::]:179) for incoming connections
- [x] **XPORT-03**: Containerlab topology validates end-to-end IPv6 route exchange with FRR peer
- [x] **XPORT-04**: Containerlab topology validates end-to-end IPv6 route exchange with BIRD peer

## Future Requirements

### Authentication (v2.2)

- **AUTH-01**: TCP-AO authentication for BGP sessions (RFC 5925)

### Operations (v2.2)

- **OPS-01**: CLI interface for router configuration
- **OPS-02**: BFD (RFC 5880) for fast failure detection

## Out of Scope

| Feature | Reason |
|---------|--------|
| VPNv4/VPNv6 (RFC 4364) | L3VPN is v3+ scope |
| IPv4 multicast (AFI=1, SAFI=2) | Unicast only for v2.1 |
| Add-Path (RFC 7911) | Not needed for IPv6 unicast MVP |
| TCP-MD5 for IPv6 peers | Existing guard; TCP-AO is the proper IPv6 auth solution (v2.2) |
| IPv6 flowspec (AFI=2, SAFI=133) | Beyond v2.1 scope |

## Traceability

| Requirement | Phase | Status |
|-------------|-------|--------|
| CODEC-01 | Phase 17 | Complete |
| CODEC-02 | Phase 17 | Complete |
| CODEC-03 | Phase 17 | Complete |
| CODEC-04 | Phase 17 | Complete |
| CODEC-05 | Phase 17 | Complete |
| CAP-01 | Phase 18 | Complete |
| CAP-02 | Phase 18 | Complete |
| CAP-03 | Phase 18 | Complete |
| RIB-01 | Phase 19 | Complete |
| RIB-02 | Phase 19 | Complete |
| RIB-03 | Phase 19 | Complete |
| RIB-04 | Phase 19 | Complete |
| POL-01 | Phase 20 | Complete |
| POL-02 | Phase 20 | Complete |
| POL-03 | Phase 20 | Complete |
| FIB-01 | Phase 21 | Complete |
| FIB-02 | Phase 21 | Complete |
| FIB-03 | Phase 21 | Complete |
| XPORT-01 | Phase 22 | Complete |
| XPORT-02 | Phase 22 | Complete |
| XPORT-03 | Phase 22 | Complete |
| XPORT-04 | Phase 22 | Complete |

**Coverage:**
- v2.1 requirements: 22 total
- Mapped to phases: 22
- Unmapped: 0

---
*Requirements defined: 2026-03-22*
*Last updated: 2026-03-22 after roadmap creation*
