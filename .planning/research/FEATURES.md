# Feature Research

**Domain:** BGP production readiness — v1.1 additions to existing BGP-4 implementation
**Researched:** 2026-03-20
**Confidence:** HIGH (RFC-backed for protocol features; MEDIUM for operational recommendations from community sources)

---

## Context: v1.0 Baseline (Do Not Re-Implement)

The following are already complete. This document covers only what is needed for v1.1.

| Feature | Status |
|---------|--------|
| BGP-4 FSM (RFC 4271) | DONE |
| UPDATE parsing with RFC 7606 error handling | DONE |
| Adj-RIB-In / Loc-RIB / Adj-RIB-Out RIB pipeline | DONE |
| 9-step decision process | DONE |
| Policy engine (prefix lists, route maps, RFC 8212) | DONE |
| FIB sync via Linux Netlink | DONE |
| eBGP (AS_PATH prepend, NEXT_HOP rewrite) | DONE |
| iBGP (LOCAL_PREF, next-hop-self, split horizon) | DONE |
| Route Reflector (RFC 4456) | DONE |
| gRPC management (GetOperationalState, ApplyConfig, soft-reconfig) | DONE |
| Containerlab integration lab | DONE |
| Path attributes: ORIGIN, AS_PATH, NEXT_HOP, LOCAL_PREF, MED, COMMUNITY, AGGREGATOR (parsed), ORIGINATOR_ID, CLUSTER_LIST | DONE |
| Capabilities: 4-byte ASN (RFC 6793) advertised + parsed; Route Refresh (RFC 2918) advertised + parsed | DONE — capability bits set, but ROUTE-REFRESH message not acted upon |

**Known gaps identified from code review:**
- `capabilities.rs`: RouteRefresh capability is advertised and parsed but the ROUTE-REFRESH message type (type=5) has no handler in `messages.rs`
- `attributes.rs`: `AtomicAggregate` variant exists in `PathAttribute` enum; not encoded in Adj-RIB-Out yet
- `attributes.rs`: `Aggregator` is parsed but not re-encoded on UPDATE output
- No type codes for Extended Communities (16) or Large Communities (32) in `attr_type` module
- No AS4_PATH (type=17) or AS4_AGGREGATOR (type=18) decoding
- No MRAI (MinRouteAdvertisementInterval) logic in Adj-RIB-Out flush

---

## Feature Landscape

### Table Stakes (Interop-Breaking if Missing)

