# Feature Research

**Domain:** IPv6 Unicast MP-BGP (RFC 4760) — adding multiprotocol address family support to an existing Rust BGP router
**Researched:** 2026-03-22
**Confidence:** HIGH — RFC references verified from rfc-editor.org and datatracker.ietf.org; codebase structure confirmed by source reading; rtnetlink API confirmed from docs.rs; FRR behavior cross-checked against FRR documentation and BGP labs

---

## Context: v2.1 Scope Only

v2.0 shipped GR + TCP-MD5 auth. This file covers ONLY what is new in v2.1.

**Do not re-implement:**

| Feature | Status |
|---------|--------|
| BGP FSM (RFC 4271 §8) | DONE |
| Capability negotiation framework (code 1 parses AFI/SAFI already) | DONE — `MultiprotocolExtensions { afi, safi }` already parses correctly |
| Per-session capability tracking | DONE |
| Route Refresh lifecycle (RFC 2918 + RFC 7313) | DONE |
| GR helper + restarting speaker | DONE |
| TCP-MD5 authentication | DONE |
| IPv4 unicast RIB (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) | DONE |
| IPv4 FIB sync via rtnetlink | DONE |
| Route filtering (prefix-lists, route-maps) | DONE |
| Multi-vendor interop (FRR + BIRD) | DONE |

---

## Feature Landscape

### Table Stakes (Required for Functional IPv6 MP-BGP)

