# Requirements: OpenRouter

**Defined:** 2026-03-23
**Core Value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology

## v2.3 Requirements

Requirements for milestone v2.3: BGP Security & Path Diversity. Each maps to roadmap phases.

### GTSM / TTL Security (RFC 5082)

- [x] **GTSM-01**: Router sets IP_TTL=255 on outbound TCP for GTSM-enabled eBGP peers
- [x] **GTSM-02**: Router sets IP_MINTTL=255 on listener socket for GTSM-enabled peers, dropping sub-255 TTL packets
- [x] **GTSM-03**: Router supports IPv6 GTSM via IPV6_MINHOPCOUNT socket option
- [x] **GTSM-04**: GTSM is configurable per-peer via `ttl_security` config flag (default off)

### Shutdown Communication (RFC 9003)

- [x] **SHUT-01**: Router encodes shutdown reason (0-255 octets UTF-8) in Cease NOTIFICATION subcodes 2 and 4
- [x] **SHUT-02**: Router decodes and logs shutdown reason from received Cease NOTIFICATION subcodes 2 and 4
- [x] **SHUT-03**: Operator can specify shutdown reason via CLI and gRPC when administratively shutting down a peer

### BGP Roles / OTC (RFC 9234)

- [x] **ROLE-01**: Router negotiates BGP Role capability (code 9) in OPEN with Provider/Customer/Peer/RS/RS-Client values
- [x] **ROLE-02**: Router sets OTC attribute (type 35) on egress to Customer/Peer/RS-Client when not already present
- [x] **ROLE-03**: Router rejects routes with OTC on ingress from Customer/RS-Client (leak detection)
- [x] **ROLE-04**: Router sends Role Mismatch NOTIFICATION (error 2, subcode 11) on incompatible role pairs
- [x] **ROLE-05**: Router operates in opportunistic mode by default (proceeds if peer lacks Role capability)
- [x] **ROLE-06**: Router supports per-peer strict mode that requires Role capability from peer

### Add-Path (RFC 7911)

- [x] **APATH-01**: Router negotiates Add-Path capability (code 69) per-AFI/SAFI with send/receive/both modes
- [x] **APATH-02**: Router encodes 4-byte path identifier prepended to NLRI when sending to Add-Path-capable peers
- [x] **APATH-03**: Router decodes path-ID-prefixed NLRI from Add-Path-capable peers
- [x] **APATH-04**: Router allocates path IDs per (peer, AFI, SAFI) — not reusing upstream path IDs
- [x] **APATH-05**: Router always includes best path in the advertised path set
- [x] **APATH-06**: Router stores multiple paths per prefix in Adj-RIB-In from Add-Path peers

### RPKI / ROV (RFC 6811, RFC 8210)

- [x] **RPKI-01**: Router connects to external RPKI cache via RTR protocol (RFC 8210) over TCP
- [x] **RPKI-02**: Router sends Reset Query on startup and Serial Query for incremental updates
- [x] **RPKI-03**: Router maintains in-memory VRP table from received IPv4/IPv6 Prefix PDUs
- [x] **RPKI-04**: Router assigns Valid/Invalid/NotFound validation state to each route using VRP table lookup
- [x] **RPKI-05**: Router re-validates routes when VRP table changes
- [x] **RPKI-06**: Router supports configurable RPKI policy per-peer (prefer-valid, reject-invalid)
- [x] **RPKI-07**: Router retains stale VRP table during RTR cache reconnection (does not flush on disconnect)
- [x] **RPKI-08**: Router exposes RPKI validation state via gRPC and CLI show commands

## Future Requirements

### Deferred to v2.4+

- **RPKI-F01**: RTR over TLS transport security for RPKI cache connection
- **RPKI-F02**: Multi-cache RTR failover with priority ordering
- **RPKI-F03**: RPKI inline relying party (no external cache dependency)
- **APATH-F01**: ECMP multipath FIB programming with Add-Path paths
- **SEC-F01**: BGPsec per-hop path validation (RFC 8205)

## Out of Scope

| Feature | Reason |
|---------|--------|
| BGPsec (RFC 8205) | Per-hop RPKI Router Key infrastructure; near-zero deployment; massively complex |
| RTR over SSH/TLS | Plaintext TCP to localhost/trusted validator is universal pattern |
| Multi-cache RTR failover | Significant complexity; single cache + stale retention sufficient for v2.3 |
| ECMP FIB with Add-Path | Separate forwarding-plane feature; conflates advertisement diversity with local forwarding |
| Add-Path ECMP load balancing | Requires FIB multipath support not yet built |
| BGP Roles strict mode as default | Would break peers not supporting RFC 9234 |

## Traceability

| Requirement | Phase | Status |
|-------------|-------|--------|
| GTSM-01 | Phase 26 | Complete |
| GTSM-02 | Phase 26 | Complete |
| GTSM-03 | Phase 26 | Complete |
| GTSM-04 | Phase 26 | Complete |
| SHUT-01 | Phase 26 | Complete |
| SHUT-02 | Phase 26 | Complete |
| SHUT-03 | Phase 26 | Complete |
| ROLE-01 | Phase 27 | Complete |
| ROLE-02 | Phase 27 | Complete |
| ROLE-03 | Phase 27 | Complete |
| ROLE-04 | Phase 27 | Complete |
| ROLE-05 | Phase 27 | Complete |
| ROLE-06 | Phase 27 | Complete |
| APATH-01 | Phase 29 | Complete |
| APATH-02 | Phase 29 | Complete |
| APATH-03 | Phase 29 | Complete |
| APATH-04 | Phase 29 | Complete |
| APATH-05 | Phase 29 | Complete |
| APATH-06 | Phase 29 | Complete |
| RPKI-01 | Phase 28 | Complete |
| RPKI-02 | Phase 28 | Complete |
| RPKI-03 | Phase 28 | Complete |
| RPKI-04 | Phase 28 | Complete |
| RPKI-05 | Phase 28 | Complete |
| RPKI-06 | Phase 28 | Complete |
| RPKI-07 | Phase 28 | Complete |
| RPKI-08 | Phase 28 | Complete |

**Coverage:**
- v2.3 requirements: 27 total
- Mapped to phases: 27
- Unmapped: 0 ✓

---
*Requirements defined: 2026-03-23*
*Last updated: 2026-03-23 after roadmap creation (traceability complete)*
