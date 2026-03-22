# Pitfalls Research

**Domain:** Adding IPv6 Unicast MP-BGP (RFC 4760) to existing IPv4-only BGP implementation in Rust
**Researched:** 2026-03-22
**Confidence:** HIGH (RFC text verified, codebase inspected directly, FRR/BIRD issue tracker reviewed)

---

## Critical Pitfalls

### Pitfall 1: Route Type Hardcoded to Ipv4Network Throughout the Stack

**What goes wrong:**
`Route` in `rib/types.rs` has `prefix: Ipv4Network`. `ParsedUpdate` has `withdrawn: Vec<Ipv4Network>` and `nlri: Vec<Ipv4Network>`. The RIB manager, AdjRibIn, LocRib, AdjRibOut, and all FIB plumbing pass `Ipv4Network` directly. The natural impulse is to add `prefix6: Option<Ipv6Network>` alongside the existing field rather than change the type, because changing `prefix: Ipv4Network` to an enum breaks dozens of callsites simultaneously. This produces a split-brain route model — policy, path selection, and FIB sync all need conditional branches at every callsite, and those branches will be missed silently.

**Why it happens:**
Changing a heavily-used struct field creates a large compile-error surface. Developers defer the refactor and bolt on a second field instead, which compiles quickly but corrupts correctness downstream.

**How to avoid:**
Introduce `IpPrefix` (or use `ipnet::IpNet`) as the canonical prefix type before writing any RFC 4760 parsing code. Change `Route::prefix` to `IpNet` and fix all compile errors in one pass. The compiler enforces exhaustive handling at every callsite — this is the correct forcing function. Do not skip this refactor. Every subsequent pitfall is harder to catch when the type system is inconsistent. Similarly, structure RIB tables as `HashMap<AfiSafi, HashMap<IpNet, Route>>` or as separate typed inner tables — never a single `HashMap<IpNet, Route>` mixing both address families, which would corrupt the BGP decision process by comparing IPv4 and IPv6 routes against each other.

**Warning signs:**
- Any `Option<Ipv6Network>` field added alongside an existing `Ipv4Network` field in `Route`
- Policy match code has `if let IpAddr::V4` branches that silently skip IPv6 routes
- FIB sync only installs routes when `next_hop()` returns `Some(Ipv4Addr)` — IPv6 routes silently dropped

**Phase to address:**
Type system refactor phase — must be the first phase before any RFC 4760 parsing work begins. All subsequent phases depend on this being correct.

---

### Pitfall 2: IPv6 Next-Hop Length Encoding — 16 vs 32 Bytes