Features that FRR and BIRD require for IPv6 route exchange. Missing any of these = no IPv6 routes are exchanged.

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| **MP_REACH_NLRI encode/decode (RFC 4760 type 14)** | Every IPv6 route advertisement uses this attribute; IPv6 NLRIs cannot use the legacy NLRI field in the UPDATE fixed header | MEDIUM | Wire format: `AFI(2) + SAFI(1) + NH_len(1) + next-hop(16 or 32 bytes) + reserved(1) + NLRI-list(var)`. NLRI encoding is identical to IPv4 length-prefix pairs but with 128-bit addresses and max prefix length 128. Existing `parse_nlri_list()` in `update.rs` is IPv4-only and must be cloned/extended for IPv6. New `PathAttribute` variants: `MpReachNlri` and `MpUnreachNlri`. New `attr_type` constants: type 14 and 15. |
| **MP_UNREACH_NLRI encode/decode (RFC 4760 type 15)** | Every IPv6 withdrawal uses this; there is no withdrawal field in the BGP UPDATE fixed header for non-IPv4 families | LOW | Simpler than REACH: `AFI(2) + SAFI(1) + NLRI-list(var)`. End-of-RIB for IPv6 (per RFC 4724 §2) is an UPDATE carrying only `MP_UNREACH_NLRI` with an empty NLRI list for AFI=2/SAFI=1. |
| **IPv6 next-hop encoding — global-only (16 bytes)** | iBGP peers and eBGP peers across a non-shared subnet receive a 16-byte global next-hop | MEDIUM | RFC 2545 §3: set `NH_len=16` when only a global IPv6 address is present in the next-hop field. The existing `PathAttribute::NextHop(Ipv4Addr)` is IPv4-only; IPv6 next-hops live inside `MpReachNlri`, not a standalone attribute. Need a `MpNextHop` type that holds a global `Ipv6Addr` and an optional link-local `Ipv6Addr`. |
| **IPv6 next-hop encoding — global + link-local (32 bytes)** | eBGP peers on a shared subnet expect the link-local address appended after the global in the next-hop field | MEDIUM | RFC 2545 §3: `NH_len=32` = global(16) + link-local(16). Include link-local only when the speaker shares a subnet with the next-hop entity AND a link-local is available. FRR defaults to 32-byte on eBGP sessions over numbered IPv6 interfaces when both addresses are available. iBGP may strip the link-local (RFC 2545 §3 permits removal for internal peers). |
| **Multiprotocol capability advertisement (RFC 4760 §8, code 1)** | FRR/BIRD only send IPv6 routes after the peer advertises AFI=2/SAFI=1 in OPEN. Without it, peers treat us as IPv4-only | LOW | Parse side already works (`MultiprotocolExtensions { afi: 2, safi: 1 }` parses without code change). Gap: (a) our OPEN must include this capability for IPv6-configured peers, (b) `RibManager` must gate IPv6 update dispatch on whether the peer's capabilities include AFI=2/SAFI=1. `peer_capabilities` map already exists in `RibManager`; needs IPv6 awareness. |
| **Per-AFI/SAFI RIB separation** | RFC 4271 §3.2 defines Adj-RIB-In, Loc-RIB, Adj-RIB-Out per address family. IPv4 and IPv6 routes must be kept in separate tables; sharing them is architecturally incorrect and type-unsafe | HIGH | Existing `AdjRibIn`, `LocRib`, `AdjRibOut` in `rib/` use `Ipv4Network` as the key type. `Route::prefix` is `Ipv4Network`. Two implementation paths: (a) generics refactor — parameterize tables over `N: NetworkAddr`, or (b) parallel tables — add `AdjRibInV6`, `LocRibV6`, `AdjRibOutV6` alongside existing IPv4 tables. Path (b) is lower-risk for incremental delivery. The `ipnetwork` crate already has `IpNetwork` enum covering both — it is already a dependency. `Route::prefix` must change from `Ipv4Network` to `IpNetwork` to support v6 routes in the same struct. |
| **IPv6 FIB sync via netlink** | Without FIB installation, learned IPv6 routes are not forwarded — the router cannot actually route IPv6 traffic | MEDIUM | `rtnetlink 0.20` fully supports `RouteMessageBuilder::<Ipv6Addr>` (confirmed from docs.rs — it is a generic struct with `Ipv4Addr`, `Ipv6Addr`, and `IpAddr` instantiations). Existing `NetlinkFib` in `fib/netlink.rs` is `Ipv4Addr`-only. Need `add_route_v6()` and `del_route_v6()` methods, or extend `FibCommand` enum with V6 variants. No library upgrade required. |
| **IPv6 peer transport (TCP over IPv6)** | Without IPv6 TCP sessions, no IPv6 BGP sessions can be established | MEDIUM | Existing session code binds and connects using `Ipv4Addr`. `PeerConfig::address` is `Ipv4Addr` — must change to `IpAddr` to accept IPv6 peer addresses. TCP port 179 is protocol-independent. Important: transport address family and route address family are independent — an IPv6 TCP session can carry IPv4 routes, and an IPv4 TCP session can carry IPv6 routes. For v2.1, IPv6 transport + IPv6 routes is the primary test case. |
| **Containerlab lab validation against FRR** | Protocol correctness requires end-to-end test with real implementations that accept or reject based on exact wire format | MEDIUM | Existing `labs/` infrastructure has FRR and BIRD topologies. New topology needs IPv6-addressed interfaces, FRR `address-family ipv6 unicast` and `neighbor X activate` for IPv6, and verification that prefixes are received and installed in the FIB on both sides. |

