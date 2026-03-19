# Feature Research

**Domain:** Software BGP Router (Learning-focused, ISP-grade protocol correctness)
**Researched:** 2026-03-19
**Confidence:** HIGH (core BGP standards well-documented via RFCs; differentiators from ecosystem analysis)

---

## Feature Landscape

### Table Stakes — MUST Have

Features that any BGP implementation must have to peer with real routers or be RFC 4271 compliant. Missing any of these means the implementation cannot establish a session with FRR or forward traffic.

| Feature | RFC | Priority | Complexity | Notes |
|---------|-----|----------|------------|-------|
| BGP Finite State Machine (6-state) | RFC 4271 §8 | MUST | MEDIUM | Idle → Connect → Active → OpenSent → OpenConfirm → Established; ConnectRetryTimer, HoldTimer, KeepaliveTimer all required |
| TCP session management (active + passive) | RFC 4271 §8.1 | MUST | LOW | Active mode: router initiates connection to TCP 179. Passive mode: router listens for incoming connections. Both needed for iBGP and eBGP |
| OPEN message handling | RFC 4271 §4.2 | MUST | MEDIUM | Exchange BGP version, ASN, hold time, BGP identifier; validate all fields; send NOTIFICATION on any error |
| Capabilities negotiation (OPEN optional params) | RFC 5492 | MUST | LOW | Capability TLVs in OPEN; negotiate 4-byte ASN, multiprotocol, etc.; if capability unsupported, send Unsupported Capability (subcode 7) |
| UPDATE message — path attributes | RFC 4271 §4.3 | MUST | HIGH | TLV-encoded path attributes; must parse well-known mandatory (ORIGIN, AS_PATH, NEXT_HOP); reject malformed updates with NOTIFICATION |
| UPDATE message — NLRI encoding | RFC 4271 §4.3 | MUST | MEDIUM | Length/prefix pairs for advertised and withdrawn prefixes; multiple NLRI per UPDATE if same path attributes |
| UPDATE error handling (treat-as-withdraw) | RFC 7606 | MUST | MEDIUM | Revised error handling: malformed attribute should withdraw affected routes, not reset the session; improves stability vs. original RFC 4271 approach |
| KEEPALIVE message | RFC 4271 §4.4 | MUST | LOW | 19-byte fixed header; sent at 1/3 hold time; hold timer expiry must trigger NOTIFICATION + session teardown |
| NOTIFICATION message | RFC 4271 §4.5 | MUST | LOW | Error code + subcode + data; triggers immediate session teardown; 6 error codes, each with subcodes |
| FSM error subcodes | RFC 6608 | MUST | LOW | Mandatory subcodes for FSM errors: Unspecified, Unexpected message in OpenSent, Unexpected message in OpenConfirm, Unexpected message in Established |
| eBGP peering (external BGP) | RFC 4271 | MUST | MEDIUM | Peers in different AS; AS path prepended on advertisement to peer; TTL = 1 by default; NEXT_HOP set to local interface |
| iBGP peering (internal BGP) | RFC 4271 | MUST | MEDIUM | Peers in same AS; no AS path prepend; next-hop not modified by default; requires full mesh or route reflector |
| BGP mandatory path attributes | RFC 4271 §5 | MUST | HIGH | ORIGIN (IGP/EGP/INCOMPLETE), AS_PATH (AS_SET, AS_SEQUENCE), NEXT_HOP — all three required in every UPDATE; missing = NOTIFICATION |
| Well-known discretionary attributes | RFC 4271 §5 | MUST | MEDIUM | LOCAL_PREF (iBGP only, default 100), ATOMIC_AGGREGATE; optional but must be understood and passed |
| Optional attributes (MED, COMMUNITY, AGGREGATOR) | RFC 4271, RFC 1997 | MUST | MEDIUM | MED (MULTI_EXIT_DISC): optional non-transitive; COMMUNITY: optional transitive; AGGREGATOR: optional transitive |
| 4-byte ASN support | RFC 6793 | MUST | LOW | AS4_PATH and AS4_AGGREGATOR attributes; AS_TRANS (23456) for backward compat; all modern networks use 32-bit ASNs |
| BGP path selection algorithm (9-step decision) | RFC 4271 §9.1 | MUST | HIGH | Order: weight (local) → LOCAL_PREF → locally-originated → shortest AS_PATH → lowest ORIGIN code → lowest MED → eBGP over iBGP → lowest IGP metric to NEXT_HOP → lowest Router ID; must be deterministic |
| Adj-RIB-In | RFC 4271 §3.2 | MUST | MEDIUM | Per-peer store of all received routes before inbound policy; required for correct re-advertisement decisions and soft reconfiguration |
| Loc-RIB | RFC 4271 §3.2 | MUST | MEDIUM | Best-path routes after decision process; this is the "active routing table" that feeds the FIB |
| Adj-RIB-Out | RFC 4271 §3.2 | MUST | MEDIUM | Per-peer store of routes to advertise after outbound policy; required for correct UPDATE generation; some implementations omit this to save memory (a pitfall) |
| FIB programming via Linux netlink | Linux netlink API | MUST | HIGH | Routes must be installed in Linux kernel routing table so packets are actually forwarded; uses RTM_NEWROUTE / RTM_DELROUTE via NETLINK_ROUTE socket; without this, the router learns routes but does not forward traffic |
| Default eBGP route policy (no implicit accept) | RFC 8212 | MUST | LOW | eBGP routes MUST NOT be redistributed without an explicit policy; FRR enforces RFC 8212 by default; a peer without inbound/outbound policy will reject all routes in modern FRR |
| Prefix list filtering (inbound + outbound) | Operational standard | MUST | MEDIUM | Match routes by IP prefix and prefix-length range (ge/le operators); apply per-peer, per-direction; essential for bogon filtering and customer route control |
| Route map (policy engine) | Operational standard | MUST | HIGH | Match conditions (prefix-list, AS path, community, MED) + set actions (local-pref, community, next-hop, MED); default deny at end of route-map; most expressive policy tool |
| Multiple simultaneous peers | RFC 4271 | MUST | MEDIUM | A router with one peer is useless for ISP topologies; each peer is an independent FSM; async I/O required |
| Configurable hold time / keepalive timers | RFC 4271 §4.2 | MUST | LOW | Operators tune per-peer; negotiated to smaller of two OPEN values; hold=0 means session never times out (valid); default: hold=90s, keepalive=30s |
| Logging / debug output | Operational requirement | MUST | LOW | Session state transitions, received/advertised routes, policy decisions; without this the implementation is a black box |

