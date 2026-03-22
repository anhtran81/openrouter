# Project Research Summary

**Project:** OpenRouter v2.1 — IPv6 Unicast MP-BGP
**Domain:** RFC 4760 Multiprotocol BGP extension to existing Rust IPv4-only BGP router
**Researched:** 2026-03-22
**Confidence:** HIGH

## Executive Summary

OpenRouter v2.1 adds IPv6 Unicast MP-BGP (RFC 4760, AFI=2/SAFI=1) to an existing 13,530-LOC Rust BGP router that currently handles only IPv4 unicast. This is a well-understood extension: the RFCs are crisp (RFC 4760, RFC 2545, RFC 4724), the required Rust libraries are already in Cargo.toml at the correct versions (zero new dependencies needed), and the codebase already has the structural foundations for multiprotocol support — `Capability::MultiprotocolExtensions { afi, safi }` already parses and encodes any AFI/SAFI, the GR capability already carries a `Vec<(u16, u8, bool)>` AFI list, and `rtnetlink 0.20` already ships `RouteMessageBuilder<Ipv6Addr>`. The work is extension, not replacement.

The recommended implementation strategy is to add parallel IPv6 structures alongside the existing IPv4 code rather than generalizing with generics or enums. New files (`adj_rib_in_v6.rs`, `loc_rib_v6.rs`, `adj_rib_out_v6.rs`) and new struct `RouteV6` are added; the 364-test IPv4 suite is left untouched. AFI dispatch happens at the RibManager boundary — session and FSM actors remain fully AFI-agnostic. The wire codec gains two new `PathAttribute` variants (`MpReachNlri`, `MpUnreachNlri`) for RFC 4760 types 14 and 15. FIB sync gains a `FibCommand::SyncV6` path using the already-available `RouteMessageBuilder<Ipv6Addr>`.

The primary risks are subtle correctness traps in RFC interactions rather than implementation difficulty. The three highest-impact pitfalls are: (1) the IPv6 next-hop lives inside `MP_REACH_NLRI`, never in the traditional type-3 `NEXT_HOP` attribute — emitting type-3 causes an immediate NOTIFICATION from peers; (2) IPv6 EoR is an `MP_UNREACH_NLRI` with empty withdrawn list, not an empty UPDATE — missing this breaks GR convergence for IPv6; (3) FRR and BIRD both send `:: / fe80::X` 32-byte next-hops on link-local sessions — reading the first 16 bytes naively produces unresolvable `::` routes. All three have documented unit-test patterns that resolve them before integration testing.

## Key Findings

### Recommended Stack

The existing `Cargo.toml` already contains every library required for IPv6 MP-BGP. No version bumps and no new crates are needed. `ipnetwork 0.20` ships `Ipv6Network` and the `IpNetwork` enum; `rtnetlink 0.20` ships `RouteMessageBuilder<Ipv6Addr>` that auto-sets `AddressFamily::Inet6`; `socket2 0.6` ships `Domain::IPV6`; `iptrie 0.11` ships `Ipv6RTrieMap` if a trie becomes needed (HashMap is sufficient for v2.1). The Containerlab integration test environment already has FRR and BIRD 2.13 — both support `address-family ipv6 unicast` natively. The only lab topology change is adding IPv6 addresses to existing nodes.

**Core technologies:**
- `ipnetwork::Ipv6Network` / `IpNetwork` (0.20, installed) — IPv6 prefix representation in RIB and codec; `IpNetwork` enum unifies both families when needed
- `rtnetlink::RouteMessageBuilder<Ipv6Addr>` (0.20, installed) — IPv6 kernel route install/delete; identical method API to IPv4 builder, automatic `Inet6` AF header
- `std::net::Ipv6Addr` / `IpAddr` (stdlib) — IPv6 address type for next-hops, peer addresses, and enum dispatch across address families
- `socket2::Domain::IPV6` (0.6, installed) — IPv6 TCP socket for BGP peering; same API surface as `Domain::IPV4`

