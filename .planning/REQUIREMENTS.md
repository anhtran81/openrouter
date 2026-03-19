# Requirements: OpenRouter

**Defined:** 2026-03-19
**Core Value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology.

## v1 Requirements

### BGP Session (SES)

- [x] **SES-01**: Router establishes BGP session with FRR peer (full FSM: Idle → Established)
- [x] **SES-02**: Router handles all 4 BGP message types (OPEN, UPDATE, KEEPALIVE, NOTIFICATION)
- [x] **SES-03**: Router negotiates capabilities in OPEN message (RFC 5492)
- [x] **SES-04**: Router advertises and handles 4-byte ASN capability (RFC 6793)
- [x] **SES-05**: Router negotiates hold timer to minimum of both peers' values
- [x] **SES-06**: Router sends KEEPALIVE at 1/3 negotiated hold time
- [x] **SES-07**: Router tears down session with NOTIFICATION on hold timer expiry
- [x] **SES-08**: Router handles connection collision detection (RFC 4271 §6.8)
- [x] **SES-09**: Router implements SendHoldTimer (RFC 9687)
- [x] **SES-10**: Router supports multiple simultaneous BGP peers
- [x] **SES-11**: Router uses cancel-safe message framing (tokio_util::codec::Framed)

### Route Processing (RTE)

- [x] **RTE-01**: Router parses UPDATE messages with all mandatory path attributes (ORIGIN, AS_PATH, NEXT_HOP)
- [x] **RTE-02**: Router handles well-known discretionary attributes (LOCAL_PREF, ATOMIC_AGGREGATE)
- [x] **RTE-03**: Router handles optional attributes (MED, COMMUNITY, AGGREGATOR)
- [x] **RTE-04**: Router implements RFC 7606 error handling (treat-as-withdraw, not session reset)
- [x] **RTE-05**: Router maintains three-table RIB (Adj-RIB-In, Loc-RIB, Adj-RIB-Out)
- [x] **RTE-06**: Router implements full 9-step BGP path selection algorithm (RFC 4271 §9.1)
- [x] **RTE-07**: Router correctly compares MED only within same neighboring AS
- [x] **RTE-08**: Router generates UPDATE messages with proper NLRI packing
- [x] **RTE-09**: Router handles BGP communities (RFC 1997) — match, set, propagate

### Policy (POL)

- [x] **POL-01**: Router supports prefix list filtering (inbound and outbound)
- [x] **POL-02**: Router supports route maps with match/set clauses
- [x] **POL-03**: Router enforces RFC 8212 (no implicit eBGP route acceptance without policy)
- [x] **POL-04**: Route maps can match on prefix-list, community, AS path
- [x] **POL-05**: Route maps can set local-pref, community, next-hop, MED

### Forwarding (FWD)

- [x] **FWD-01**: Router programs learned routes into Linux kernel FIB via netlink
- [x] **FWD-02**: Router removes withdrawn routes from kernel FIB
- [x] **FWD-03**: Router validates next-hop reachability before FIB installation
- [x] **FWD-04**: Router forwards packets end-to-end through the kernel based on installed routes
- [x] **FWD-05**: Router logs FIB installation failures with reason

### eBGP (EBG)

- [x] **EBG-01**: Router peers with external AS neighbors
- [x] **EBG-02**: Router prepends own AS to AS_PATH on eBGP advertisements
- [x] **EBG-03**: Router sets NEXT_HOP to own interface address for eBGP peers
- [x] **EBG-04**: Router exchanges routes with multiple eBGP peers simultaneously

### iBGP (IBG)

- [x] **IBG-01**: Router peers with internal AS neighbors
- [x] **IBG-02**: Router does not prepend AS_PATH for iBGP advertisements
- [x] **IBG-03**: Router implements next-hop-self for iBGP peers
- [x] **IBG-04**: Router propagates LOCAL_PREF within the AS

### Route Reflector (RR)

- [x] **RR-01**: Router operates as a route reflector (RFC 4456)
- [x] **RR-02**: Router adds ORIGINATOR_ID attribute when reflecting routes
- [x] **RR-03**: Router prepends own CLUSTER_ID to CLUSTER_LIST when reflecting
- [x] **RR-04**: Router drops routes where ORIGINATOR_ID matches own BGP ID (loop prevention)
- [x] **RR-05**: Router drops routes where own CLUSTER_ID is in CLUSTER_LIST (loop prevention)
- [x] **RR-06**: Router reflects routes between RR clients and non-clients correctly