---

### Should Have — SHOULD Implement in v1

Features that enable meaningful ISP topology scenarios and are explicitly in PROJECT.md scope. Not strictly required for a basic peer session, but required for the stated v1 goal.

| Feature | RFC | Priority | Complexity | Notes |
|---------|-----|----------|------------|-------|
| Route reflector (RR) role | RFC 4456 | SHOULD | HIGH | Eliminates iBGP full mesh; RR reflects routes between clients; adds ORIGINATOR_ID (type 9) and CLUSTER_LIST (type 10) attributes; loop prevention via CLUSTER_LIST; PROJECT.md explicitly requires this |
| ORIGINATOR_ID attribute | RFC 4456 §4 | SHOULD | LOW | Optional non-transitive; 4 bytes = BGP ID of route originator; RR adds it on reflection; receiver drops route if ORIGINATOR_ID == own BGP ID |
| CLUSTER_LIST attribute | RFC 4456 §5 | SHOULD | LOW | Optional non-transitive; list of CLUSTER_IDs the route has traversed; RR prepends its CLUSTER_ID; receiver drops route if own CLUSTER_ID is in the list |
| Next-hop-self | RFC 4271, operational | SHOULD | LOW | iBGP peer sets NEXT_HOP to its own interface address when advertising eBGP-learned routes to iBGP peers; without this, iBGP peers cannot reach the eBGP-learned next-hop addresses |
| BGP communities (standard) | RFC 1997 | SHOULD | MEDIUM | 32-bit value = ASN:local-value; optional transitive; used in virtually every real ISP network for route tagging and traffic engineering; route maps must be able to match and set communities |
| NETCONF/YANG management interface | RFC 6241, RFC 7950 | SHOULD | HIGH | Programmatic configuration; PROJECT.md explicitly requires this; YANG data model defines schema; NETCONF provides transport (TCP, SSH); define YANG schema after BGP data structures stabilize |
| Containerlab virtual lab with FRR peers | Containerlab project | SHOULD | MEDIUM | End-to-end validation against real FRR peers in simulated ISP topology; PROJECT.md requires this; critical for proving protocol correctness beyond unit tests |
| Unit + integration test suite | Testing best practice | SHOULD | MEDIUM | Unit tests for path selection, attribute parsing, FSM transitions; integration tests via virtual lab; protocol correctness is the entire point of the project |

