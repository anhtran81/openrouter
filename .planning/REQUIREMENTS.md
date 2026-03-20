# Requirements: OpenRouter

**Defined:** 2026-03-20
**Core Value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology

## v1.1 Requirements

Requirements for BGP production readiness. Each maps to roadmap phases.

### Attribute Completeness

- [x] **ATTR-01**: Router correctly forwards unknown optional-transitive attributes with PARTIAL bit set
- [x] **ATTR-02**: Router parses Extended Communities (RFC 4360, type 16) into typed variant
- [x] **ATTR-03**: Router passes Extended Communities through on re-advertisement
- [x] **ATTR-04**: Router parses Large Communities (RFC 8092, type 32) into typed variant
- [x] **ATTR-05**: Router passes Large Communities through on re-advertisement
- [x] **ATTR-06**: Router encodes ATOMIC_AGGREGATE on UPDATE re-advertisement
- [x] **ATTR-07**: Router encodes AGGREGATOR on UPDATE re-advertisement (4-byte/2-byte ASN aware)
- [x] **ATTR-08**: Router preserves PARTIAL bit on re-advertised attributes per RFC 4271 §5.1.8

### Session & Capability

- [x] **SESS-01**: Router parses AS4_PATH (type 17) and reconstructs canonical AS_PATH per RFC 6793 §4.2.3
- [x] **SESS-02**: Router parses AS4_AGGREGATOR (type 18) and uses it for AGGREGATOR reconstruction
- [x] **SESS-03**: Router strips AS4_PATH/AS4_AGGREGATOR from Adj-RIB-Out to 4-byte peers
- [x] **SESS-04**: Router tracks negotiated capabilities per session (route refresh, 4-byte ASN)
- [x] **SESS-05**: Router exposes negotiated hold time via gRPC GetOperationalState
- [x] **SESS-06**: User can configure per-peer connect-retry interval
- [x] **SESS-07**: Router compares MED across different ASes when always-compare-med is enabled

### Route Refresh & Timing

- [x] **RFRSH-01**: Router handles incoming ROUTE-REFRESH (RFC 2918) by re-sending full Adj-RIB-Out
- [x] **RFRSH-02**: Router sends End-of-RIB marker after route refresh re-advertisement
- [x] **RFRSH-03**: Router gates ROUTE-REFRESH sends on per-peer capability negotiation
- [x] **RFRSH-04**: User can trigger soft-reconfig-in via gRPC (sends ROUTE-REFRESH to peer)
- [x] **RFRSH-05**: Router supports Enhanced Route Refresh BoRR/EoRR markers (RFC 7313)
- [x] **RFRSH-06**: Router enforces configurable MRAI per peer (default 30s eBGP, 5s iBGP)
- [x] **RFRSH-07**: Router batches pending UPDATE changes and flushes when MRAI timer expires

### Policy

- [ ] **POL-01**: User can match on Extended Community type/subtype in route maps
- [ ] **POL-02**: User can set Extended Community values in route maps
- [ ] **POL-03**: User can match on Large Community (global admin, local data) in route maps
- [ ] **POL-04**: User can set Large Community values in route maps

### Interop Validation

- [x] **INTOP-01**: BIRD peer added to Containerlab topology for strict RFC attribute validation
- [x] **INTOP-02**: Integration tests verify attribute pass-through with FRR and BIRD peers
- [x] **INTOP-03**: Integration tests verify route refresh works with FRR `clear bgp soft`

## v2 Requirements

Deferred to future release. Tracked but not in current roadmap.

### Graceful Restart

- **GR-01**: Router implements full Graceful Restart state machine (RFC 4724)
- **GR-02**: Router sends End-of-RIB marker on session establishment
- **GR-03**: Router preserves forwarding state during control-plane restart

### Advanced BGP

- **ADV-01**: Router supports Add-Path send/receive (RFC 7911)
- **ADV-02**: Router integrates BFD for sub-second failure detection (RFC 5880)
- **ADV-03**: Router validates route origins via RPKI/ROA

### Multiprotocol

- **MP-01**: Router supports IPv6 unicast AFI/SAFI
- **MP-02**: Router supports MP-BGP capability negotiation (RFC 4760)

## Out of Scope

| Feature | Reason |
|---------|--------|
| Route Dampening (RFC 2439) | RIPE-580 discourages; over-suppresses legitimate routes |
| Long-Lived Graceful Restart (RFC 9494) | Depends on full GR (v2) |
| Enhanced Route Refresh capability code 70 | FRR bug #16126 breaks refresh without GR capability |
| Graceful Restart capability advertisement | Advertising without full EoR causes 120s+ stale route retention |
| OSPF/IS-IS | Deferred to v2 (BGP first approach) |
| MPLS/Segment Routing | Deferred to v2+ |

## Traceability

| Requirement | Phase | Status |
|-------------|-------|--------|
| ATTR-01 | Phase 10 | Complete |
| ATTR-02 | Phase 10 | Complete |
| ATTR-03 | Phase 10 | Complete |
| ATTR-04 | Phase 10 | Complete |
| ATTR-05 | Phase 10 | Complete |
| ATTR-06 | Phase 10 | Complete |
| ATTR-07 | Phase 10 | Complete |
| ATTR-08 | Phase 10 | Complete |
| SESS-01 | Phase 10 | Complete |
| SESS-02 | Phase 10 | Complete |
| SESS-03 | Phase 10 | Complete |
| SESS-04 | Phase 11 | Complete |
| SESS-05 | Phase 11 | Complete |
| SESS-06 | Phase 11 | Complete |
| SESS-07 | Phase 11 | Complete |
| RFRSH-01 | Phase 12 | Complete |
| RFRSH-02 | Phase 12 | Complete |
| RFRSH-03 | Phase 12 | Complete |
| RFRSH-04 | Phase 12 | Complete |
| RFRSH-05 | Phase 12 | Complete |
| RFRSH-06 | Phase 12 | Complete |
| RFRSH-07 | Phase 12 | Complete |
| POL-01 | Phase 12 | Pending |
| POL-02 | Phase 12 | Pending |
| POL-03 | Phase 12 | Pending |
| POL-04 | Phase 12 | Pending |
| INTOP-01 | Phase 12 | Complete |
| INTOP-02 | Phase 12 | Complete |
| INTOP-03 | Phase 12 | Complete |

**Coverage:**
- v1.1 requirements: 29 total
- Mapped to phases: 29
- Unmapped: 0 ✓

---
*Requirements defined: 2026-03-20*
*Last updated: 2026-03-20 — traceability mapped (phases 10–12)*