**What goes wrong:**
RFC 2545 §3 specifies that the `Length of Next Hop Network Address` field in `MP_REACH_NLRI` is **16 bytes when only a global address is present**, and **32 bytes when a global address is followed by a link-local address**. Implementations frequently:
- Always send 32 bytes by appending `::` (all-zeros) as a dummy link-local when no link-local address exists — FRR interprets `::` as the primary next-hop and installs an unresolvable route, causing continuous session flapping (FRR issue #4940).
- Always send 16 bytes even when a valid link-local exists and the peer is directly connected — the peer cannot resolve the next-hop on a shared link.
- Send 32 bytes with link-local first and global second (wrong order) — RFC 2545 mandates global address first, link-local second.

**Why it happens:**
RFC 4760 does not specify next-hop format for IPv6 — it delegates to AFI-specific documents. RFC 2545 is a separate RFC that implementors miss. The field is raw bytes with no type tag, so a wrong length parses without error and produces subtle routing failures rather than hard parse errors.

**How to avoid:**
Implement next-hop encoding as a dedicated function with explicit cases:
1. eBGP direct peer on shared link: emit 32 bytes (global address of outgoing interface followed by link-local address of outgoing interface).
2. iBGP or multihop eBGP: emit 16 bytes (global only; RFC 2545 §3 permits stripping link-local for internal peers).
3. Never emit `::` as a filler — if no link-local is available on the interface, emit 16 bytes with the global address only.

When parsing received `MP_REACH_NLRI`: if length is 32 and the first 16 bytes are `::`, treat the second 16 bytes (bytes 16–31) as the link-local next-hop — this is the FRR and BIRD pattern for link-local-only sessions (see Pitfall 8).

**Warning signs:**
- FRR logs showing next-hop `::` on received routes from our router
- BGP sessions continuously flapping after the first UPDATE exchange
- `ip -6 route` shows routes with next-hop `::` not installed

**Phase to address:**
MP_REACH_NLRI encode/decode phase. Must be tested with both 16-byte and 32-byte next-hop cases before any interop testing.

---

### Pitfall 3: Sending NEXT_HOP Attribute (Type Code 3) for IPv6 Routes

**What goes wrong:**
The traditional BGP NEXT_HOP attribute (type code 3) encodes a 4-byte IPv4 address. For IPv6 routes, the next-hop must be carried inside `MP_REACH_NLRI`, not as a separate NEXT_HOP attribute. RFC 4760 §5 is explicit: "An UPDATE message that carries no NLRI, other than the one encoded in the MP_REACH_NLRI attribute, SHOULD NOT carry the NEXT_HOP attribute."

The current codebase encodes `PathAttribute::NextHop(Ipv4Addr)` as exactly 4 bytes in `encode_attribute`. If the type refactor widens this to `PathAttribute::NextHop(IpAddr)` without a corresponding encoder update, the IPv6 path will either truncate the 16-byte address or panic. Alternatively, if a developer models IPv6 next-hops as `PathAttribute::NextHop(IpAddr::V6(...))` and emits them as type-3 with 16 bytes, peers send a NOTIFICATION for attribute length error.

**Why it happens:**
`PathAttribute::NextHop` is the existing next-hop variant. After the type widening to `IpAddr`, it looks natural to reuse it for IPv6 — but the wire encoding rules are fundamentally different.

**How to avoid:**
Keep `PathAttribute::NextHop(Ipv4Addr)` as the IPv4-only traditional next-hop (type code 3). Introduce a separate `PathAttribute::MpReachNlri { afi, safi, next_hop_global, next_hop_ll, prefixes }` variant for the multiprotocol case. The encoder for `MpReachNlri` must never produce a type-3 attribute. When building an UPDATE for an IPv6 prefix, suppress the NEXT_HOP attribute entirely and encode all next-hop information inside `MpReachNlri`.

**Warning signs:**
- Peers sending `NOTIFICATION: UPDATE Message Error / Attribute Length Error` immediately after the first UPDATE
- Wireshark showing type-code 3 attribute with 16-byte value
- Unit test for `encode_attribute(PathAttribute::NextHop(...))` panics or produces wrong length for IPv6

**Phase to address:**
MP_REACH_NLRI encode/decode phase. Must be verified by inspecting raw wire bytes in unit tests, not just by testing that parse round-trips.

---

### Pitfall 4: Traditional NLRI Field and MP_REACH_NLRI Carry Different Address Families

**What goes wrong:**
The current UPDATE parser places IPv4 NLRI in the fixed `nlri` field at the end of the UPDATE message body. When IPv6 NLRI appears inside `MP_REACH_NLRI`, it is a path attribute in the attribute list, not in the fixed NLRI position. If IPv6 NLRI is parsed out of `MP_REACH_NLRI` and appended to the same `parsed.nlri: Vec<IpNet>` that holds IPv4 prefixes, both address families are intermixed in the same Vec — breaking RIB dispatch and policy evaluation.

RFC 4760 also states: "An UPDATE message SHOULD NOT include the same address prefix (of the same AFI/SAFI) in more than one of the following fields." So `withdrawn` from `MP_UNREACH_NLRI` must not be merged with IPv4 withdrawals from the fixed withdrawn field either.

**Why it happens:**
After widening `ParsedUpdate.nlri` from `Vec<Ipv4Network>` to `Vec<IpNet>`, both IPv4 and IPv6 prefixes fit in the same container. The data appears correct for storage but the downstream dispatch (which per-AFI/SAFI table does this prefix go into?) is missing.

**How to avoid:**
`ParsedUpdate` must track NLRI and withdrawals per-AFI/SAFI. The cleanest model: add `mp_reach: Option<MpReachNlri>` and `mp_unreach: Option<MpUnreachNlri>` fields alongside the existing IPv4 fields. The RIB manager dispatches into the correct per-family RIB table based on AFI/SAFI from each field, never mixing the two address families in a single container.

**Warning signs:**
- RIB contains `IpNet::V4` and `IpNet::V6` prefixes in the same HashMap without AFI/SAFI discrimination
- Policy prefix-list matching silently skips IPv6 prefixes (IPv4 prefix-list entry never contains an IPv6 network)
- Decision process compares IPv4 routes against IPv6 routes when looking up all routes for a peer

**Phase to address:**
UPDATE parser refactor phase. The `ParsedUpdate` struct shape determines correctness of everything downstream.

---

### Pitfall 5: End-of-RIB Marker Format for IPv6 is Not an Empty UPDATE

**What goes wrong:**
The IPv4 End-of-RIB marker is an UPDATE message with zero withdrawn routes, zero path attribute length, and zero NLRI — a minimal 23-byte BGP message (19-byte header + 4-byte body). The current RIB manager detects EoR by checking for an empty `ParsedUpdate` (empty withdrawn, empty attributes, empty NLRI).

For non-IPv4 AFI/SAFI (including IPv6 AFI=2/SAFI=1), RFC 4724 §2 defines the EoR marker as an UPDATE containing **only an `MP_UNREACH_NLRI` attribute with AFI/SAFI set but with no withdrawn routes**. This is an UPDATE with one path attribute (`MP_UNREACH_NLRI`, 3-byte value: AFI+SAFI with empty route list), and non-empty `attributes`. The existing EoR detection code (`withdrawn.is_empty() && attributes.is_empty() && nlri.is_empty()`) will **never recognize IPv6 EoR** because `attributes` is not empty.

The GR helper in `RibManager` uses an `EorReceived` command dispatched from the session layer. If the session layer does not recognize the IPv6 EoR pattern, the stalepath timer never stops and all GR-retained IPv6 routes are eventually flushed as stale even though the peer has converged.

**Why it happens:**
IPv4 EoR and IPv6 EoR have fundamentally different wire formats. RFC 4724 alone does not make this obvious — the reader must cross-reference RFC 4760's withdrawal encoding for non-IPv4 families to understand why `MP_UNREACH_NLRI` with no routes is the EoR signal for IPv6.

**How to avoid:**
EoR detection must be per-AFI/SAFI. Add a dedicated check: if an UPDATE contains only `MP_UNREACH_NLRI` with AFI=2/SAFI=1 and an empty withdrawn routes list, that is the IPv6 EoR. The session layer must dispatch `EorReceived { peer, afi: 2, safi: 1 }` with AFI/SAFI context. The GR state machine must track EoR per-family — receiving IPv4 EoR does not mean IPv6 has converged.

Send IPv6 EoR on session establishment after the full IPv6 RIB has been advertised: emit an UPDATE with only `MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] }`.

**Warning signs:**
- GR stalepath timer fires and flushes IPv6 routes even after peer has re-established and converged
- FRR logs "End-of-RIB not received for IPv6 unicast" even though our implementation sent an UPDATE
- Existing GR tests that check for empty-UPDATE EoR pass, but IPv6 GR convergence never completes in integration tests

**Phase to address:**
GR integration phase for IPv6. The EoR send/detect logic must be verified with unit tests using raw UPDATE bytes before any GR interop test.

---

### Pitfall 6: GR Capability Must List IPv6 AFI/SAFI in the per-AFI Bitmap

**What goes wrong:**
The Graceful Restart capability (code 64) in `capabilities.rs` currently encodes `afis: vec![(1, 1, false)]` — IPv4 unicast only. When IPv6 support is added, the GR capability must also include `(2, 1, false)` (or `true` if forwarding state is preserved). A peer that negotiates IPv6 but does not see `(2, 1, ...)` in the GR capability will not retain stale IPv6 routes during restarts — even if the peer itself supports GR for IPv6. RFC 4724 §3 requires the GR capability to enumerate every AFI/SAFI for which the speaker wants stale-route retention.

**Why it happens:**
The capability encoding in `encode_capabilities` currently uses a hardcoded AFI/SAFI list. When adding IPv6, developers update the MP Extensions capability (code 1) to advertise AFI=2/SAFI=1 but forget to also update the GR capability's per-AFI list. The two lists must be kept in sync.

**How to avoid:**
GR capability generation must derive its AFI/SAFI list from the configured address families — the same list used for MP Extensions capabilities. When IPv6 unicast is configured, both `Capability::MultiprotocolExtensions { afi: 2, safi: 1 }` and `(2, 1, forwarding_preserved)` in `Capability::GracefulRestart.afis` must be emitted in the same OPEN. Add a test that verifies the encoded OPEN contains matching AFI/SAFI entries across both capability types.

**Warning signs:**
- FRR logs "peer does not support graceful restart for IPv6 unicast"
- IPv6 stale routes are immediately flushed on session drop even though IPv4 routes are retained
- The GR capability in a Wireshark capture shows only `(1, 1, ...)` in its AFI list

**Phase to address:**
Capability advertisement phase (OPEN message encoding), which must happen before the GR interop test phase.

---

### Pitfall 7: IPv6 Link-Local Next-Hop Requires Interface Index in Netlink

**What goes wrong:**
When installing an IPv6 route via `rtnetlink` with a link-local (`fe80::/10`) next-hop, the Linux kernel requires the outgoing interface index (`RTA_OIF`) in addition to `RTA_GATEWAY`. Link-local addresses are scoped to a single link; without `RTA_OIF` the kernel cannot determine which interface to use and rejects the route with `ENODEV` or `EINVAL`.

The current `NetlinkFib::add_route` uses `RouteMessageBuilder::<Ipv4Addr>` and does not set an interface index — IPv4 routes with global next-hops do not require it. IPv6 routes with link-local next-hops always require it.

**Why it happens:**
The IPv4 FIB path never encountered interface-scoped next-hops. The `RouteMessageBuilder` API for IPv6 is distinct from IPv4 — using the wrong type parameter (`Ipv4Addr` instead of `Ipv6Addr`) silently produces an `RTM_NEWROUTE` for the wrong address family.

**How to avoid:**
Add a separate `NetlinkFib` method for IPv6 routes (or make the existing method polymorphic) that:
1. Uses `RouteMessageBuilder::<Ipv6Addr>` to produce `AF_INET6` netlink messages.
2. Sets the destination prefix length from the IPv6 prefix.
3. Sets `RTA_GATEWAY` to the next-hop IPv6 address.
4. Sets `RTA_OIF` (output interface index) whenever the next-hop is link-local (`fe80::/10`) — resolved by querying the interface table for the interface whose link-local address matches the next-hop or the interface on which the peer is reachable.

**Warning signs:**
- `rtnetlink` `add_route` returning `ENODEV` or `EINVAL` for IPv6 routes with link-local gateway
- `ip -6 route` shows no BGP routes installed even though the router received and selected them
- Routes with global IPv6 next-hops install correctly but routes with link-local next-hops fail silently

**Phase to address:**
IPv6 FIB sync phase.

---

### Pitfall 8: FRR and BIRD Send `:: / fe80::X` in MP_REACH_NLRI for Link-Local Sessions

**What goes wrong:**
When both peers are connected via IPv6 link-local addresses (`fe80::/10`), FRR sends two next-hop entries in `MP_REACH_NLRI`: `:: / fe80::peer-ll` (32-byte encoding, global field all-zeros, followed by the link-local). An implementation that reads the first 16 bytes as the primary next-hop and uses `::` for route installation produces unresolvable routes. This is exactly the root cause of FRR issue #4940 (also manifests as FRR issue #6259 for BIRD-to-FRR peering).

BIRD uses the same pattern for link-local-only sessions: `:: / fe80::X`. This is technically consistent with RFC 2545 — when a peer has no global IPv6 address on the peering interface, there is no global address to advertise, so the global slot is zeroed. An implementation must explicitly handle this case.

**Why it happens:**
The parser reads next-hop length = 32, reads bytes 0–15 as the primary address, and uses that without checking if it is the unspecified address. There is no hard parse error — `::` is a valid IPv6 address — but it is unresolvable as a route gateway.

**How to avoid:**
In the `MP_REACH_NLRI` next-hop parser: if length is 32 and the first 16 bytes are all-zeros (`Ipv6Addr::UNSPECIFIED`), treat the second 16 bytes (bytes 16–31) as the effective next-hop (the link-local address) and use that for route resolution. If the effective next-hop is link-local, the FIB install must include the correct `RTA_OIF` (Pitfall 7). Add a unit test with the `:: / fe80::X` encoded 32-byte next-hop.

**Warning signs:**
- Received IPv6 routes show next-hop `::` in the RIB when peering over link-local
- Routes are selected as best but not installed in FIB (kernel rejects `::` as gateway)
- FRR/BIRD peers show routes as `valid` on their side but our router cannot resolve the next-hop

**Phase to address:**
MP_REACH_NLRI decode phase. Add a dedicated unit test before any integration testing.

---

### Pitfall 9: Policy Engine Assumes IPv4 — Prefix Lists and Route Maps Silently Skip IPv6

**What goes wrong:**
`prefix_list.rs` uses `Ipv4Network` throughout. The `entry_matches` function calls `entry.prefix.contains(candidate.network())` where both are `Ipv4Network`. After the type refactor widens `route.prefix` to `IpNet`, if `PrefixListEntry::prefix` is also widened to `IpNet` but the containment check is not updated, IPv6 candidate prefixes are silently compared against IPv4 prefix-list entries. `IpNet::V4(...)` never contains `IpNet::V6(...)` — the result is always false, causing an implicit deny for every IPv6 route regardless of policy configuration.

`route_map.rs` has `MatchClause::PrefixList` which calls `evaluate_prefix_list`. After the type widening, every IPv6 route fails every IPv4 prefix-list match and gets dropped silently.

`SetAction` that modifies next-hop currently works with `Ipv4Addr`. A route-map set next-hop action for an IPv6 route must target `Ipv6Addr` and encode into `MpReachNlri`, not the type-3 NEXT_HOP attribute (see Pitfall 3).

**Why it happens:**
The policy engine was designed exclusively for IPv4. The types compile correctly after widening but the runtime containment logic is wrong. There is no compile-time error.

**How to avoid:**
After the type refactor, ensure `entry_matches` explicitly checks that the candidate and entry prefix are the same address family before attempting containment. IPv4 prefix-list entries must never match IPv6 prefixes and vice versa. Add explicit unit tests:
- IPv6 prefix-list entry matches IPv6 candidate with correct prefix length
- IPv4 prefix-list entry does not match an IPv6 candidate
- IPv6 candidate is not silently denied by a policy that only has IPv4 entries

**Warning signs:**
- All IPv6 routes are filtered out even with a permissive policy configuration
- `get_loc_rib` shows no IPv6 routes despite the peer advertising them
- Adding an explicit `permit ::/0 le 128` prefix-list entry suddenly allows all IPv6 routes — confirming the silent deny was a bug, not policy

**Phase to address:**
Policy engine adaptation phase, after the type system refactor and before integration tests.

---

### Pitfall 10: Multiprotocol Capability Negotiation — Not Gating IPv6 Route Exchange

**What goes wrong:**
The MP Extensions capability (code 1) is advertised in the OPEN message, but the session layer and RIB manager must also check whether the negotiated set of capabilities for a given peer actually includes `MultiprotocolExtensions { afi: 2, safi: 1 }` before sending or accepting IPv6 NLRI. If a peer does not advertise IPv6 capability in its OPEN but our router sends `MP_REACH_NLRI` for IPv6 prefixes anyway, the peer will send a NOTIFICATION (unsupported capability) or simply ignore the attribute — depending on implementation.

The current `PeerInfo` struct tracks `peer_supports_route_refresh`, `peer_supports_gr`, etc. There is no `peer_ipv6_unicast: bool` field, so there is currently no place to record whether the peer negotiated IPv6.

**Why it happens:**
During development, both ends of the lab peering are configured to support IPv6, so the capability is always present and the gate is never tested. The missing gate is invisible until a peer that only supports IPv4 connects and receives unexpected IPv6 UPDATEs.

**How to avoid:**
Add `peer_negotiated_afis: HashSet<(u16, u8)>` to `PeerInfo`. Parse the peer's OPEN capabilities and populate this set. Before sending any `MP_REACH_NLRI` for a given AFI/SAFI, check that the peer has negotiated that AFI/SAFI. Before processing received `MP_REACH_NLRI`, verify the AFI/SAFI was negotiated in the OPEN exchange. Add a unit test where a peer OPEN does not include IPv6 capability and verify that no IPv6 UPDATE is sent.

**Warning signs:**
- An IPv4-only peer receives MP_REACH_NLRI attributes and logs an error
- Our router receives IPv6 routes from a peer that did not advertise IPv6 capability in its OPEN and installs them anyway
- Lab tests always pass because both ends are configured identically; production asymmetry is not tested

**Phase to address:**
Capability negotiation phase (OPEN message processing) — must be part of the same phase as MP Extensions capability advertisement.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| `Option<Ipv6Network>` alongside `prefix: Ipv4Network` in `Route` | Avoids large compile-time churn | Every consumer needs dual-family branches; policy and FIB paths will miss IPv6 silently | Never — do the type refactor first |
| Single `HashMap<IpNet, Route>` for both IPv4 and IPv6 | Single code path for get/insert | Decision process corrupts by comparing routes across address families | Never for production code |
| Always send 32-byte next-hop with `::` placeholder | Simpler encoder (one code path) | FRR interprets `::` as primary next-hop; session flaps | Never |
| Skip link-local next-hop entirely, only support global | Avoids `RTA_OIF` complexity | Cannot peer over link-local (FRR default for unnumbered IPv6 neighbors) | Only if lab topology always uses global IPv6 peering and this is documented |
| Emit IPv6 EoR as empty UPDATE (IPv4 format) | Reuses existing EoR send path | Peers do not recognize it as IPv6 EoR; GR stalepath timer fires; IPv6 routes flushed | Never |
| Not gating IPv6 UPDATE send on negotiated capability | One less per-peer state flag | IPv4-only peers receive unexpected MP_REACH_NLRI; potential NOTIFICATION | Only in a fully controlled lab where all peers are known IPv6-capable |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| FRR IPv6 peer | Not advertising MP Extensions capability (AFI=2, SAFI=1) in OPEN — FRR establishes session but refuses to exchange IPv6 routes | Advertise `MultiprotocolExtensions { afi: 2, safi: 1 }` in OPEN capabilities |
| FRR link-local peering | FRR sends `::` as global placeholder when the interface has no global IPv6 address; implementation uses `::` as the next-hop | Parse 32-byte next-hop: if first 16 bytes == `::`, use bytes 16–31 as the effective link-local next-hop |
| BIRD IPv6 peer | BIRD also sends `:: / fe80::X` for link-local-only sessions; additionally BIRD validates that received `MP_REACH_NLRI` contains a non-zero next-hop or silently drops the route | Same `::` fallback logic as FRR; verify global address is non-zero when length is 16 |
| FRR route reflection with IPv6 | FRR RR imposes its own link-local as second next-hop even with `next-hop unchanged` configured (FRR issue #16198) | Do not rely on `next-hop unchanged` for IPv6 in RR scenarios; validate with packet capture |
| Containerlab IPv6 transport | BGP TCP session running over an IPv6 address does not imply IPv6 AFI/SAFI is negotiated — the session can carry IPv4 routes over an IPv6 TCP connection | Configure address families explicitly; the TCP peering address and the BGP address family are independent |
| FRR unnumbered IPv6 BGP | FRR defaults to link-local peering for IPv6 neighbors configured without an explicit peer address | Expect link-local `fe80::` as the TCP source address; configure FRR with `neighbor <peer> interface` if needed |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| Linear scan in `evaluate_prefix_list` for IPv6 | CPU spike during bulk IPv6 route receipt | Acceptable at lab scale; document as known limitation | Beyond ~10K IPv6 prefixes received in bulk |
| Cloning `Vec<PathAttribute>` including large `MpReachNlri` | High heap allocation during UPDATE processing | Keep `MP_REACH_NLRI` as a borrowed slice during parsing; only clone for RIB storage | Large NLRI lists in bulk downloads |
| Per-route FIB install for IPv6 (no batching) | FIB install latency grows linearly with route count | Acceptable for v2.1 lab scale; batch RTM_NEWROUTE in future | Full DFZ-scale: ~900K IPv6 prefixes |

---

## "Looks Done But Isn't" Checklist

- [ ] **MP_REACH_NLRI parsing:** Handles both 16-byte (global-only) and 32-byte (global+link-local) next-hop lengths — verified with unit tests covering both cases and the `:: / fe80::X` BIRD/FRR pattern.
- [ ] **MP_UNREACH_NLRI:** Correctly parsed and populates the IPv6 withdrawal path through Adj-RIB-In and Loc-RIB; IPv4 withdrawals are not accidentally processed as IPv6 withdrawals or vice versa.
- [ ] **End-of-RIB detection:** IPv6 EoR (MP_UNREACH_NLRI with AFI=2/SAFI=1 and empty withdrawn list) is recognized as EoR and dispatched to the GR state machine with correct AFI/SAFI context.
- [ ] **End-of-RIB send:** After the full IPv6 RIB is advertised on session establishment, an UPDATE with `MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] }` is sent.
- [ ] **GR capability:** Encoded OPEN includes `(2, 1, forwarding_preserved)` in the GR capability's per-AFI list whenever IPv6 is configured.
- [ ] **Netlink FIB:** IPv6 routes are installed using `AF_INET6` `RTM_NEWROUTE` messages via `RouteMessageBuilder::<Ipv6Addr>`; link-local next-hops include `RTA_OIF`.
- [ ] **Policy engine:** Prefix-list entries with IPv4 base prefixes do not match IPv6 candidate prefixes; IPv6 prefix-list entries are parseable from configuration and match correctly.
- [ ] **NEXT_HOP attribute (type 3):** Never emitted for IPv6 routes; `MP_REACH_NLRI` carries all IPv6 next-hop information.
- [ ] **Traditional NLRI field:** IPv6 prefixes never appear in the fixed-position NLRI field of a transmitted UPDATE — only in `MP_REACH_NLRI`.
- [ ] **Capability gating:** Session only exchanges IPv6 routes when both peers have advertised `MultiprotocolExtensions { afi: 2, safi: 1 }` in their OPEN messages.
- [ ] **RIB table separation:** IPv4 and IPv6 routes are stored in separate per-AFI/SAFI tables; no single `HashMap<IpNet, Route>` mixes both families.

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| `Ipv4Network` hardcoding throughout stack | HIGH | Type refactor: replace `Ipv4Network` with `IpNet` at `Route::prefix` and `ParsedUpdate` fields; fix all compile errors; verify all existing tests still pass |
| Wrong IPv6 EoR format sent or not recognized | LOW | Fix EoR detection predicate to check for empty `MP_UNREACH_NLRI`; fix EoR send helper to emit `MP_UNREACH_NLRI { afi:2, safi:1, withdrawn:[] }`; add unit tests for both |
| Wrong next-hop length (16 vs 32 bytes) | LOW | Fix next-hop encoder and decoder; add round-trip unit tests for both lengths and `:: / fe80::X` pattern |
| Single RIB table mixing IPv4 and IPv6 | MEDIUM | Introduce per-AFI/SAFI wrapper; migrate existing IPv4 code to use `ipv4_unicast` sub-table; update all callsites |
| FIB install failure for link-local next-hops | LOW | Add `RTA_OIF` to `RouteMessageBuilder::<Ipv6Addr>` path; resolve interface index from the peering session's outgoing interface |
| Policy engine silently dropping all IPv6 routes | LOW | Add address-family guard in `entry_matches` before containment check; add IPv6-specific prefix-list unit tests |
| Type-3 NEXT_HOP sent for IPv6 routes | LOW | Ensure `encode_attribute` for `PathAttribute::NextHop` only handles `Ipv4Addr`; add encoder test that IPv6 prefixes produce `MpReachNlri`, not type-3 |

---

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| Route type hardcoded to `Ipv4Network` | Phase 1 — Type System Refactor | All existing 364 tests pass; `Route::prefix` is `IpNet`; compiler enforces exhaustive match at every callsite |
| Per-AFI/SAFI RIB table mixing | Phase 1 — Type System Refactor | Decision process tests operate on single-family subset; no cross-family comparison reachable |
| 16 vs 32 byte next-hop encoding | Phase 2 — MP_REACH/UNREACH codec | Unit tests for 16-byte, 32-byte, and `:: / fe80::X` cases; round-trip encode→parse |
| Sending NEXT_HOP type-3 for IPv6 | Phase 2 — MP_REACH/UNREACH codec | No type-3 attribute appears in encoded UPDATE for IPv6 prefix (unit test on raw bytes) |
| NLRI field vs MP_REACH coexistence | Phase 2 — UPDATE parser refactor | `ParsedUpdate` has separate IPv4 fields and `mp_reach`/`mp_unreach` fields; unit tests for UPDATE containing both |
| IPv6 EoR wrong format | Phase 3 — GR + EoR for IPv6 | Unit test: parse UPDATE with `MP_UNREACH_NLRI{afi:2,safi:1,withdrawn:[]}` → recognized as EoR for IPv6 |
| GR capability missing IPv6 AFI | Phase 3 — Capability advertisement | Encoded OPEN bytes include `(2, 1, ...)` in GR capability AFI list alongside IPv4 |
| Capability negotiation not gating IPv6 exchange | Phase 2 — Capability negotiation | Unit test: peer OPEN without IPv6 capability → no `MP_REACH_NLRI` sent; peer OPEN with IPv6 → IPv6 UPDATEs sent |
| FRR/BIRD `:: / fe80::X` next-hop pattern | Phase 2 — MP_REACH decoder | Unit test with 32-byte next-hop where first 16 bytes are `::` → effective next-hop is bytes 16–31 |
| Netlink FIB link-local requires `RTA_OIF` | Phase 4 — IPv6 FIB sync | Integration test: IPv6 route with link-local next-hop appears in `ip -6 route` after being selected |
| Policy engine IPv4-only | Phase 4 — Policy adaptation | Unit tests: IPv6 prefix-list entry matches IPv6 routes; IPv4 entries reject IPv6 routes without silent deny |

---

## Sources

- [RFC 4760 — Multiprotocol Extensions for BGP-4](https://www.rfc-editor.org/rfc/rfc4760) (HIGH — authoritative wire format)
- [RFC 2545 — Use of BGP-4 Multiprotocol Extensions for IPv6 Inter-Domain Routing](https://www.rfc-editor.org/rfc/rfc2545) (HIGH — defines 16/32 byte next-hop rule, link-local handling)
- [RFC 4724 — Graceful Restart Mechanism for BGP](https://www.rfc-editor.org/rfc/rfc4724.html) (HIGH — EoR format per AFI/SAFI, per-family GR capability)
- [FRR issue #4940 — BGP sends invalid IPv6 nexthop (all zeros) when link-local address missing](https://github.com/FRRouting/frr/issues/4940) (HIGH — confirmed `::` placeholder root cause)
- [FRR issue #6259 — Routes not learned from BIRD with IPv6 link-local peering](https://github.com/FRRouting/frr/issues/6259) (HIGH — confirmed `:: / fe80::X` pattern and fix commit 0355b41)
- [FRR issue #16198 — RR imposes own link-local as IPv6 next-hop despite next-hop-unchanged](https://github.com/FRRouting/frr/issues/16198) (MEDIUM — open issue, FRR behavior documented)
- [rtnetlink(7) Linux manual](https://man7.org/linux/man-pages/man7/rtnetlink.7.html) (HIGH — `RTA_OIF` requirement for link-local routes)
- Codebase inspection: `src/rib/types.rs`, `src/bgp/update.rs`, `src/fib/netlink.rs`, `src/policy/prefix_list.rs`, `src/bgp/capabilities.rs` (HIGH — direct code review of all affected modules)

---

*Pitfalls research for: OpenRouter v2.1 — IPv6 Unicast MP-BGP (RFC 4760) addition to IPv4-only BGP implementation*
*Researched: 2026-03-22*