---

### Could Have — v1.x (After v1 Core Validated)

Features to add once the core BGP engine is solid and tested. Good learning extensions that build on the P1/P2 foundation.

| Feature | RFC | Priority | Complexity | Notes |
|---------|-----|----------|------------|-------|
| Large BGP communities | RFC 8092 | COULD | LOW | 96-bit (3x 32-bit) value; designed for 4-byte ASN era; small extension once standard communities work; increasingly the standard in modern networks |
| AS path access lists (regex) | Operational standard | COULD | MEDIUM | Filter/match routes based on AS path regular expression; more expressive than prefix lists; used at IXPs to filter transit vs. peer routes |
| TCP MD5 session authentication | RFC 2385 | COULD | LOW | MD5 signature over TCP pseudo-header; protects against spoofed TCP resets; all production peering sessions use this; easy to add via TCP_MD5SIG socket option on Linux |
| GTSM / TTL security | RFC 5082 | COULD | LOW | Set TTL=255 on outbound and require TTL >= 254 on inbound; protects against spoofed BGP packets not on the same subnet; one socket option change |
| Soft reconfiguration (inbound) | Operational standard | COULD | MEDIUM | Re-apply inbound policy without tearing down the session; requires storing pre-policy routes in Adj-RIB-In; trades memory for operational safety |
| BGP multipath / ECMP | RFC 4271 extension | COULD | MEDIUM | Install multiple equal-cost BGP routes to FIB; requires careful path selection extension; important in peering-heavy ISP contexts |
| Structured BGP event log (machine-readable) | Observability pattern | COULD | LOW | JSON/structured event stream: session state changes, UPDATE received, best path change; feeds external tools; foundational for future BMP |
| Extended BGP communities | RFC 4360 | COULD | HIGH | 64-bit communities; required for L3VPN and traffic engineering use cases; prerequisite if MPLS/VPN pursued in v2 |

---

### Anti-Features — Deliberately NOT Built in v1