Features that production BGP peers (FRR, BIRD) expect. Missing these causes session failure, route divergence, or silent attribute loss observable in Containerlab tests.

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| **Route Refresh message handler (RFC 2918)** | FRR sends ROUTE-REFRESH after `clear bgp soft in`; if the message is read from the TCP stream but ignored, the peer's RIB diverges silently. FRR and BIRD both send it by default after inbound policy changes | MEDIUM | Capability already negotiated. Gap: parse BGP message type=5 (ROUTE-REFRESH), extract AFI/SAFI, respond by re-advertising the full Adj-RIB-Out for that peer. BoRR/EoRR markers (RFC 7313) are additive. |
| **ATOMIC_AGGREGATE encode on re-advertisement** | Well-known discretionary (RFC 4271 §5.1.6); any speaker advertising an aggregate route may set it. A receiver MUST propagate it. Dropping it is an RFC violation FRR will notice on route inspection | LOW | `PathAttribute::AtomicAggregate` variant already exists. Gap: Adj-RIB-Out UPDATE encoder must emit it as a zero-length attribute (flags=0x40, type=6, length=0). |
| **AGGREGATOR full encode on re-advertisement** | Optional transitive (RFC 4271 §5.1.7); peers that aggregate routes include it. A router that receives it must pass it through on UPDATE output | LOW | Parsing is complete. Gap: Adj-RIB-Out encoder must emit `Aggregator { asn, addr }` as 6 bytes (2-byte ASN + 4-byte addr when peer is 2-byte; 4-byte ASN + 4-byte addr when both peers support 4-byte ASN per RFC 6793). |
| **Extended Communities parse and pass-through (RFC 4360 type=16)** | Ubiquitous in production: used for route policy tagging, traffic engineering, VPN signaling. FRR and BIRD set ext-comms on many routes by default. A peer that drops them corrupts route policy in any multi-router topology | MEDIUM | Type code 16, optional transitive, 8-byte value per community. Minimum viable: store as `Unknown` attr (the `Unknown { flags, type_code, value }` path already handles this if the flag bits are correct). Full support: define `ExtendedCommunity(Vec<[u8;8]>)` variant, expose to route maps. |
| **Large Communities parse and pass-through (RFC 8092 type=32)** | Standard for any ISP with 32-bit ASNs (which is all modern ISPs). FRR includes large communities in UPDATE messages when configured. Dropping them corrupts route policy silently | MEDIUM | Type code 32, optional transitive, 12 bytes per community (3 x u32: Global Admin + Local Data 1 + Local Data 2). Minimum viable: `Unknown` path handles passthrough if flag bits match. Full support: define `LargeCommunity(Vec<(u32, u32, u32)>)` variant. |
| **AS4_PATH and AS4_AGGREGATOR decode (RFC 6793 types=17,18)** | When this router peers with a legacy 2-byte-only BGP speaker in the path, that speaker maps 4-byte ASNs to AS_TRANS (23456) in AS_PATH and carries the real path in AS4_PATH. Without decoding AS4_PATH, the router constructs a corrupt AS path with AS_TRANS entries that break loop detection and path selection | MEDIUM | Two new optional-transitive attributes. AS4_PATH (type=17) has same encoding as AS_PATH but 4-byte ASNs. AS4_AGGREGATOR (type=18) has same encoding as AGGREGATOR but 4-byte ASN. After parsing both, reconstruct the canonical AS_PATH per RFC 6793 §4.2.3. Note: NEW-to-NEW sessions (both peers have 4-byte ASN capability) never send these — this is only for backward compat. |
| **Configurable MRAI (MinRouteAdvertisementInterval)** | RFC 4271 §9.2.1.1 mandates MRAI. Default: 30s for eBGP, 5s for iBGP. Without it, topology changes cause rapid-fire UPDATE bursts that stress peer CPU and violate the RFC | LOW | Per-peer configurable `mrai_seconds` field in `PeerConfig`. Logic: in Adj-RIB-Out, track last-sent timestamp per peer; batch pending changes and flush when MRAI expires. Simple timer approach is sufficient for v1.1. |

### Differentiators (Valuable, Not Interop-Blockers)