### Management (MGT)

- [ ] **MGT-01**: Router provides NETCONF interface for configuration (RFC 6241)
- [ ] **MGT-02**: Router uses YANG data model for configuration schema (RFC 7950)
- [ ] **MGT-03**: NETCONF supports get-config and edit-config operations
- [ ] **MGT-04**: Configuration changes apply without session teardown (soft reconfiguration)

### Testing (TST)

- [x] **TST-01**: Unit tests cover BGP FSM state transitions exhaustively
- [x] **TST-02**: Unit tests cover path selection algorithm (all 9 steps)
- [x] **TST-03**: Unit tests cover UPDATE message parsing including malformed attributes
- [ ] **TST-04**: Integration tests validate eBGP session with FRR in Containerlab
- [ ] **TST-05**: Integration tests validate iBGP + route reflector topology
- [ ] **TST-06**: Integration tests validate end-to-end packet forwarding
- [ ] **TST-07**: Containerlab topology simulates a small ISP (multiple ASes, eBGP + iBGP)

## v2 Requirements

### Protocol Extensions

- **EXT-01**: Large BGP communities (RFC 8092)
- **EXT-02**: AS path access lists with regex matching
- **EXT-03**: TCP MD5 session authentication (RFC 2385)
- **EXT-04**: GTSM / TTL security (RFC 5082)
- **EXT-05**: BGP multipath / ECMP
- **EXT-06**: Structured BGP event log (machine-readable JSON)
- **EXT-07**: Soft reconfiguration (replay Adj-RIB-In through new policy)

### New Protocols

- **PROTO-01**: OSPF/IS-IS interior gateway protocol
- **PROTO-02**: MPLS / Segment Routing
- **PROTO-03**: IPv6 / Multiprotocol BGP (RFC 4760)
- **PROTO-04**: BFD for sub-second failure detection (RFC 5880)
- **PROTO-05**: RPKI / ROA validation (RFC 8210)

## Out of Scope

| Feature | Reason |
|---------|--------|
| BGP Graceful Restart (RFC 4724) | Documented interop issues, harmful in BFD scenarios, not needed for learning |
| BMP (RFC 7854) | Separate protocol with own session management; structured log covers the need |
| BGP Confederations (RFC 5065) | Route reflectors cover the same problem; more common in practice |
| CLI / vtysh-style interface | NETCONF/YANG is the management plane; CLI adds scope without teaching routing |
| SNMP | Effectively deprecated for new implementations |
| BGP Flowspec (RFC 5575) | Different use case (DDoS mitigation); massive scope |
| Hardware / ASIC acceleration | Software-only by design |
| IPv6 / MP-BGP in v1 | Doubles test surface; focus IPv4 unicast first |

## Traceability

| Requirement | Phase | Status |
|-------------|-------|--------|
| SES-01..11 | Phase 1: BGP Types, Codec, and FSM | Pending |
| TST-01 | Phase 1: BGP Types, Codec, and FSM | Complete |
| RTE-01..09 | Phase 2: UPDATE Parsing and RIB Pipeline | Pending |
| TST-02..03 | Phase 2: UPDATE Parsing and RIB Pipeline | Pending |
| POL-01..05 | Phase 3: Policy Engine | Pending |
| FWD-01..05 | Phase 4: FIB and Packet Forwarding | Pending |
| EBG-01..04 | Phase 5: eBGP Peering | Pending |
| IBG-01..04 | Phase 6: iBGP Peering | Pending |
| RR-01..06 | Phase 7: Route Reflector | Pending |
| MGT-01..04 | Phase 8: NETCONF/YANG Management Interface | Pending |
| TST-04..07 | Phase 9: Integration Lab Validation | Pending |

**Coverage:**
- v1 requirements: 55 total (SES:11 + RTE:9 + POL:5 + FWD:5 + EBG:4 + IBG:4 + RR:6 + MGT:4 + TST:7)
- Mapped to phases: 55
- Unmapped: 0

Note: prior count of 50 undercounted TST (7 items, not 5).

---
*Requirements defined: 2026-03-19*
*Last updated: 2026-03-19 — traceability updated to 9-phase fine-granularity roadmap*