| Feature | RFC | Why Avoid | Alternative |
|---------|-----|-----------|-------------|
| BGP Graceful Restart | RFC 4724 | Notoriously complex; has documented interoperability issues with multiple implementations; harmful in BFD-enabled scenarios; not needed for a learning project | Defer to v2+; implement BFD fast failover for sub-second convergence learning instead |
| RPKI / ROA validation | RFC 8210 (RTR) | Requires external RPKI cache infrastructure (RTR protocol); adds an external dependency that complicates the virtual lab setup significantly | Defer to v2 with its own research spike; document as a phase |
| BMP (BGP Monitoring Protocol) | RFC 7854 | Separate protocol with its own session management; collector side is a separate system; scope creep | Implement structured internal event log (COULD) instead; BMP in v2 |
| OSPF / IS-IS IGP | RFC 5340, RFC 1195 | Completely separate protocol family; massive scope expansion; PROJECT.md explicit deferral | Use static routes in virtual lab for IGP-like next-hop reachability; valid for learning BGP in isolation |
| IPv6 / Multiprotocol BGP | RFC 4760 | Adds AFI/SAFI abstraction throughout codebase from day one; doubles test surface; PROJECT.md explicit deferral | Build AFI/SAFI abstraction layer cleanly for future extension; focus IPv4 unicast first |
| BGP confederations | RFC 5065 | Alternative to route reflectors for iBGP scaling; rarely used in practice; more operationally complex; lower learning value | Route reflectors (RFC 4456) cover the same problem and are universally more common |
| CLI / vtysh-style interface | Operational convention | CLI parsing is complex, brittle, and not where the learning value is; adds scope without teaching routing | NETCONF/YANG is the right management plane; use config files for initial v1 |
| SNMP | RFC 1157 | Effectively deprecated for new implementations; enormous MIB complexity | Structured logging + NETCONF operational data is the modern approach |
| BGP flowspec | RFC 5575 | Different use case (DDoS mitigation); adds a new SAFI with complex encoding and significant security implications | Out of scope for v1; interesting for v3+ if project evolves |
| Hardware / ASIC acceleration | — | Out of scope by design; PROJECT.md explicitly excludes this | Software-only on Linux netlink is correct |

---

## RFC Reference Map

Quick reference: RFC to feature mapping for implementation.

| RFC | Title | Features Covered | Priority |
|-----|-------|-----------------|----------|
| RFC 4271 | A Border Gateway Protocol 4 (BGP-4) | FSM, all message types, RIB, path attributes, path selection, eBGP/iBGP | MUST |
| RFC 5492 | Capabilities Advertisement with BGP-4 | OPEN capabilities negotiation, 4-byte ASN announcement | MUST |
| RFC 6608 | Subcodes for BGP FSM Error | FSM error NOTIFICATION subcodes | MUST |
| RFC 6793 | BGP Support for Four-Octet AS Number Space | 4-byte ASN, AS4_PATH, AS4_AGGREGATOR, AS_TRANS | MUST |
| RFC 7606 | Revised Error Handling for BGP UPDATE Messages | Treat-as-withdraw for malformed attributes | MUST |
| RFC 8212 | Default EBGP Route Propagation Behavior | Require explicit policy for eBGP; FRR enforces this | MUST |
| RFC 4456 | BGP Route Reflection | Route reflector, ORIGINATOR_ID, CLUSTER_LIST | SHOULD |
| RFC 1997 | BGP Communities Attribute | Standard 32-bit communities | SHOULD |
| RFC 7950 | YANG 1.1 | YANG data modeling for NETCONF interface | SHOULD |
| RFC 6241 | Network Configuration Protocol (NETCONF) | NETCONF transport + operations | SHOULD |
| RFC 8092 | BGP Large Communities Attribute | 96-bit large communities | COULD |
| RFC 2385 | TCP MD5 for BGP | TCP MD5 session authentication | COULD |
| RFC 5082 | GTSM / TTL Security | TTL-based session protection | COULD |
| RFC 4360 | BGP Extended Communities | 64-bit communities; needed for L3VPN | COULD |
| RFC 4760 | Multiprotocol Extensions (MP-BGP) | IPv6, additional AFI/SAFI | v2+ |
| RFC 4724 | Graceful Restart Mechanism | Session restart without route withdrawal | DEFER |
| RFC 8210 | RTR Protocol (for RPKI) | RPKI route origin validation | DEFER |
| RFC 5880 | BFD (Bidirectional Forwarding Detection) | Sub-second failure detection | DEFER |
| RFC 7854 | BGP Monitoring Protocol (BMP) | Route monitoring, state machine | DEFER |