Features that improve operational quality. Not required by peers but meaningful for using this router in a real ISP topology scenario.

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| **Enhanced Route Refresh — BoRR/EoRR (RFC 7313)** | Allows receiver to know when a full route refresh cycle is complete; prevents transient RIB inconsistency where partial refresh looks like route withdrawal. FRR sends BoRR/EoRR when available | LOW | Build on top of Route Refresh handler. BoRR = ROUTE-REFRESH with subtype=1 (Beginning-of-Route-Refresh); EoRR = subtype=2 (End-of-Route-Refresh). Receive: update session state to know a refresh is in-flight. Send: wrap the Adj-RIB-Out re-advertisement with BoRR/EoRR bookends. |
| **Route Refresh — send side (soft-reconfig trigger)** | After a local inbound policy change, send ROUTE-REFRESH to the peer to get a fresh copy of their routes, re-run policy, without tearing down the session | LOW | Depends on Route Refresh handler being implemented first. Config/gRPC trigger: `soft_reconfigure_in(peer)`. Construct ROUTE-REFRESH message (type=5, AFI=1, SAFI=1) and send via peer cmd channel. |
| **Configurable per-peer connect-retry interval** | Production deployments tune this for fast reconnection vs avoiding oscillation in unstable links. Currently the retry interval appears hardcoded | LOW | Add `connect_retry_seconds` to `PeerConfig`. Wire into the connect retry loop in `session.rs`. |
| **Negotiated hold time surfaced in operational state** | Operational visibility: operators need to know the negotiated (not configured) hold time to debug keepalive issues. Currently `negotiated_hold_time` is computed in the FSM but may not surface via gRPC | LOW | Record negotiated hold time in session state struct. Expose via `GetOperationalState` gRPC response. |
| **MED deterministic tie-breaking / always-compare-med** | By default RFC 4271 only compares MED between routes from the same AS. In some topologies (multi-homed customers) you want to compare MED across different ASes. Without deterministic MED comparison, route reflectors can cause oscillation | MEDIUM | Add `always_compare_med: bool` to `RouterConfig`. In decision step 4, if flag is set, compare MED regardless of advertising AS. Also ensure deterministic tie-breaking by stable-sorting on router ID last. |
| **Extended Communities in route maps (match/set)** | After parse-through works, enable policy to match on ext-comm type/sub-type and set ext-comm values. Used for traffic engineering (local-preference derivation) and VPN signaling | MEDIUM | Extends the policy engine. New `MatchClause::ExtendedCommunity { type_byte, sub_type, value }` and `SetAction::ExtendedCommunityAdd { ... }`. Depends on Extended Communities being parsed as a typed variant rather than opaque bytes. |
| **Large Communities in route maps (match/set)** | Same value proposition as Standard Communities but for 4-byte ASN networks. Required to match/filter ISP route policy using large communities | MEDIUM | New `MatchClause::LargeCommunity { global_admin, local_data_1, local_data_2 }` and corresponding `SetAction`. Depends on Large Communities parsed as typed variant. |

### Anti-Features (Do Not Build in v1.1)

Features that seem valuable but create more problems than they solve, or are explicitly out of scope per PROJECT.md.

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|-----------------|-------------|
| **BGP Route Dampening (RFC 2439)** | Reduces update noise from flapping prefixes; appears in all textbooks | RIPE-580 explicitly recommends against it. Default parameters over-suppress legitimate routes due to "path hunting" amplification. Modern routers have CPU headroom. The operator community has largely abandoned it for public internet use | Tune MRAI to batch updates; if oscillation is severe, investigate root cause (unstable link) rather than masking it with dampening |
| **BGP Graceful Restart full state machine (RFC 4724)** | Preserves forwarding during control-plane restart; widely implemented | PROJECT.md explicitly defers to v2. Without BFD, GR extends outages rather than reducing them: the restarting-speaker timer (typically 120s default in Cisco/FRR) keeps stale routes active while the peer is actually down, causing blackholes. Ivan Pepelnjak (ipSpace.net, 2024) documents a real production case where GR added 2 minutes to failover time | Advertise the GR capability stub in OPEN (capability code=64 with Restart Flag=0) so peers see we "support" it, but do not implement the full state machine. Full implementation in v2 alongside BFD. |
| **Long-Lived Graceful Restart (RFC 9494)** | Retains stale routes even longer than standard GR for maintenance windows | More aggressive than standard GR; all the same problems but with longer stale-route retention periods. Only useful if full GR state machine is correctly implemented and BFD is available | Defer to v2 along with full GR |
| **BGP Add-Path receive-only (RFC 7911 partial)** | Might seem simpler to implement receive without send | Path IDs in NLRI change the wire format of every prefix in an UPDATE. A receive-only implementation must still handle path IDs during parsing, adding code complexity with no local operational benefit unless the router also sends multiple paths. Partial implementations create subtle bugs when the peer's behavior is asymmetric | Implement both directions together in v1.2 or defer entirely. The use case (RR multipath path diversity) is not required for basic ISP topology testing. |
| **BFD (Bidirectional Forwarding Detection, RFC 5880)** | Sub-second failure detection; complement to BGP timers | BFD is a separate protocol requiring raw IP socket access for control packet exchange; implementing it correctly is a dedicated milestone, not an add-on to BGP. Without BFD, BGP can still detect failures via hold timer (3 x keepalive = 3 x 30s = 90s default, tunable to 10s or less) | Tune hold time and keepalive timers for acceptable convergence; document BFD as v2 milestone |
| **Route Dampening (RFC 2439)** | Duplicate of above; worth extra emphasis | See above. RIPE-580, multiple operational guidelines, and the BGP research community consistently recommend against enabling this feature on production networks | Do not implement |