### Differentiators (Operationally Valuable, Not Strictly Required for v2.1 Launch)

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| **Dual-stack peers (IPv4 + IPv6 on same session)** | Production networks carry both AFIs on one session; avoids doubling peer count. FRR defaults to dual-stack when both AFIs are configured | HIGH | Requires advertising both AFI=1/SAFI=1 and AFI=2/SAFI=1 in OPEN, and routing updates to the correct per-AFI RIB based on whether the UPDATE contains `MP_REACH_NLRI` or legacy NLRI. The per-AFI RIB separation is the prerequisite. |
| **IPv6 policy: prefix-list and route-map match on IPv6 prefixes** | Operators need per-AFI inbound/outbound policy. IPv6 prefix-lists use `Ipv6Network` not `Ipv4Network` | MEDIUM | Existing `prefix_list.rs` uses `ipnetwork::Ipv4Network` for `PrefixListEntry::prefix`. The `ipnetwork` crate's `IpNetwork` enum covers both. The `entry_matches` function needs to dispatch on address family. Policy matching in `route_map.rs` must also handle IPv6 prefixes. |
| **GR capability extended to IPv6 AFI tuples** | The GR capability already carries per-AFI tuples; adding `(2, 1, forwarding_preserved)` enables per-AFI stale retention for IPv6 | LOW | Existing `GracefulRestart { afis: Vec<(u16, u8, bool)> }` already supports arbitrary AFI/SAFI. Adding IPv6 just means including `(2, 1, false)` in the advertised tuple when IPv6 is enabled. The `EorReceived` command in `RibManager` also needs AFI/SAFI context so it can flush the correct per-AFI table. |
| **gRPC operational state for IPv6 routes** | Operators need `GetOperationalState` to expose IPv6 RIB contents, not just IPv4 | LOW | Extend the gRPC `GetLocRib` response to include IPv6 routes from `LocRibV6`. Mostly an API surface change once the RIB tables are in place. |

### Anti-Features (Do Not Build in v2.1)

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|-----------------|-------------|
| **Advertising IPv4 unicast NLRI in MP_REACH_NLRI** | Tempting to unify all AFIs through MP attributes | RFC 4271 §4.3 mandates IPv4 unicast NLRI use the fixed UPDATE fields, NOT MP_REACH_NLRI. FRR enforces this. Mixing causes protocol errors and session resets | Keep IPv4 unicast in legacy NLRI/Withdrawn fields; MP attributes only for AFI!=1 or SAFI!=1 |
| **Unified IPv4/IPv6 RIB in a single hash map** | Simpler-seeming, avoids new structs | Violates RFC 4271 §3.2 per-AFI-SAFI separation; makes per-family policy, best-path, and FIB sync impossible without constant AFI dispatch hacks | Parallel tables or generics refactor; dispatch on AFI at the RibManager layer |
| **Link-local-only next-hop without global** | Some lab topologies only have LLA; tempting to use whatever address is available | RFC 2545 §3 permits LLA-only (16-byte) ONLY when no global exists. FRR and BIRD reject routes with next-hops they cannot resolve. Without a global IPv6 address on the peer-facing interface, route installation will fail | Ensure a global IPv6 address is configured on peer-facing interfaces. If only LLA exists, document the limitation and use LLA-only 16-byte encoding |
| **Dropping NEXT_HOP attribute on dual-stack updates** | Seems redundant when MP_REACH_NLRI already carries a next-hop | Any UPDATE that also carries IPv4 NLRI in the legacy field MUST have a valid NEXT_HOP attribute. Removing it breaks IPv4 forwarding on dual-stack sessions | Always include NEXT_HOP for UPDATEs that have IPv4 NLRI in the legacy field |
| **RFC 8950 / unnumbered BGP (IPv6 LLA peers exchanging IPv4 NLRI)** | Data center fabrics use this; some engineers expect it | Requires extended-nexthop capability (code 5) and a completely different next-hop resolution model. Adds significant complexity before basic IPv6 unicast works at all | Deliver basic IPv6 unicast first. Document RFC 8950 as future v2.2+ scope |
| **IPv6 multicast SAFI (AFI=2/SAFI=2)** | Completeness-seekers | No use case in the learning ISP topology; adds table complexity for zero lab value | Out of scope |

---

## Feature Dependencies