---

## Feature Dependencies

```
BGP FSM
    └── requires ──> TCP session management
    └── requires ──> OPEN / KEEPALIVE / NOTIFICATION message handling
    └── requires ──> Capabilities negotiation (RFC 5492)

UPDATE message parsing
    └── requires ──> BGP FSM (Established state)
    └── requires ──> Path attribute parsing (ORIGIN, AS_PATH, NEXT_HOP)
    └── enhances ──> RFC 7606 error handling (treat-as-withdraw vs. session reset)

Adj-RIB-In
    └── requires ──> UPDATE message parsing

Loc-RIB (best path selection)
    └── requires ──> Adj-RIB-In
    └── requires ──> BGP path selection algorithm (9-step)

Adj-RIB-Out
    └── requires ──> Loc-RIB
    └── requires ──> Route map (outbound policy application)

FIB programming (Linux netlink)
    └── requires ──> Loc-RIB (best paths to install)

eBGP peering
    └── requires ──> BGP FSM + full message handling
    └── requires ──> RFC 8212 compliance (explicit inbound/outbound policy)

iBGP peering
    └── requires ──> BGP FSM + full message handling
    └── enhances ──> next-hop-self (otherwise iBGP next-hops unreachable)

Route reflector (RFC 4456)
    └── requires ──> iBGP peering
    └── requires ──> ORIGINATOR_ID + CLUSTER_LIST attribute handling in UPDATE

Prefix list filtering
    └── requires ──> UPDATE message parsing (something to match against)

Route map (policy engine)
    └── requires ──> Prefix list filtering (route maps reference prefix lists)
    └── enhances ──> BGP communities (route maps set/match communities)

BGP communities (RFC 1997)
    └── requires ──> UPDATE message parsing (COMMUNITY is an optional attribute)
    └── requires ──> Route map (for matching and setting)

Large communities (RFC 8092)
    └── requires ──> BGP communities infrastructure (same design, different encoding)

NETCONF/YANG interface
    └── requires ──> Working BGP implementation (needs something to configure)
    └── requires ──> YANG data model (define schema before NETCONF server)
    └── note ──────> Define YANG schema after BGP data structures stabilize to avoid churn

BFD integration (v2)
    └── requires ──> eBGP/iBGP peering
    └── requires ──> FIB programming (fast route withdrawal on BFD failure)

Soft reconfiguration (inbound)
    └── requires ──> Adj-RIB-In (pre-policy storage needed)
    └── requires ──> Route map infrastructure

ECMP / multipath
    └── requires ──> Loc-RIB (need multiple paths in RIB to select from)
    └── requires ──> FIB programming (install multiple next-hops)
```

### Critical Dependency Notes

- **FIB programming requires Loc-RIB.** You can build a BGP speaker that learns routes but never forwards traffic without this step. FIB install is where "routing daemon" becomes "router."
- **RFC 8212 means you need basic filtering before eBGP sessions are useful.** FRR rejects all eBGP routes without an explicit inbound policy. A minimal prefix-list + route-map accepting customer prefixes is required to validate the session.
- **Route reflector requires working iBGP.** The RR is simply an iBGP speaker with modified advertisement rules — do not start route reflector work until basic iBGP is validated.
- **Route map requires prefix lists.** Route maps reference named prefix lists, AS path ACLs, and community lists as match conditions; the matching infrastructure must exist first.
- **NETCONF/YANG requires a stable data model.** Defining the YANG schema before the underlying BGP data structures stabilize leads to constant schema churn. Build BGP first, then wrap with NETCONF.

---

## MVP Definition

### v1 Launch Scope

Minimum viable for the goal: "BGP speaker that peers with FRR/BIRD and forwards traffic in a simulated ISP topology."