---

## Feature Dependencies

```
[Route Refresh handler (RFC 2918, message type=5)]
    └──enables──> [Enhanced Route Refresh BoRR/EoRR (RFC 7313)]
    └──enables──> [Route Refresh send side (soft-reconfig trigger)]

[ATOMIC_AGGREGATE encoding]
    └──no external deps; uses existing PathAttribute enum

[AGGREGATOR encoding]
    └──depends on──> [4-byte ASN capability negotiation] (DONE: determines 2-byte vs 4-byte ASN encoding in wire format)

[Extended Communities parse (RFC 4360)]
    └──enables──> [Extended Communities in route maps]
    └──enables──> [Route Target / MPLS VPN signaling (v2+)]

[Large Communities parse (RFC 8092)]
    └──depends on──> [4-byte ASN support] (DONE: large comms designed for 32-bit ASN era)
    └──enables──> [Large Communities in route maps]

[AS4_PATH / AS4_AGGREGATOR decode (RFC 6793)]
    └──depends on──> [4-byte ASN capability negotiation] (DONE)
    └──depends on──> [AS_PATH parsing] (DONE)
    └──merges into──> [canonical AS_PATH reconstruction]

[Configurable MRAI]
    └──independent; modifies Adj-RIB-Out flush timing

[BGP Graceful Restart full SM]
    └──depends on──> [GR capability negotiation stub] (v1.1)
    └──depends on──> [BFD] (v2) for correct behavior
    └──DEFER to v2

[BGP Add-Path (RFC 7911)]
    └──depends on──> [Add-Path capability negotiation]
    └──depends on──> [Route Reflector] (DONE)
    └──requires──> [multiple paths per prefix in Loc-RIB]
    └──DEFER to v1.2+
```

### Dependency Notes

- **Route Refresh requires no new capability negotiation.** The ROUTE-REFRESH capability (code=2) is already advertised and parsed. The only gap is a message handler for BGP message type=5 and the logic to trigger an Adj-RIB-Out re-send.
- **Extended and Large Communities passthrough works today.** The `Unknown { flags, type_code, value }` variant in `PathAttribute` will carry them through if the attribute flags are `optional | transitive`. However, route maps cannot match or set them until typed variants are defined.
- **AS4_PATH/AS4_AGGREGATOR are backward-compat only.** When both peers support 4-byte ASN (the FRR/BIRD common case), these attributes are never sent. They are only needed if this router peers with legacy 2-byte-only speakers or with speakers that act as translators in the AS path.
- **MRAI does not block any other feature.** It is an independent optimization on the Adj-RIB-Out flush cycle.
- **Graceful Restart capability stub is non-invasive.** Advertising GR capability code=64 with Restart Flag=0 tells peers we can participate; it does not enable the state machine. This prevents peers from treating us as non-GR-aware while deferring implementation complexity.

---

## MVP Definition

### v1.1 Launch With (Production Interop Focus)

Features required to achieve "correct route exchange with FRR/BIRD in a multi-router Containerlab ISP topology" — the stated v1.1 goal.