```
[IPv6 Peer Transport (TCP over IPv6)]
    └──enables──> [MP_REACH_NLRI / MP_UNREACH_NLRI wire exchange]

[Multiprotocol Capability Advertisement (AFI=2/SAFI=1 in OPEN)]
    └──gates──> [RibManager: dispatch IPv6 updates to IPv6 tables]

[MP_REACH_NLRI / MP_UNREACH_NLRI Codec]
    └──requires──> [PathAttribute::MpReachNlri / MpUnreachNlri variants]
    └──feeds──> [Per-AFI/SAFI RIB Separation]

[Per-AFI/SAFI RIB Separation]  ← ARCHITECTURAL PREREQUISITE
    └──required-by──> [IPv6 FIB Sync]
    └──required-by──> [IPv6 Policy (prefix-list, route-map)]
    └──enables──> [Dual-stack peers (IPv4+IPv6 same session)]
    └──enables──> [GR IPv6 AFI tuples + per-AFI EoR tracking]

[IPv6 FIB Sync via rtnetlink]
    └──requires──> [Per-AFI/SAFI RIB Separation]
    └──requires──> [RouteMessageBuilder::<Ipv6Addr> in NetlinkFib]

[Containerlab Lab Validation]
    └──requires──> [all P1 features above]
```

### Dependency Notes

- **MP_REACH_NLRI requires per-AFI RIB separation first.** Received IPv6 NLRIs cannot be correctly installed without a separate table. Attempting to store IPv6 routes in the `Ipv4Network`-keyed table would be a type error.
- **Capability advertisement gates sending, not receiving.** RFC 4760 §8: a speaker SHOULD only send IPv6 NLRIs to peers that advertised AFI=2/SAFI=1. The existing `peer_capabilities` map in `RibManager` must gate IPv6 route advertisement. The RibManager already tracks per-peer capabilities on `PeerUp`.
- **GR capability IPv6 tuples depend on per-AFI RIB.** The `EorReceived` command is currently AFI-agnostic; making it per-AFI requires knowing which table to flush. This is a v2.1 enhancement, not a blocker for initial IPv6 route exchange.
- **IPv6 FIB uses existing rtnetlink.** No library upgrade. `RouteMessageBuilder::<Ipv6Addr>` is confirmed in rtnetlink 0.20. The `FibSink` trait and `FibCommand` enum need IPv6 variants but the underlying library is ready.
- **Policy IPv6 support depends on `IpNetwork` migration.** `PrefixListEntry::prefix` changing from `Ipv4Network` to `IpNetwork` is a type change that propagates through `entry_matches`, `evaluate_prefix_list`, and `route_map.rs`. Safe to defer until after core IPv6 exchange works.

---

## MVP Definition

### Launch With (v2.1)

Minimum viable set — enables IPv6 route exchange with FRR in a Containerlab topology, verified end-to-end.

- [ ] **MP_REACH_NLRI / MP_UNREACH_NLRI codec** — RFC 4760 type 14 and 15. New `PathAttribute` variants and attr_type constants. IPv6 NLRI list parser (same length-prefix format, 128-bit addresses, max prefix length 128).
- [ ] **IPv6 next-hop encoding** — 16-byte global-only and 32-byte global+link-local variants. RFC 2545 §3 rules for when each is used.
- [ ] **Multiprotocol capability advertisement** — Include AFI=2/SAFI=1 in our OPEN for IPv6-configured peers. Gate IPv6 UPDATE dispatch on peer's capabilities.
- [ ] **Per-AFI/SAFI RIB separation** — Parallel IPv6 RIB tables (`AdjRibInV6`, `LocRibV6`, `AdjRibOutV6`) alongside existing IPv4 tables. `Route::prefix` changed to `IpNetwork`. `RibManager` dispatches IPv6 updates to IPv6 tables.
- [ ] **IPv6 FIB sync via netlink** — `RouteMessageBuilder::<Ipv6Addr>` for RTM_NEWROUTE / RTM_DELROUTE with AF_INET6. `FibSink` extended with IPv6 methods. `FibCommand` extended with V6 variants.
- [ ] **IPv6 peer transport** — `PeerConfig::address` changed from `Ipv4Addr` to `IpAddr`. IPv6 TCP socket bind and connect.
- [ ] **Containerlab lab validation** — New topology with IPv6-addressed FRR peer, prefix exchange in both directions, FIB installation verified on both sides.

### Add After Validation (v2.1.x)