### Expected Features

**Must have — v2.1 launch (P1):**
- `MP_REACH_NLRI` / `MP_UNREACH_NLRI` encode/decode (RFC 4760 types 14 and 15) — every IPv6 route advertisement and withdrawal uses these; no IPv6 routes are exchanged without them
- IPv6 next-hop encoding: 16-byte global-only (iBGP, multihop eBGP) and 32-byte global+link-local (eBGP direct) per RFC 2545 §3
- Multiprotocol capability advertisement (AFI=2/SAFI=1 in OPEN) with capability gating — FRR/BIRD will not send IPv6 routes to a peer that does not advertise this
- Per-AFI/SAFI RIB separation: parallel `AdjRibInV6`, `LocRibV6`, `AdjRibOutV6` tables; `RouteV6` struct with `Ipv6Network` prefix
- IPv6 FIB sync via rtnetlink with `RouteMessageBuilder<Ipv6Addr>` and `FibCommand::SyncV6`
- IPv6 peer transport: `PeerConfig::address` changed from `Ipv4Addr` to `IpAddr`; second TCP listener on `[::]:179`
- Containerlab end-to-end validation with FRR peer exchanging IPv6 prefixes in both directions, FIB installation verified

**Should have — after P1 is stable (P2):**
- IPv6 prefix-list and route-map matching: `PrefixListEntry::prefix` from `Ipv4Network` to `IpNetwork`; address-family guard in `entry_matches`
- Dual-stack peers (IPv4 + IPv6 on one session): requires per-AFI RIB to be stable first
- GR capability IPv6 AFI tuples `(2, 1, false)` and per-AFI EoR tracking in `RibManager`
- gRPC `GetLocRibV6` for IPv6 route observability

**Defer to v2.2+:**
- RFC 8950 unnumbered BGP (IPv6 LLA peers exchanging IPv4 NLRI) — requires extended-nexthop capability; different next-hop resolution model
- IPv6 multicast SAFI (AFI=2/SAFI=2) — no lab use case
- TCP-AO authentication — already deferred per project policy; FRR interop unverified

### Architecture Approach

The architecture follows a strict additive pattern: the session and FSM layer stays fully AFI-agnostic (MP-BGP attributes are opaque `PathAttribute` variants until they reach RibManager), and all AFI dispatch occurs at the RibManager boundary. New `MpReachNlri` and `MpUnreachNlri` enum variants in `PathAttribute` are typed, not raw bytes — RibManager extracts IPv6 prefixes by pattern-matching these variants rather than re-parsing raw wire data in business logic. Parallel V6 RIB structs (not generics, not unions) preserve the 364-test IPv4 suite without modification. The FIB gains a `SyncV6` command path that tracks `last_pushed_v6` independently from `last_pushed_v4` for diff-based reconciliation.

**Major components and changes:**
1. **Wire Codec** (`bgp/attributes.rs`, `bgp/update.rs`) — NEW `MpReachNlri` and `MpUnreachNlri` PathAttribute variants; parse/encode type 14/15; IPv6 NLRI prefix codec (0–128 bit)
2. **Capability Negotiation** (`bgp/fsm.rs`) — EXTENDED: include `MultiprotocolExtensions { afi: 2, safi: 1 }` and `(2, 1, false)` in GR capability for IPv6-configured peers; `PeerInfo.peer_supports_ipv6_unicast` flag
3. **RIB Manager** (`rib/manager.rs`, new `rib/*_v6.rs` files) — EXTENDED: dual-table dispatch; IPv6 EoR detection; `gr_afis_for_peer()` returns both AFIs; `FibCommand::SyncV6` push
4. **Policy Engine** (`policy/prefix_list.rs`, `config/types.rs`) — MODIFIED: `PrefixListEntry::prefix` to `IpNetwork`; address-family guard prevents IPv4 entries matching IPv6 routes
5. **FIB Sync** (`fib/mod.rs`, `fib/task.rs`, `fib/netlink.rs`) — EXTENDED: `FibSink` gains `add_route_v6`/`del_route_v6`; `NetlinkFib` uses `RouteMessageBuilder<Ipv6Addr>`
6. **Peer Transport** (`peer_manager.rs`, `config/types.rs`) — MODIFIED: `PeerConfig::address` to `IpAddr`; second `[::]:179` listener in `tokio::select!`

