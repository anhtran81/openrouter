# Feature Research

**Domain:** BGP Security & Path Diversity — RPKI/ROV, Add-Path, BGP Roles/OTC, GTSM, Shutdown Communication (v2.3)
**Researched:** 2026-03-23
**Confidence:** HIGH — all five features grounded in official RFCs, verified against FRR/Juniper deployment notes and APNIC/MANRS operational guidance

---

## Context: v2.3 Scope Only

v2.2 shipped BFD, CLI, and config persistence. This file covers ONLY what is new in v2.3.

**Do not re-implement:**

| Feature | Status |
|---------|--------|
| BGP FSM, RIB, policy engine, decision process | DONE |
| NOTIFICATION Cease encoder (subcodes 1–9) | DONE |
| Per-session capability tracking | DONE |
| TCP listener / socket2 infrastructure | DONE |
| Unknown optional-transitive attribute forwarding | DONE |
| MP-BGP per-AFI/SAFI RIBs (IPv4 + IPv6) | DONE |
| BFD, CLI, config persistence | DONE |

---

## Feature Landscape

### Table Stakes (Users Expect These)

In the context of a production-adjacent BGP implementation, all five v2.3 features are table stakes. A router without RPKI ROV is considered negligent by current ISP/MANRS standards. GTSM and Shutdown Communication are trivially expected by any operator peering with FRR/BIRD. Route leak prevention via BGP Roles is now required by major IXPs.

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| RPKI/ROV — validation state (Valid/Invalid/NotFound) | MANRS requirement; all production BGP implementations support origin validation; absent = considered insecure by modern ISP standards | HIGH | Requires async RTR client + VRP table + decision-process integration. Three states defined in RFC 6811: Valid (ROA matches), Invalid (covered by ROA but wrong origin AS), NotFound (no ROA covers it) |
| RTR client (RFC 8210) | Needed to fetch VRP (Validated ROA Payload) data from external RPKI cache (Routinator, Cloudflare, etc.) | HIGH | TCP connection to cache; Reset Query on startup → Cache Response → IPv4/IPv6 Prefix PDUs → End-of-Data. Serial Query for incremental updates. Serial number tracks sync state. IPv4 and IPv6 prefix PDUs carry (prefix, max-len, origin-AS, flags) tuples |
| BGP Add-Path (RFC 7911) | Expected for iBGP RR deployments to prevent path hiding; FRR, BIRD, Junos, and Cisco all support it; absent = suboptimal convergence in RR topologies | MEDIUM | Capability code 69, per-AFI/SAFI send/receive field (1=receive, 2=send, 3=both). 4-byte Path Identifier prepended to NLRI. Path ID assignment is per-peer. Best path SHOULD always be included in advertised set |
| BGP Roles / OTC attribute (RFC 9234) | Route leak prevention; increasingly mandated at major IXPs (AMS-IX, LINX, MSK-IX, France-IX already enforce it). Junos 25.2R1, FRR, BIRD all support it | MEDIUM | BGP Role Capability (code 9, 1 octet). Role values: 0=Provider, 1=RS, 2=RS-Client, 3=Customer, 4=Peer. OTC attribute (type 35, transitive). Set on egress to Customer/Peer/RS-Client. Checked on ingress. Role Mismatch triggers NOTIFICATION error code 2, subcode 11 |
| GTSM TTL Security (RFC 5082) | Single-call protection against off-path CPU exhaustion attacks; on every eBGP hardening checklist; enabled by default on most carrier-grade routers | LOW | Set IP_TTL=255 on outbound TCP. Set IP_MINTTL=255 via `setsockopt` on receive socket (Linux 2.6.34+ / IPv6: IPV6_MINHOPCOUNT on 2.6.35+). Silently drop sub-255 inbound packets. Per-peer opt-in config flag |
| Shutdown Communication (RFC 9003, obsoletes RFC 8203) | Operators expect a human-readable reason when a BGP peer shuts down; universally supported in FRR/BIRD/Junos/Cisco; absence means operators see silent NOTIFICATION with no context | LOW | Cease NOTIFICATION subcodes 2 (Administrative Shutdown) and 4 (Administrative Reset) only. 8-bit length field, 0–255 octets (RFC 9003 raised limit from RFC 8203's 128). UTF-8 encoded string. Log malformed on receive. RFC 9003 is the current standard |

### Differentiators (Operationally Valuable, Demonstrate Deeper Protocol Mastery)

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| RPKI "invalid = reject" policy | Most implementations default to "prefer valid, tolerate invalid." Actively rejecting invalids is the correct posture per RIPE-800 and MANRS | LOW (policy hook only) | Implement as configurable per-peer policy action: accept/prefer-valid/reject-invalid. Hooks into existing policy engine and decision process |
| RTR cache reconnection with VRP retention | Production RTR clients must survive cache restarts without losing VRP table — losing VRP data on reconnect would thrash route validation states | MEDIUM | Keep last known VRP table in memory during reconnect window. Exponential backoff on TCP failure. Mark table as "stale" not "empty" |
| RFC 9003 full length (255 octets) not just RFC 8203 (128) | Operators using CJK/Cyrillic scripts hit the 128-byte limit; RFC 9003 example: "Planned work" = 65 bytes in English, 139 bytes in Russian | LOW (increment over RFC 8203) | Implement RFC 9003 from the start. Remain backward-compatible: messages ≤128 bytes work transparently with RFC 8203 peers; longer messages cause that peer to log an error (acceptable) |
| Add-Path per-AFI/SAFI independence | Capability is negotiated per (AFI, SAFI) tuple; must work independently for IPv4 Unicast and IPv6 Unicast to support mixed-stack RR deployments | MEDIUM | Separate path ID namespaces per (AFI, SAFI, peer). Extend existing per-AFI/SAFI NLRI encoding path |
| BGP Roles opportunistic mode (not strict) | RFC 9234 allows operation even if only one side advertises Role capability; strict mode breaks peers not supporting RFC 9234 | LOW (design decision) | Default: proceed if peer doesn't advertise Role capability (opportunistic). Strict mode as per-peer opt-in config. Matches FRR and Junos defaults |

### Anti-Features (Do Not Build in v2.3)

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|-----------------|-------------|
| RPKI inline validation (no external cache) | Avoid external cache dependency | Full RPKI relying party requires fetching/parsing/validating X.509 certificates, CRLs, manifests, and ROAs from IANA/RIR repositories; weeks of work orthogonal to BGP; security-critical correctness burden | RTR client to external validator (Routinator, OctoRPKI, Cloudflare) — the universal industry pattern |
| BGPsec path validation (RFC 8205) | "While doing RPKI, add per-hop signatures too" | Requires per-hop RPKI Router Key infrastructure; near-zero real-world deployment; massively complex ASN.1/X.509 crypto per UPDATE; well beyond v2.3 scope | RPKI origin validation (RFC 6811) covers 95%+ of real-world route hijack/leak detection benefit |
| Add-Path with ECMP FIB programming | "If I can see multiple paths, use them all locally" | ECMP FIB programming is a separate unimplemented feature; conflates advertisement diversity (Add-Path's purpose) with local forwarding diversity; scope explosion | Add-Path as advertisement extension only. ECMP FIB is a separate future feature |
| BGP Roles strict mode as default | "Force role verification on all peers" | Breaking change for any peer not advertising Role capability; RFC 9234 explicitly allows asymmetric operation | Opportunistic mode default; strict mode as per-peer opt-in config option |
| RTR over SSH/TLS transport | "Secure the RPKI cache connection" | SSH subsystem adds significant setup complexity; TLS cert management adds operational overhead; plaintext TCP to localhost/trusted validator is the universal deployment pattern | TCP to local or private-network cache. TLS deferred to future milestone |
| Graceful RPKI cache failover with multiple caches | "What if the cache goes down?" | Multi-cache failover requires priority ordering, health tracking, and synchronization across VRP tables; adds significant RTR client complexity beyond v2.3 scope | Single cache connection with stale-table retention during reconnect. Multi-cache is v3+ |

---

## Feature Dependencies

```
[RPKI/ROV: decision-process validation state assignment]
    └──requires──> [VRP table: in-memory (prefix, max-len, origin-AS) store]
                       └──requires──> [RTR client actor: TCP connection + PDU codec]
                                          └──requires──> [Tokio async runtime] (already present)

[Add-Path: NLRI with prepended 4-byte path ID]
    └──requires──> [Capability 69 negotiation in OPEN per-AFI/SAFI]
    └──requires──> [Per-peer path ID allocator (counter per (peer, AFI, SAFI))]
    └──requires──> [NLRI encoder/decoder that conditionally prepends path ID]

[BGP Roles / OTC attribute]
    └──requires──> [BGP Role Capability (code 9) in OPEN encoder/decoder]
    └──requires──> [OTC attribute encode/decode (type code 35, 4-byte AS value)]
    └──requires──> [Ingress hook in UPDATE processing: check OTC on receive]
    └──requires──> [Egress hook in Adj-RIB-Out: set OTC before advertising downstream]

[GTSM]
    └──requires──> [Per-peer config flag: ttl-security]
    └──uses──>     [Existing TCP listener infrastructure (socket2 crate)] (already present)

[Shutdown Communication]
    └──requires──> [Existing NOTIFICATION Cease encoder] (already present)
    └──enhances──> [Cease subcodes 2 and 4 only]
```

### Dependency Notes

- **RTR client must be an independent async Tokio task.** VRP data arrives asynchronously on a separate TCP connection from the RPKI cache. Communicate to the decision process via `Arc<RwLock<VrpTable>>` so route validation reads are non-blocking.
- **RPKI ROV must not hard-drop routes without explicit policy.** RFC 6811 §5 states: "Implementations MUST NOT exclude a route from the Adj-RIB-In or from consideration in the decision process as a side effect of its validation state, unless explicitly configured to do so." Default behavior: NotFound and Invalid routes remain in Adj-RIB-In; policy can filter them.
- **Add-Path requires extending per-session capability tracking (v1.1 infrastructure).** The existing `PeerCapabilities` struct needs an `add_path: HashMap<(Afi, Safi), AddPathMode>` field. No new capability negotiation infrastructure needed.
- **OTC attribute (type 35) is handled transparently by peers without RFC 9234 support.** The existing unknown optional-transitive attribute forwarding (v1.1) passes OTC through correctly for non-RFC 9234 speakers. We need explicit encode/check logic only when we implement the Role capability.
- **GTSM reuses socket2 infrastructure from v2.0 TCP-MD5.** The `socket2` crate already sets socket options on the BGP TCP listener. GTSM adds `setsockopt(IP_MINTTL, 255)` and `setsockopt(IP_TTL, 255)` on the same socket objects.
- **Shutdown Communication is purely additive.** When sending Cease subcode 2 or 4, optionally append the 1-byte length + UTF-8 string. On receive, parse and log. No new codec infrastructure required.

---

## MVP Definition

### Launch With (v2.3)

All five features are committed per PROJECT.md. This is not an optional list — it is the full v2.3 scope.

- [ ] **RTR client** — TCP connection to external RPKI cache; Reset Query on startup; parse IPv4/IPv6 Prefix PDUs and End-of-Data; build in-memory VRP table; Serial Query for incremental updates; reconnect with stale-table retention on TCP failure
- [ ] **RPKI/ROV** — Assign Valid/Invalid/NotFound state to each prefix in Adj-RIB-In using VRP table lookup; expose state in decision process (configurable: prefer-valid, reject-invalid); re-validate on VRP table change
- [ ] **Add-Path** — Capability 69 negotiation per-AFI/SAFI with send/receive field; 4-byte path ID prepended to NLRI on send when peer supports receive; parse path-ID-prefixed NLRI on receive when we support receive; path ID allocator per (peer, AFI, SAFI); always include best path in advertised set
- [ ] **BGP Roles / OTC** — Capability code 9 with 1-byte role value in OPEN; OTC attribute (type 35) set on egress to Customer/Peer/RS-Client when not already present; OTC checked on ingress per RFC 9234 §4.2; Role Mismatch NOTIFICATION (error 2, subcode 11) on capability conflict; opportunistic mode default
- [ ] **GTSM** — Per-peer `ttl-security` config flag; set `IP_TTL=255` on outbound TCP; set `IP_MINTTL=255` socket option on receive; silently drop sub-255 inbound packets; IPv6 via `IPV6_MINHOPCOUNT`
- [ ] **Shutdown Communication** — RFC 9003 wire format: 8-bit length (0–255 octets), UTF-8 string; append to Cease subcode 2 and 4 on send when a reason string is configured; parse on receive and log; log malformed/invalid UTF-8 in hex

### Recommended Phase Ordering Within v2.3

Order by risk and external dependency (lowest-risk first, validate infrastructure before adding complexity):

1. **GTSM** — One socket option call + config flag. Zero new data structures. No external dependency.
2. **Shutdown Communication** — Additive bytes to existing NOTIFICATION encoder. No new infrastructure. Zero risk.
3. **BGP Roles / OTC** — New capability + new attribute type + ingress/egress hooks. Moderate scope. No external dependency.
4. **Add-Path** — Capability negotiation + NLRI codec change + path ID allocator. Touches UPDATE encoding/decoding path. Needs comprehensive test coverage including FRR interop.
5. **RPKI/ROV** — New async actor (RTR client) + VRP table + decision-process integration. Most complex; requires running external RPKI cache in Containerlab topology.

### Defer to v2.4+

- BGPsec (RFC 8205) — per-hop path validation with X.509 signatures
- RTR over TLS — transport security for RPKI cache connection
- Multi-cache RTR failover
- ECMP multipath FIB integration with Add-Path paths
- RPKI inline relying party (no external cache dependency)
- BFD multihop (RFC 5883) — different UDP port, requires multihop BGP topology

---

## Feature Prioritization Matrix

| Feature | Protocol Value | Implementation Cost | v2.3 Priority |
|---------|----------------|---------------------|---------------|
| GTSM | HIGH — eBGP session hardening | LOW — 1 socket option + config flag | P1 |
| Shutdown Communication (RFC 9003) | HIGH — operator UX, universal expectation | LOW — additive bytes to existing encoder | P1 |
| BGP Roles / OTC | HIGH — route leak prevention, IXP mandate | MEDIUM — new cap + attr + ingress/egress hooks | P1 |
| Add-Path | HIGH — path diversity for RR topologies | MEDIUM — NLRI codec + path ID allocator | P1 |
| RTR client + RPKI/ROV | VERY HIGH — origin security, MANRS compliance | HIGH — async actor + VRP table + decision-process | P1 |

All five are P1 per PROJECT.md scope. The matrix informs **phase ordering within the milestone**, not inclusion/exclusion.

---

## Protocol Behavior Reference

### RPKI/ROV (RFC 6811 + RFC 8210)

**Validation states:**
- **Valid**: At least one VRP matches (prefix covered, prefix length ≤ VRP max-length, origin AS matches VRP origin AS)
- **Invalid**: At least one VRP covers the prefix (prefix address + length match) but no VRP's origin AS matches the route's origin AS
- **NotFound**: No VRP covers the route prefix at all

**ROA/VRP matching rule** (all three conditions must hold):
1. VRP prefix length ≤ route prefix length (VRP is an exact match or less specific)
2. VRP prefix address bits match the route prefix for the VRP prefix length
3. Route prefix length ≤ VRP max-length
4. Route origin AS = VRP origin AS

**RTR session flow:**
1. TCP connect to cache
2. Send Reset Query (version=1, session-id=0)
3. Receive Cache Response → IPv4 Prefix PDUs → IPv6 Prefix PDUs → End-of-Data (contains serial number)
4. Store serial number; periodically send Serial Query (serial=last-seen) for incremental updates
5. Receive announcements (flag=1) and withdrawals (flag=0) since last serial
6. On TCP failure: retain current VRP table as stale; reconnect with backoff; re-issue Reset Query

**Decision process integration:**
- NotFound: neutral (no ROA exists — route proceeds normally)
- Valid: prefer over NotFound via LOCAL_PREF adjustment or dedicated weight
- Invalid: configurable — default accept with lower preference; strict mode rejects

### BGP Add-Path (RFC 7911)

**Capability code 69.** Each capability instance is a tuple: `(AFI, SAFI, Send/Receive)`. Send/Receive: 1=receive-only, 2=send-only, 3=both.

**NLRI encoding with path ID:**
```
+--------------------------------+
| Path Identifier (4 octets)     |
+--------------------------------+
| Length (1 octet)               |
+--------------------------------+
| Prefix (variable)              |
+--------------------------------+
```

**Path ID rules:**
- Must uniquely identify a path per (prefix, peer) pair
- Generated fresh per peer — do not re-use upstream path IDs
- Best path SHOULD always be included in the advertised set (RFC 7911 §4)
- On withdrawal: if Path Identifier is unknown, silently ignore

**Interaction with decision process:** The decision process selects the best path normally. Add-Path advertises additional paths beyond the best. The path ID is purely a disambiguation key — it carries no routing semantics.

### BGP Roles / OTC (RFC 9234)

**Role values (Capability code 9, 1-octet payload):**

| Value | Role | May advertise to | May receive from |
|-------|------|------------------|------------------|
| 0 | Provider | Customer only (after OTC set) | Customer, Peer, RS-Client |
| 1 | Route Server | RS-Client only | RS-Client |
| 2 | RS-Client | Route Server | Route Server |
| 3 | Customer | Provider, Peer, RS-Client | Provider |
| 4 | Peer (lateral) | Customer only (after OTC set) | Customer, Peer |

**OTC attribute (type code 35, 4-byte AS value):**

Egress rules (when to set OTC):
- Advertising to a Customer, Peer, or RS-Client: if OTC not present, add OTC with local AS number
- If OTC already present and local role is Provider/Peer/RS: do NOT send (this would be a route leak)

Ingress rules (when OTC indicates a leak):
- Received from Customer or RS-Client: if OTC present → leak detected, mark route ineligible
- Received from Peer: if OTC present and OTC value ≠ peer's AS → leak, mark ineligible
- Received from Provider, Peer, or RS without OTC: add OTC with remote AS number (fill in for propagation tracking)

**Role Mismatch NOTIFICATION:** Error code 2 (OPEN Message Error), subcode 11. Sent when both peers advertise Role capability but with incompatible pairs. Valid pairs: Provider-Customer, RS-RS-Client, Peer-Peer. Any other combination is a mismatch.

### GTSM (RFC 5082)

**Outbound:** `setsockopt(TCP_SOCKET, IPPROTO_IP, IP_TTL, 255)` — all packets sent with TTL=255.

**Inbound:** `setsockopt(TCP_SOCKET, IPPROTO_IP, IP_MINTTL, 255)` — kernel silently drops any arriving TCP segment with TTL < 255.

For IPv6: `setsockopt(TCP_SOCKET, IPPROTO_IPV6, IPV6_MINHOPCOUNT, 255)` — available on Linux 2.6.35+.

**Why it works:** For directly connected eBGP peers (one hop), a genuine packet arrives with TTL=255 exactly. An off-path attacker's packet traverses at least one router, reducing TTL to ≤254. The kernel drops it before BGP ever processes it.

**What it does NOT protect:** Multi-hop eBGP sessions, iBGP (TTL varies with topology), insider/on-wire spoofing.

### Shutdown Communication (RFC 9003)

**Wire format** (appended to Cease NOTIFICATION data):
```
+------------------+
| Length (1 octet) |  0–255 inclusive
+------------------+
| Shutdown Comm.   |  UTF-8 string, Length octets
| (variable)       |
+------------------+
```

**Applies to:** Cease subcode 2 (Administrative Shutdown) and subcode 4 (Administrative Reset) only.

**Encode:** When a per-peer shutdown reason string is configured and subcode is 2 or 4, append length + UTF-8 bytes after the standard Cease NOTIFICATION header.

**Decode:** Read 1-byte length. If 0, no string. If > 0, read that many bytes, validate UTF-8 (log in hex if invalid). Log the message for operator visibility. Do not crash on malformed input.

**Backward compat with RFC 8203:** Messages ≤128 bytes are transparent to RFC 8203 implementations. Messages 129–255 bytes cause RFC 8203 peers to log an error — acceptable behavior, not a session problem.

---

## Interaction with Existing Features

| Existing Feature | New Feature | Interaction |
|------------------|-------------|-------------|
| Decision process (9-step, v1.0) | RPKI/ROV | Validation state (Valid/Invalid/NotFound) feeds into step 1 weighting or pre-step filtering. Must not hard-drop without explicit policy per RFC 6811 §5 |
| Per-session capability tracking (v1.1) | Add-Path, BGP Roles | Extend `PeerCapabilities` struct: add `add_path: HashMap<(Afi, Safi), AddPathMode>` and `bgp_role: Option<BgpRole>` |
| Unknown optional-transitive forwarding (v1.1) | OTC attribute | Peers without RFC 9234 forward OTC (type 35) transparently via existing unknown-attr logic. We need explicit encode/check only when implementing the role |
| NOTIFICATION Cease encoder (v1.0+) | Shutdown Communication | Additive: when sending Cease subcode 2 or 4 with a configured reason string, append 1-byte length + UTF-8 bytes to existing NOTIFICATION data field |
| TCP listener / socket2 (v2.0 TCP-MD5) | GTSM | Reuse socket2 infrastructure; add `IP_MINTTL=255` and `IP_TTL=255` socket options. Both features coexist on same TCP socket |
| MP-BGP per-AFI/SAFI RIBs (v2.1) | Add-Path, RPKI/ROV | Add-Path path IDs are namespaced per (AFI, SAFI, peer). VRP table covers both IPv4 and IPv6 prefixes (separate PDU types in RTR) |
| Policy engine (prefix lists, route maps, communities) | RPKI/ROV | Validation state should be matchable in route maps (match rpki valid/invalid/notfound → set local-pref / reject) |
| BFD fast failure (v2.2) | GTSM | Independent mechanisms at different layers. GTSM operates at IP TTL before TCP; BFD operates at UDP keepalive level. No interaction |

---

## RFC Reference Table

| Feature | Primary RFC | Key Points |
|---------|-------------|------------|
| RPKI Origin Validation | RFC 6811 | Three states: Valid/Invalid/NotFound; ROA matching 4-condition rule; must not hard-drop without policy |
| RTR Protocol | RFC 8210 (v1, obsoletes RFC 6810) | Reset/Serial Query; IPv4/IPv6 Prefix PDUs; End-of-Data with serial; incremental updates via serial diff |
| Add-Path | RFC 7911 | Capability 69; per-AFI/SAFI send/receive; 4-byte path ID prepended to NLRI; best path always included |
| BGP Roles / OTC | RFC 9234 | Capability code 9; OTC type 35; Provider/RS/RS-Client/Customer/Peer roles; Role Mismatch error 2/subcode 11 |
| GTSM | RFC 5082 (obsoletes RFC 3682) | TTL=255 send; IP_MINTTL=255 receive; silently drop sub-255; eBGP single-hop only |
| Shutdown Communication | RFC 9003 (obsoletes RFC 8203) | Max 255 octets (vs 128 in RFC 8203); 8-bit length; UTF-8; Cease subcodes 2 and 4 only |

---

## Sources

- [RFC 6811 — BGP Prefix Origin Validation](https://www.rfc-editor.org/rfc/rfc6811.html)
- [RFC 8210 — RPKI to Router Protocol, Version 1](https://datatracker.ietf.org/doc/html/rfc8210)
- [RFC 7911 — Advertisement of Multiple Paths in BGP](https://www.rfc-editor.org/rfc/rfc7911.html)
- [RFC 9234 — Route Leak Prevention and Detection Using Roles in UPDATE and OPEN Messages](https://datatracker.ietf.org/doc/html/rfc9234)
- [RFC 5082 — The Generalized TTL Security Mechanism (GTSM)](https://www.rfc-editor.org/rfc/rfc5082)
- [RFC 9003 — Extended BGP Administrative Shutdown Communication](https://datatracker.ietf.org/doc/html/rfc9003)
- [RFC 8203 — BGP Administrative Shutdown Communication](https://www.rfc-editor.org/rfc/rfc8203) (reference for backward compat context)
- [Cloudflare blog: RPKI and the RTR protocol](https://blog.cloudflare.com/rpki-and-the-rtr-protocol/)
- [APNIC Blog: RFC 9234 observed in the wild (May 2023)](https://blog.apnic.net/2023/05/16/rfc-9234-observed-in-the-wild/)
- [MANRS: Preventing and Detecting BGP Route Leaks With RFC 9234](https://manrs.org/2023/01/preventing-and-detecting-bgp-route-leaks-with-the-help-of-rfc-9234/)
- [APNIC Blog: BGP route leak prevention and detection with RFC 9234](https://blog.apnic.net/2023/05/10/bgp-route-leak-prevention-and-detection-with-the-help-of-rfc-9234/)
- [ipSpace: Optimal BGP Path Selection with BGP Additional Paths](https://blog.ipspace.net/2021/12/bgp-multipath-addpath/)
- [NLnet Labs Routinator RTR Service documentation](https://routinator.docs.nlnetlabs.nl/en/stable/rtr-service.html)
- [Noction: Advertising Multiple Paths in BGP (BGP-Addpath)](https://www.noction.com/blog/bgp-addpath-multipath)
- [ipSpace: Advantages of Using GTSM with eBGP](https://blog.ipspace.net/2023/03/advantages-bgp-gtsm/)
- [Linux LWN: IP_MINTTL socket option added in 2.6.34](https://lwn.net/Articles/379070/)

---
*Feature research for: OpenRouter v2.3 BGP Security & Path Diversity*
*Researched: 2026-03-23*