- [ ] **IPv6 prefix-list and route-map match** — `PrefixListEntry::prefix` from `Ipv4Network` to `IpNetwork`. `entry_matches` dispatches on address family. Trigger: lab tests need per-AFI policy.
- [ ] **Dual-stack peers (IPv4+IPv6 same session)** — Per-AFI RIB must be stable first. Trigger: FRR defaulting to dual-stack in interop tests.
- [ ] **GR capability IPv6 AFI tuples + per-AFI EoR** — Add `(2, 1, false)` to GR capability AFI list when IPv6 is enabled. Make `EorReceived` AFI-aware.
- [ ] **gRPC IPv6 RIB exposure** — Extend `GetLocRib` to include IPv6 routes.

### Future Consideration (v2.2+)

- [ ] **RFC 8950 unnumbered BGP** — IPv6 LLA-only peers exchanging IPv4 NLRI. Extended-nexthop capability (code 5). Data center use case.
- [ ] **IPv6 multicast SAFI** — No current use case.
- [ ] **TCP-AO authentication** — Already deferred per PROJECT.md. FRR interop unverified; kernel 6.7+ only.

---

## Feature Prioritization Matrix

| Feature | Learning Value | Implementation Cost | v2.1 Priority |
|---------|----------------|---------------------|---------------|
| MP_REACH_NLRI / MP_UNREACH_NLRI codec | HIGH — core RFC 4760 encoding | MEDIUM | P1 |
| IPv6 next-hop encoding (16/32 byte) | HIGH — RFC 2545 rules | MEDIUM | P1 |
| Multiprotocol capability advertisement | HIGH — prerequisite for peers sending IPv6 | LOW | P1 |
| Per-AFI/SAFI RIB separation | HIGH — architectural prerequisite | HIGH | P1 |
| IPv6 FIB sync via netlink | HIGH — without it, no actual routing | MEDIUM | P1 |
| IPv6 peer transport | HIGH — without it, no sessions | MEDIUM | P1 |
| Containerlab lab validation | HIGH — proves end-to-end correctness | MEDIUM | P1 |
| IPv6 prefix-list / route-map | MEDIUM — policy is needed but can come after basic exchange | MEDIUM | P2 |
| Dual-stack peers | MEDIUM — realistic, but basic single-AFI works first | HIGH | P2 |
| GR IPv6 AFI tuples + per-AFI EoR | MEDIUM — GR correctness for IPv6 | LOW | P2 |
| gRPC IPv6 RIB exposure | LOW — visibility only | LOW | P2 |
| RFC 8950 unnumbered BGP | LOW — data center use case | HIGH | P3 |

**Priority key:**
- P1: Must have for v2.1 launch
- P2: Should have, add when core is stable
- P3: Future consideration

---

## RFC References

All behavioral claims in this document derive from these authoritative sources.

| Feature | RFC | Section |
|---------|-----|---------|
| MP_REACH_NLRI encoding format | RFC 4760 | §3 |
| MP_UNREACH_NLRI encoding format | RFC 4760 | §4 |
| Multiprotocol capability (code 1) | RFC 4760 | §8 |
| AFI and SAFI values (IPv6 unicast = AFI 2, SAFI 1) | RFC 4760 | §§3, 4 |
| IPv6 next-hop 16 vs 32 bytes | RFC 2545 | §3 |
| Link-local + global address inclusion rules | RFC 2545 | §3 |
| iBGP link-local stripping permission | RFC 2545 | §3 |
| IPv6 NLRI prefix encoding (same as IPv4) | RFC 4760 | §3 |
| End-of-RIB for non-IPv4 AFI/SAFI | RFC 4724 | §2 |
| Per-AFI/SAFI GR capability tuples | RFC 4724 | §3 |
| IPv4 unicast NLRI in legacy UPDATE field (not MP) | RFC 4271 | §4.3 |
| Per-AFI/SAFI RIB model | RFC 4271 | §3.2 |

---

## Implementation Notes for Existing Codebase

Concrete observations from reading the code. These inform phase design directly.