### Critical Pitfalls

1. **Type-3 NEXT_HOP sent for IPv6 routes** — Keep `PathAttribute::NextHop(Ipv4Addr)` as IPv4-only; IPv6 next-hop lives exclusively inside `MpReachNlri`. Verify with a unit test that inspects raw encoded bytes: no type-3 attribute may appear in an IPv6 UPDATE.

2. **IPv6 EoR is not an empty UPDATE** — RFC 4724 §2 defines IPv6 EoR as `UPDATE { MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] } }`. The existing empty-UPDATE check will never trigger for IPv6. Implement `is_ipv6_eor()` separately and dispatch `EorReceived` with AFI/SAFI context.

3. **`:: / fe80::X` 32-byte next-hop from FRR and BIRD** — When the first 16 bytes of a 32-byte next-hop are `Ipv6Addr::UNSPECIFIED`, the effective next-hop is bytes 16–31 (the link-local). Using `::` as the gateway installs unresolvable routes. Unit test this case before any lab integration (confirmed FRR issue #4940).

4. **16 vs 32 byte next-hop encoding** — RFC 2545 §3: use 32-byte only for eBGP on a shared link where a link-local is available. Never pad the link-local slot with `::` — use 16-byte global-only instead. FRR interprets `::` as the primary next-hop and flaps the session.

5. **Capability gating not enforced** — If the peer did not advertise `MultiprotocolExtensions { afi: 2, safi: 1 }` in its OPEN, do not send `MP_REACH_NLRI` for IPv6. Add `peer_negotiated_afis: HashSet<(u16, u8)>` to `PeerInfo` and gate all IPv6 UPDATE sends on this set.

## Implications for Roadmap

Research identifies a natural 6-phase build order with hard dependencies flowing bottom-up. All 4 research files agree on this sequencing.

### Phase 1: Wire Codec — MP_REACH_NLRI / MP_UNREACH_NLRI

**Rationale:** Everything else depends on parsed `MpReachNlri` and `MpUnreachNlri` variants. This phase is fully unit-testable in isolation with no RIB, FIB, or session involvement. Correctness here prevents cascade bugs in all downstream phases.

**Delivers:** `PathAttribute::MpReachNlri` and `MpUnreachNlri` variants with typed fields; `parse_update` handling for type codes 14 and 15; IPv6 NLRI prefix codec (variable-length, 0–128 bit); next-hop length 16 and 32 parsing and encoding; `:: / fe80::X` case handled correctly; no type-3 NEXT_HOP emitted for IPv6.

**Addresses:** MP_REACH_NLRI / MP_UNREACH_NLRI codec (P1), IPv6 next-hop encoding — both 16-byte and 32-byte variants (P1)

**Avoids:** Type-3 NEXT_HOP for IPv6 (Pitfall 3), wrong next-hop length encoding (Pitfall 2), `:: / fe80::X` parsing (Pitfall 8), IPv6 NLRI mixed into IPv4 NLRI field (Pitfall 4)

### Phase 2: Capability Negotiation

**Rationale:** Required before sessions correctly signal IPv6 support. RIB tables can still be IPv4-only at this point. The capability gating logic (`peer_supports_ipv6_unicast`) must be in place before any IPv6 routes are exchanged, to avoid sending IPv6 UPDATEs to IPv4-only peers.

**Delivers:** OPEN advertises `MultiprotocolExtensions { afi: 2, safi: 1 }` and GR AFI `(2, 1, false)` for IPv6-configured peers; `PeerInfo.peer_supports_ipv6_unicast` flag; `peer_negotiated_afis: HashSet<(u16, u8)>` in `PeerInfo`; gating logic on all IPv6 UPDATE sends.

**Addresses:** Multiprotocol capability advertisement and gating (P1)

**Avoids:** Capability not gating IPv6 exchange (Pitfall 10), GR capability missing IPv6 AFI entry (Pitfall 6)

### Phase 3: IPv6 RIB Tables

**Rationale:** Depends on Phase 1 (typed `MpReachNlri` attributes) and Phase 2 (capability flag). Adds the per-AFI storage and decision process. Unit-testable with mock peers before FIB is touched. The 364-test IPv4 suite runs unchanged against the unmodified IPv4 RIB types.

**Delivers:** `RouteV6`, `AdjRibInV6`, `LocRibV6`, `AdjRibOutV6` types in new files; `RibManager` dual-table dispatch on `MpReachNlri`/`MpUnreachNlri`; `select_best_v6`; `is_ipv6_eor()` detection; `gr_afis_for_peer()` returning both AFIs when applicable; `FibCommand::SyncV6` emitted when LocRibV6 changes.

**Addresses:** Per-AFI/SAFI RIB separation (P1), IPv6 EoR (GR interaction)

**Avoids:** Mixing IPv4 and IPv6 in a single table (Pitfall 1), wrong IPv6 EoR format (Pitfall 5), cross-family RIB contamination (Pitfall 4)

### Phase 4: Policy Engine IPv6 Support

**Rationale:** Can begin as soon as `RouteV6` exists (end of Phase 3). Changes `PrefixListEntry::prefix` to `IpNetwork` and adds an address-family guard in `entry_matches`. Low-risk but must be validated before integration tests to prevent silent IPv6 route drops in policy evaluation.

**Delivers:** `PrefixListEntry::prefix` typed as `IpNetwork`; `entry_matches` with address-family guard (IPv4 entries never match IPv6 candidates); TOML deserialization of IPv6 CIDR strings; `RouterConfig::connected_prefixes` as `Vec<IpNetwork>`.

**Addresses:** IPv6 prefix-list and route-map match (P2, but a correctness prerequisite for integration tests)

**Avoids:** Policy engine silently dropping all IPv6 routes (Pitfall 9)

### Phase 5: FIB IPv6 Sync

**Rationale:** Depends on Phase 3 producing `LocRibV6` snapshots via `FibCommand::SyncV6`. `rtnetlink 0.20` already supports `RouteMessageBuilder<Ipv6Addr>` — no library changes needed. The `mockall`-generated mock for the extended `FibSink` trait requires no manual changes.

**Delivers:** `FibSink` extended with `add_route_v6`/`del_route_v6` methods; `FibCommand::SyncV6`; `FibSyncTask` with independent `last_pushed_v6` state for diff reconciliation; `NetlinkFib` IPv6 methods using `RouteMessageBuilder<Ipv6Addr>`; `RTA_OIF` set for link-local next-hops.

**Addresses:** IPv6 FIB sync via netlink (P1)

**Avoids:** Netlink rejecting link-local next-hops without `RTA_OIF` (`ENODEV`/`EINVAL`) (Pitfall 7)

### Phase 6: IPv6 Peer Transport and Containerlab Validation

**Rationale:** Integration validation phase — requires all prior phases functional. `PeerConfig::address` becomes `IpAddr`, a second `[::]:179` listener is added alongside the existing `0.0.0.0:179` listener. Containerlab topology extended with IPv6 addressing and FRR `address-family ipv6 unicast` configuration.

**Delivers:** `PeerConfig::address: IpAddr`; dual TCP listeners (`0.0.0.0:179` IPv4, `[::]:179` IPv6 with `IPV6_V6ONLY=true`); `tokio::select!` on two listeners; Containerlab topology with IPv6-addressed FRR peer; end-to-end route exchange verified in both directions; FIB installation confirmed via `ip -6 route`.

**Addresses:** IPv6 peer transport (P1), Containerlab lab validation (P1)

**Avoids:** TCP-MD5 and IPv6 peer confusion (TCP-MD5 for IPv6 is deferred; `peer_manager.rs` must short-circuit MD5 for `IpAddr::V6` peer addresses and use plain `TcpStream::connect()`)

### Phase Ordering Rationale

- Codec before RIB: `MpReachNlri`/`MpUnreachNlri` are the typed carriers that RibManager inspects — without them, there is nothing to dispatch on. The codec is fully self-contained and unit-testable first.
- Capability before RIB: the `peer_supports_ipv6_unicast` flag that RibManager reads is set during capability negotiation. The gating logic must exist before the RIB dispatches IPv6 updates.
- RIB before FIB: `FibCommand::SyncV6` carries a `LocRibV6` snapshot — the FIB phase requires the V6 RIB to produce snapshots to diff against.
- Policy alongside or after RIB: `PrefixListEntry` uses `IpNetwork` as the consumer type, which requires `RouteV6` to exist first.
- Transport last: peering sessions are the integration test vehicle — all processing layers must be correct before the end-to-end test is meaningful.

### Research Flags

Phases with well-documented patterns (skip `research-phase` during planning):
- **Phase 1 (Wire Codec):** RFC 4760 and RFC 2545 are authoritative and unambiguous. Codec patterns verified against actual codebase (`parse_update`, `encode_attribute`). Implementation strategy fully specified in ARCHITECTURE.md.
- **Phase 3 (IPv6 RIB):** Parallel table pattern is explicitly recommended by all 4 research files. `RouteV6` struct is fully specified in ARCHITECTURE.md with all fields named.
- **Phase 5 (FIB):** `rtnetlink 0.20` API confirmed from docs.rs source. `RouteMessageBuilder<Ipv6Addr>` method names are documented in STACK.md with exact call signatures.

Phases that may benefit from a quick pre-phase check:
- **Phase 6 (Transport + Lab):** Containerlab IPv6 topology configuration for FRR `neighbor X activate` under `address-family ipv6 unicast` and BIRD `channel ipv6` syntax may benefit from a reference pass. The open FRR issue #16198 (RR imposing link-local next-hop despite `next-hop unchanged`) may affect lab behavior if a route reflector topology is used.
- **Phase 4 (Policy):** Verify that `serde`'s `IpNetwork` deserialization from TOML string (`"2001:db8::/32"`) works with the existing config pipeline before committing to the type change.

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | All crates verified against docs.rs source; `RouteMessageBuilder<Ipv6Addr>` confirmed in rtnetlink builder source; zero new dependencies confirmed by codebase read |
| Features | HIGH | RFC references verified from rfc-editor.org and datatracker.ietf.org; FRR and BIRD behavior cross-checked against official docs and real issue tracker entries with issue numbers |
| Architecture | HIGH | Built from direct codebase reading of all affected modules; component boundaries and change types specified at function and struct level with exact names |
| Pitfalls | HIGH | Pitfalls sourced from actual FRR issue tracker entries (#4940, #6259, #16198) and RFC text; each has concrete warning signs, unit-test verification strategies, and recovery steps |

**Overall confidence:** HIGH

### Gaps to Address

- **Interface index resolution for link-local next-hops:** The interface index needed for `RTA_OIF` must be resolved at runtime (queried from the kernel interface table for the peer-facing interface). The exact rtnetlink call sequence for interface index lookup is not specified in the research files — this needs a quick implementation spike in Phase 5.

- **TCP-MD5 and IPv6 peer short-circuit:** The research explicitly defers TCP-MD5 for IPv6 peers. `tcp_md5.rs` currently guards against IPv6 with an error return. The `peer_manager.rs` dispatch logic must short-circuit MD5 for `IpAddr::V6` peer addresses and use plain `TcpStream::connect()` — this is documented as a known gap, not a blocker.

- **TOML config backward compatibility:** Changing `PeerConfig::address` from `Ipv4Addr` to `IpAddr` and `PrefixListEntry::prefix` from `Ipv4Network` to `IpNetwork` affects TOML deserialization. Existing IPv4 TOML config files should parse without change (IPv4 address strings are valid `IpAddr`), but this needs a test with real config fixtures before merging Phases 4 and 6.

- **FRR dual-stack behavior in lab:** FRR defaults to advertising both AFI=1/SAFI=1 and AFI=2/SAFI=1 when an IPv6 address family is configured. If the lab FRR peer sends IPv4 NLRI over the IPv6 TCP session, the router must dispatch that correctly to the IPv4 RIB. This is a P2 feature (dual-stack) but may appear uninvited in the P1 lab integration — the RibManager must handle `UpdateReceived` that contains both traditional IPv4 NLRI and `MpReachNlri` for IPv6 on the same session.

## Sources

### Primary (HIGH confidence)
- [RFC 4760 — Multiprotocol Extensions for BGP-4](https://www.rfc-editor.org/rfc/rfc4760) — MP_REACH_NLRI and MP_UNREACH_NLRI wire format; AFI/SAFI values; capability code 1 format; silent ignore of unknown AFI/SAFI
- [RFC 2545 — Use of BGP-4 Multiprotocol Extensions for IPv6](https://www.rfc-editor.org/rfc/rfc2545) — 16 vs 32 byte next-hop rules; link-local inclusion conditions; iBGP stripping permission
- [RFC 4724 — Graceful Restart Mechanism for BGP](https://datatracker.ietf.org/doc/html/rfc4724) — IPv6 EoR marker format per AFI/SAFI; per-AFI GR capability format; EoR send obligation
- [RFC 4271 — BGP-4](https://www.rfc-editor.org/rfc/rfc4271) — §3.2 per-AFI RIB model; §4.3 IPv4 unicast NLRI in legacy fields (not MP)
- [rtnetlink 0.20 RouteMessageBuilder source](https://docs.rs/rtnetlink/latest/src/rtnetlink/route/builder.rs.html) — confirms `impl RouteMessageBuilder<Ipv6Addr>` with `destination_prefix`, `gateway`, `AddressFamily::Inet6`
- [ipnetwork 0.20 docs](https://docs.rs/ipnetwork/0.20.0/ipnetwork/) — confirms `Ipv6Network`, `IpNetwork` enum present at 0.20
- [iptrie 0.11 docs](https://docs.rs/iptrie/latest/iptrie/) — confirms `Ipv6RTrieMap`, `Ipv6LCTrieMap`, `Ipv6Prefix` available; tested with 175k+ real IPv6 prefixes
- Codebase direct reading — `src/bgp/`, `src/rib/`, `src/fib/`, `src/policy/`, `src/config/`, `src/peer_manager.rs`, `src/session.rs`, `src/tcp_md5.rs`

### Secondary (MEDIUM–HIGH confidence)
- [FRR issue #4940](https://github.com/FRRouting/frr/issues/4940) — confirmed `::` placeholder root cause for link-local next-hop sessions
- [FRR issue #6259](https://github.com/FRRouting/frr/issues/6259) — confirmed `:: / fe80::X` pattern and fix commit 0355b41; BIRD uses same encoding
- [FRR issue #16198](https://github.com/FRRouting/frr/issues/16198) — open issue; RR imposes link-local next-hop despite `next-hop unchanged`; affects RR topology lab testing
- [FRR BGP documentation](https://docs.frrouting.org/en/latest/bgp.html) — `address-family ipv6 unicast`; neighbor activation; `next-hop prefer-global` behavior
- [BGP Labs: Configure BGP for IPv6](https://bgplabs.net/basic/4-ipv6/) — FRR configuration patterns; address-family activation model
- [rtnetlink(7) Linux manual](https://man7.org/linux/man-pages/man7/rtnetlink.7.html) — `RTA_OIF` requirement for link-local next-hop routes

---
*Research completed: 2026-03-22*
*Ready for roadmap: yes*