- [ ] BGP FSM (all 6 states, all 4 message types, RFC 4271 §8) — the protocol engine; nothing works without this
- [ ] Capabilities negotiation in OPEN (RFC 5492) — required to interop with FRR
- [ ] 4-byte ASN support (RFC 6793) — mandatory for all modern networks
- [ ] eBGP peering — primary external BGP use case; exchange routes with simulated ISP upstreams
- [ ] iBGP peering — internal topology; required for route reflector
- [ ] Route reflector (RFC 4456) — PROJECT.md requirement; teaches core iBGP scaling pattern
- [ ] Full 9-step path selection algorithm — the "brain" of BGP; wrong decisions otherwise
- [ ] Adj-RIB-In / Loc-RIB / Adj-RIB-Out — three RIB stages required for correct BGP operation
- [ ] Next-hop-self — without this iBGP peers cannot reach eBGP-learned next-hops
- [ ] Prefix list filtering (inbound + outbound) — required by RFC 8212 enforcement in FRR
- [ ] Route maps (match prefix, set local-pref / community / next-hop) — needed for real policy
- [ ] BGP communities (standard, RFC 1997) — used in virtually every real ISP policy
- [ ] FIB programming via Linux netlink — without this the router learns routes but does not forward traffic
- [ ] NETCONF/YANG management interface — PROJECT.md explicit requirement
- [ ] Containerlab virtual lab topology with FRR peers — end-to-end validation
- [ ] Unit + integration test suite — protocol correctness is the entire point of the project

### v1.x Scope (After Core Validated)

- [ ] Large BGP communities (RFC 8092) — small extension; increasingly standard
- [ ] AS path access lists — more expressive filtering; good learning exercise
- [ ] TCP MD5 authentication (RFC 2385) — production security hardening
- [ ] GTSM / TTL security (RFC 5082) — one socket option; important concept
- [ ] Soft reconfiguration (inbound) — important operational pattern
- [ ] BGP multipath / ECMP — load balancing; interesting once basic forwarding works
- [ ] Structured BGP event log (machine-readable) — observability foundation

### v2+ Scope

- [ ] BFD integration (RFC 5880) — separate protocol; high complexity; sub-second convergence
- [ ] IPv6 / multiprotocol BGP (RFC 4760) — significant architectural work; AFI/SAFI abstraction
- [ ] OSPF / IS-IS IGP — PROJECT.md explicit deferral
- [ ] MPLS / Segment Routing — PROJECT.md explicit deferral
- [ ] RPKI / ROA validation (RFC 8210) — external cache required; own research spike
- [ ] BMP (RFC 7854) — replace with structured log in v1
- [ ] BGP graceful restart (RFC 4724) — complex; interoperability issues; not needed for learning

---

## Feature Prioritization Matrix

| Feature | Learning Value | Implementation Cost | v1 Priority |
|---------|----------------|---------------------|-------------|
| BGP FSM (all states + messages) | HIGH | MEDIUM | P1 — MUST |
| eBGP peering | HIGH | MEDIUM | P1 — MUST |
| iBGP peering | HIGH | MEDIUM | P1 — MUST |
| Capabilities negotiation (RFC 5492) | MEDIUM | LOW | P1 — MUST |
| 4-byte ASN (RFC 6793) | MEDIUM | LOW | P1 — MUST |
| Route reflector (RFC 4456) | HIGH | HIGH | P1 — MUST |
| Path selection algorithm (9-step) | HIGH | HIGH | P1 — MUST |
| RIB (Adj-In / Loc / Adj-Out) | HIGH | MEDIUM | P1 — MUST |
| FIB / Linux netlink programming | HIGH | HIGH | P1 — MUST |
| RFC 8212 (explicit eBGP policy) | MEDIUM | LOW | P1 — MUST |
| RFC 7606 (treat-as-withdraw) | MEDIUM | MEDIUM | P1 — MUST |
| Prefix list filtering | HIGH | MEDIUM | P1 — MUST |
| Route maps | HIGH | HIGH | P1 — MUST |
| BGP communities (standard) | HIGH | MEDIUM | P1 — MUST |
| NETCONF/YANG interface | MEDIUM | HIGH | P1 — SHOULD |
| Next-hop-self | HIGH | LOW | P1 — MUST |
| Containerlab virtual lab | HIGH | MEDIUM | P1 — SHOULD |
| Large BGP communities | MEDIUM | LOW | P2 — COULD |
| AS path access lists | MEDIUM | MEDIUM | P2 — COULD |
| TCP MD5 auth (RFC 2385) | LOW | LOW | P2 — COULD |
| GTSM / TTL security | LOW | LOW | P2 — COULD |
| Soft reconfiguration | MEDIUM | MEDIUM | P2 — COULD |
| BGP multipath / ECMP | MEDIUM | MEDIUM | P2 — COULD |
| Structured event log | MEDIUM | LOW | P2 — COULD |
| BFD integration | HIGH | HIGH | P3 — v2+ |
| IPv6 / MP-BGP | HIGH | HIGH | P3 — v2+ |
| RPKI validation | MEDIUM | HIGH | P3 — v2+ |
| BGP graceful restart | LOW | HIGH | P3 — DEFER |