- [ ] **Route Refresh message handler** — FRR sends ROUTE-REFRESH after policy changes; ignoring it causes observable route divergence in the integration lab
- [ ] **ATOMIC_AGGREGATE encode on re-advertisement** — RFC 4271 §9.1.4 requires propagation; FRR will flag missing attributes during route inspection
- [ ] **AGGREGATOR encode on re-advertisement** — currently parsed but silently dropped on output; causes attribute loss on aggregate routes
- [ ] **Extended Communities parse and pass-through** — FRR/BIRD include ext-comms on many routes; dropping them corrupts policy in multi-router topologies
- [ ] **Large Communities parse and pass-through** — standard in modern ISP route policy; FRR sends them by default when configured
- [ ] **AS4_PATH / AS4_AGGREGATOR decode** — required for interop with any 2-byte-only speaker in the peering chain (including old hardware in a real ISP lab)
- [ ] **Configurable MRAI** — RFC 4271 §9.2.1.1 compliance; prevents update storms in topology change scenarios

### Add After Validation (v1.x)

- [ ] **Enhanced Route Refresh BoRR/EoRR (RFC 7313)** — additive to Route Refresh handler; improves soft-reconfig correctness
- [ ] **Route Refresh send side** — enables `soft_reconfigure_in` gRPC trigger without session tear-down
- [ ] **Extended Communities in route maps** — after parse-through is working and tested
- [ ] **Large Communities in route maps** — after parse-through is working and tested
- [ ] **MED deterministic tie-breaking / always-compare-med** — improves stability in RR topologies; add `always_compare_med` config flag
- [ ] **Graceful Restart capability stub** — advertise GR capability (code=64, Restart Flag=0) so peers see GR awareness without full state machine

### Future Consideration (v2+)

- [ ] **BGP Graceful Restart full state machine** — explicitly deferred in PROJECT.md; requires BFD for correct behavior in link-failure scenarios
- [ ] **BGP Add-Path** — high complexity; only needed for RR multipath path diversity optimization
- [ ] **BFD integration** — separate protocol; prerequisite for correct GR behavior
- [ ] **Long-Lived Graceful Restart** — depends on full GR
- [ ] **IPv6 / MP-BGP** — explicitly deferred in PROJECT.md
- [ ] **RPKI / ROA validation** — explicitly deferred in PROJECT.md (noted as "BMP/RPKI — advanced BGP features for later")

---

## Feature Prioritization Matrix

| Feature | Interop Value | Implementation Cost | v1.1 Priority |
|---------|--------------|---------------------|---------------|
| Route Refresh message handler | HIGH (FRR sends this) | MEDIUM | P1 |
| ATOMIC_AGGREGATE encode | HIGH (RFC mandatory) | LOW | P1 |
| AGGREGATOR encode | HIGH (RFC correctness) | LOW | P1 |
| Extended Communities pass-through | HIGH (ubiquitous in production) | LOW | P1 |
| Large Communities pass-through | HIGH (modern ISP standard) | LOW-MEDIUM | P1 |
| AS4_PATH / AS4_AGGREGATOR decode | MEDIUM (2-byte peers present in real ISP labs) | MEDIUM | P1 |
| Configurable MRAI | MEDIUM (RFC required; prevents update storms) | LOW | P1 |
| Enhanced Route Refresh BoRR/EoRR | LOW (additive to Route Refresh) | LOW | P2 |
| Route Refresh send side | LOW (operational quality-of-life) | LOW | P2 |
| Extended Communities in route maps | MEDIUM | MEDIUM | P2 |
| Large Communities in route maps | MEDIUM | MEDIUM | P2 |
| MED always-compare-med | LOW-MEDIUM | LOW | P2 |
| GR capability stub | LOW | LOW | P2 |
| BGP Graceful Restart full SM | LOW (harmful without BFD) | HIGH | P3 (v2+) |
| BGP Add-Path | LOW (only for RR multipath) | HIGH | P3 (v2+) |
| Route Dampening | Negative (actively discouraged) | MEDIUM | Anti-feature |

**Priority key:**
- P1: Required for v1.1 — interop correctness or RFC compliance
- P2: v1.1 stretch goals or v1.2
- P3: v2+ consideration

---

## Competitor Feature Analysis

Reference implementations define what "production BGP speaker" looks like. All P1 features are fully implemented in both FRR and BIRD.