### What Already Works (No Change Needed)

- `capabilities.rs` `Capability::MultiprotocolExtensions { afi, safi }`: parses and encodes correctly for any AFI/SAFI. AFI=2/SAFI=1 parses without code change.
- `GracefulRestart { afis: Vec<(u16, u8, bool)> }`: already supports arbitrary AFI/SAFI tuples. Adding IPv6 is just including `(2, 1, false)` in the tuple list.
- `rtnetlink 0.20` `RouteMessageBuilder::<Ipv6Addr>`: fully supported generic instantiation. No library upgrade needed for IPv6 FIB.
- `ipnetwork` crate `IpNetwork`: already a dependency. Provides the `IpNetwork::V4` and `IpNetwork::V6` enum needed for the RIB refactor.

### What Needs Extension (Not Replacement)

- `bgp/attributes.rs` `attr_type` module: add `MP_REACH_NLRI: u8 = 14` and `MP_UNREACH_NLRI: u8 = 15` constants.
- `bgp/attributes.rs` `PathAttribute` enum: add `MpReachNlri(MpReachNlri)` and `MpUnreachNlri(MpUnreachNlri)` variants. The existing `Unknown` variant handles them passthrough currently.
- `bgp/update.rs` `ParsedUpdate`: add `mp_reach: Option<MpReachNlri>` and `mp_unreach: Option<MpUnreachNlri>` fields. Keep existing `withdrawn` and `nlri` fields for IPv4.
- `rib/types.rs` `Route`: change `prefix: Ipv4Network` to `prefix: IpNetwork`. `next_hop()` must handle IPv4 and IPv6 cases.
- `fib/mod.rs` `FibCommand`: add `AddRouteV6 { prefix: Ipv6Network, gateway: Ipv6Addr }` and `DelRouteV6` variants. Alternatively, use `IpNetwork` and `IpAddr` to unify both families.
- `fib/netlink.rs` `NetlinkFib`: add `add_route_v6()` and `del_route_v6()` using `RouteMessageBuilder::<Ipv6Addr>`.
- `config/types.rs` `PeerConfig`: change `address: Ipv4Addr` to `address: IpAddr`. TOML deserialization must handle both IPv4 and IPv6 address strings.
- `rib/manager.rs` `RibManager`: add `adj_rib_in_v6`, `loc_rib_v6`, `adj_rib_out_v6` fields. Dispatch `UpdateReceived` events to the correct table based on whether `mp_reach` is present.
- `policy/prefix_list.rs` `PrefixListEntry`: change `prefix: Ipv4Network` to `IpNetwork` (v2.1.x, not blocker for P1).

### What Needs New Code

- `bgp/update.rs`: `parse_mp_reach_nlri(data: &[u8]) -> Result<MpReachNlri, UpdateParseError>` function. IPv6 NLRI list parser: same length-prefix pairs as IPv4 but `Ipv6Addr` (16 bytes) and max prefix length 128.
- `bgp/update.rs`: `encode_mp_reach_nlri(afi: u16, safi: u8, nexthop: &MpNextHop, nlri: &[Ipv6Network]) -> Vec<u8>`. Must write NH_len=16 or 32 based on link-local availability.
- `bgp/update.rs`: `parse_mp_unreach_nlri(data: &[u8]) -> Result<MpUnreachNlri, UpdateParseError>`. Returns `(afi, safi, withdrawn_ipv6_prefixes)`.
- `rib/adj_rib_in_v6.rs`, `rib/loc_rib_v6.rs`, `rib/adj_rib_out_v6.rs`: structurally identical to IPv4 counterparts but keyed on `Ipv6Network` (or `IpNetwork`).
- `bgp/update.rs`: new types `MpReachNlri { afi: u16, safi: u8, nexthop: MpNextHop, nlri: Vec<Ipv6Network> }` and `MpUnreachNlri { afi: u16, safi: u8, withdrawn: Vec<Ipv6Network> }`.
- `bgp/update.rs`: `MpNextHop` type holding `global: Ipv6Addr` and `link_local: Option<Ipv6Addr>` with encoding/decoding logic.
- Session layer: IPv6 TCP bind and connect. `TcpListener::bind("[::]:179")` for dual-stack or address-specific binding. Per-peer config selects IPv4 or IPv6 socket type based on `PeerConfig::address`.
- Next-hop selection logic: determine whether to use 16-byte or 32-byte encoding. Requires access to the local interface's link-local address for the peer-facing interface. In initial implementation: use 16-byte (global only) for iBGP, use 32-byte (global+LLA) for eBGP when LLA is detectable.