---

## Competitor Feature Analysis

Reference implementations that define what "complete" looks like for this domain.

| Feature | FRRouting (FRR) | BIRD 2/3 | RustyBGP | OpenRouter Goal |
|---------|-----------------|----------|----------|----------------|
| Language | C | C | Rust | Rust |
| BGP FSM | Full RFC 4271 | Full RFC 4271 | Basic | Full RFC 4271 |
| eBGP / iBGP | Both | Both | Both | Both (v1) |
| Route reflector | Yes (RFC 4456) | Yes | Via GoBGP API | Yes (v1) |
| Path selection | Full 9-step | Full | Partial | Full 9-step (v1) |
| RFC 7606 error handling | Yes | Yes | Unknown | Yes (v1) |
| RFC 8212 enforcement | Yes (default) | Yes | N/A | Yes (v1) |
| Prefix lists | Yes | Yes | Yes | Yes (v1) |
| Route maps | Full (match/set) | Filter language | Policy API | Yes (v1) |
| Communities | Standard + extended + large | Standard + extended + large | Standard | Standard v1; large v1.x |
| FIB (Linux kernel) | Zebra → netlink | Direct kernel table | Via system | Direct netlink (v1) |
| NETCONF/YANG | Yes (Northbound API) | No | No | Yes (v1) |
| BFD | Yes (integrated) | Yes | No | v2 |
| IPv6 / MP-BGP | Yes | Yes | Yes | v2 |
| RPKI | Yes (strict, RFC 9774) | Yes | Yes | v2 |
| BMP | Yes | No | Yes | v2 (structured log v1) |
| Graceful restart | Yes | Yes | No | Deliberately deferred |
| Performance (full table) | ~3-4s convergence | ~3-4s convergence | ~24s | Learning target, not perf |
| Management | vtysh CLI + NETCONF | Custom config language | gRPC | NETCONF/YANG (v1) |

**Key insight:** FRR and BIRD cover the full production feature set in C. RustyBGP (the closest Rust analog) implements "very basic" BGP and delegates management to a gRPC API compatible with GoBGP. There is a clear gap for a well-documented, RFC-correct Rust BGP implementation with NETCONF/YANG management. RustyBGP does NOT implement route reflector, full path selection, or NETCONF — all three are v1 requirements for OpenRouter.

---

## FRR-Specific Interoperability Requirements

FRR is the primary test peer for this project. Key behaviors to match:

1. **RFC 8212 enforcement (default on).** FRR will not accept or advertise eBGP routes without explicit inbound/outbound policy. OpenRouter must implement at minimum a permit-all prefix list or valid route maps before eBGP is useful in tests.