| Feature | FRRouting (FRR) | BIRD 2.x | v1.1 Plan |
|---------|-----------------|----------|-----------|
| Route Refresh (RFC 2918) | Default on; FRR sends ROUTE-REFRESH after `clear bgp soft in` | Default on | Capability done; handler = P1 |
| Enhanced Route Refresh (RFC 7313) | Partial (issue #2864 notes gaps); sends BoRR/EoRR when capability is negotiated | Full | P2 after basic Route Refresh |
| ATOMIC_AGGREGATE | Full (parse + propagate) | Full | Parsing done; encoding = P1 |
| AGGREGATOR | Full (parse + propagate, 4-byte ASN aware) | Full | Parsing done; encoding = P1 |
| Extended Communities (RFC 4360) | Full; policy-accessible | Full | Pass-through = P1; route maps = P2 |
| Large Communities (RFC 8092) | Full; policy-accessible | Full | Pass-through = P1; route maps = P2 |
| 4-byte ASN (RFC 6793) | Default on; AS4_PATH/AS4_AGGREGATOR generated | Default on | Capability done; AS4_PATH decode = P1 |
| MRAI | Configurable per-peer (default 30s eBGP, 5s iBGP) | Configurable | P1 |
| Graceful Restart (RFC 4724) | Supported; sends GR capability in OPEN by default | Supported | Capability stub = P2; full SM = v2 |
| LLGR (RFC 9494) | Supported | Supported | v2+ |
| Add-Path (RFC 7911) | Per AFI/SAFI configuration | Supported | v2+ |
| Route Dampening (RFC 2439) | Supported but discouraged by RIPE-580 | Supported but discouraged | Anti-feature — do not implement |
| BFD (RFC 5880) | Full integration; recommended to disable GR without BFD | Full integration | v2+ |

---

## Sources

- [RFC 4271 — BGP-4](https://www.rfc-editor.org/rfc/rfc4271.html) — ATOMIC_AGGREGATE, AGGREGATOR, MRAI requirements
- [RFC 6793 — BGP Four-Octet AS](https://datatracker.ietf.org/doc/html/rfc6793) — AS4_PATH, AS4_AGGREGATOR, AS_TRANS
- [RFC 2918 — Route Refresh](https://www.rfc-editor.org/rfc/rfc2918.html)
- [RFC 7313 — Enhanced Route Refresh](https://www.rfc-editor.org/rfc/rfc7313.html)
- [RFC 4360 — BGP Extended Communities](https://tools.ietf.org/html/rfc4360)
- [RFC 8092 — BGP Large Communities](https://www.rfc-editor.org/rfc/rfc8092.html)
- [RFC 7911 — BGP Add-Path](https://datatracker.ietf.org/doc/html/rfc7911)
- [RFC 4724 — BGP Graceful Restart](https://www.rfc-editor.org/rfc/rfc4724.html)
- [RFC 9494 — Long-Lived Graceful Restart](https://www.rfc-editor.org/rfc/rfc9494.html)
- [RFC 2439 — BGP Route Flap Damping](https://datatracker.ietf.org/doc/html/rfc2439.html)
- [RIPE-580 — Route Flap Damping Recommendations](https://www.ripe.net/publications/docs/ripe-580/) — discourages dampening for public internet
- [BGP Graceful Restart Considered Harmful — ipSpace.net (2024)](https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/) — operational case against GR without BFD
- [Large BGP Communities project](http://largebgpcommunities.net/) — adoption and use case documentation
- [FRR BGP documentation](https://docs.frrouting.org/en/latest/bgp.html) — FRR default capabilities and behavior
- [FRR issue #2864 — Enhanced Route Refresh partial support](https://github.com/FRRouting/frr/issues/2864)
- [BGP Best Current Practices — NSRC/PACNOG35 (April 2025)](https://nsrc.org/workshops/2025/nsrc-pacnog35-pcio/networking/bgp-deploy/en/presentations/BGP-BCP.pdf)

---
*Feature research for: BGP production readiness v1.1 — OpenRouter*
*Researched: 2026-03-20*