---

## Competitor Feature Analysis

| Feature | FRRouting (FRR) | BIRD 2.x | v2.1 Plan |
|---------|-----------------|----------|-----------|
| IPv6 unicast MP-BGP (AFI=2/SAFI=1) | Full; enabled per-neighbor with `address-family ipv6 unicast` + `neighbor X activate` | Full; `ipv6 table` + channel definition | P1 — full implementation |
| IPv6 next-hop 16/32 byte | 32-byte (global+LLA) on eBGP by default; 16-byte (global-only) on iBGP | 16-byte by default, 32-byte when LLA available | Per RFC 2545 §3 rules |
| Dual-stack same session | Default behavior when both AFIs configured | Supported | P2 after basic IPv6 exchange |
| IPv6 prefix-list and route-map | Full; `match ipv6 address prefix-list` in route-map | Full | P2 after basic IPv6 exchange |
| RFC 8950 unnumbered BGP | Supported; interface-name as peer address | Supported | P3 — deferred |
| GR per-AFI/SAFI EoR tracking | Full; EoR is per-AFI | Full | P2 enhancement after v2.1 P1 |

---

## Sources

- [RFC 4760: Multiprotocol Extensions for BGP-4](https://www.rfc-editor.org/rfc/rfc4760) — canonical MP_REACH_NLRI and MP_UNREACH_NLRI spec; AFI/SAFI values; capability code 1 format
- [RFC 2545: Use of BGP-4 Multiprotocol Extensions for IPv6 Inter-Domain Routing](https://datatracker.ietf.org/doc/html/rfc2545) — 16 vs 32 byte next-hop rules; link-local inclusion conditions; iBGP stripping permission
- [RFC 4724: Graceful Restart Mechanism for BGP](https://datatracker.ietf.org/doc/html/rfc4724) — End-of-RIB per AFI/SAFI definition (§2); per-AFI GR capability format (§3)
- [RFC 4271: BGP-4](https://www.rfc-editor.org/rfc/rfc4271) — §3.2 per-AFI RIB model; §4.3 IPv4 unicast NLRI in legacy fields
- [RFC 8950: Advertising IPv4 NLRI with an IPv6 Next Hop](https://www.rfc-editor.org/rfc/rfc8950.html) — successor to RFC 5549; out of scope for v2.1 but informs architecture constraints
- [rtnetlink 0.20 RouteMessageBuilder API docs](https://docs.rs/rtnetlink/0.20.0/rtnetlink/struct.RouteMessageBuilder.html) — confirms `RouteMessageBuilder::<Ipv6Addr>` is a supported generic instantiation
- [FRR BGP documentation](https://docs.frrouting.org/en/latest/bgp.html) — `address-family ipv6 unicast`; neighbor activation; next-hop prefer-global behavior
- [BGP Labs: Configure BGP for IPv6](https://bgplabs.net/basic/4-ipv6/) — FRR configuration patterns; address-family activation model
- [draft-ietf-idr-linklocal-capability-02](https://www.ietf.org/archive/id/draft-ietf-idr-linklocal-capability-02.html) — link-local next-hop capability (not yet RFC; out of scope for v2.1)

---

*Feature research for: IPv6 Unicast MP-BGP (RFC 4760) — OpenRouter v2.1 milestone*
*Researched: 2026-03-22*