2. **4-byte ASN required.** FRR always advertises 4-byte ASN capability. OpenRouter must support RFC 6793 or FRR will use the AS_TRANS (23456) fallback, which will confuse the path selection tests.

3. **Hold timer negotiation.** FRR negotiates to the minimum of both peers' hold times. If OpenRouter advertises hold=0, FRR also goes to hold=0 (no keepalives). Ensure timer negotiation is correct before testing with FRR.

4. **NOTIFICATION message subcodes.** FRR sends and validates RFC 6608 FSM subcodes. Incorrect subcodes will appear in FRR logs and may confuse debugging.

5. **Next-hop reachability check.** FRR will not install a BGP route if the NEXT_HOP is not reachable via a connected or static route. In Containerlab labs, ensure FRR nodes have routes to OpenRouter's interfaces.

6. **Capabilities downgrade.** FRR gracefully handles peers with fewer capabilities by downgrading. If OpenRouter doesn't advertise multiprotocol capabilities for IPv4 unicast, FRR will still establish the session with IPv4 only.

---

## Sources

- RFC 4271 — BGP-4: https://www.rfc-editor.org/rfc/rfc4271
- RFC 5492 — Capabilities Advertisement: https://www.rfc-editor.org/rfc/rfc5492.html
- RFC 6608 — FSM Error Subcodes: https://datatracker.ietf.org/doc/html/rfc6608
- RFC 6793 — 4-byte AS numbers: https://datatracker.ietf.org/doc/html/rfc6793
- RFC 7606 — Revised UPDATE Error Handling: https://www.rfc-editor.org/rfc/rfc7606
- RFC 8212 — Default EBGP Route Propagation: https://datatracker.ietf.org/doc/html/rfc8212
- RFC 4456 — BGP Route Reflection: https://www.rfc-editor.org/rfc/rfc4456.html
- RFC 1997 — BGP Communities: https://www.rfc-editor.org/rfc/rfc1997
- RFC 8092 — BGP Large Communities: https://www.rfc-editor.org/rfc/rfc8092.html
- RFC 4360 — BGP Extended Communities: https://datatracker.ietf.org/doc/html/rfc4360.html
- RFC 2385 — TCP MD5 for BGP: https://www.rfc-editor.org/rfc/rfc2385
- RFC 5082 — GTSM / TTL Security: https://datatracker.ietf.org/doc/html/rfc5082
- RFC 7950 — YANG 1.1: https://datatracker.ietf.org/doc/html/rfc7950
- RFC 6241 — NETCONF: https://datatracker.ietf.org/doc/html/rfc6241
- RFC 4724 — BGP Graceful Restart: https://datatracker.ietf.org/doc/html/rfc4724
- RFC 4760 — Multiprotocol Extensions (MP-BGP): https://datatracker.ietf.org/doc/html/rfc4760
- FRRouting documentation (BGP): https://docs.frrouting.org/en/latest/bgp.html
- RIPE Labs — RFC 8212 heads-up: https://labs.ripe.net/author/job_snijders/heads-up-rfc-8212-on-default-ebgp-route-handling-behaviour/
- 2025 Guide to Open-Source Routing Daemons: https://bizety.com/2025/10/09/2025-guide-to-open-source-routing-daemons-frr-bird-and-exabgp/
- Comparing Open Source BGP Stacks: https://elegantnetwork.github.io/posts/comparing-open-source-bgp-stacks/
- BGP path selection explained: https://networklessons.com/bgp/bgp-attributes-and-path-selection
- FRR BGP RIB and FIB: https://blog.ipspace.net/2024/03/frr-rib-fib/
- BGP Graceful Restart Considered Harmful: https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/
- Containerlab BGP lab examples: https://containerlab.dev/lab-examples/peering-lab/
- BGP Labs (bgplabs.net): https://bgplabs.net/

---

*Feature research for: Software BGP Router (Rust, ISP-grade, learning-focused)*
*Researched: 2026-03-19*
