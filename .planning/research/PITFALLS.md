# Pitfalls Research

**Domain:** BGP production readiness — adding 4-byte ASN negotiation, transitive attribute handling, route refresh, and graceful restart to an existing Rust BGP implementation
**Researched:** 2026-03-20
**Confidence:** HIGH (critical pitfalls verified against RFCs, FRR source and issue tracker, production BGP postmortems, and direct code inspection)

---

## Critical Pitfalls

### Pitfall 1: Unknown Optional-Transitive Attributes Must Be Forwarded, Not Rejected

**What goes wrong:**
RFC 4271 §5.1.8 requires that unrecognised optional-transitive attributes MUST be stored and forwarded to other peers with the PARTIAL bit set to 1. The current implementation does the opposite: the unknown-attribute arm in `update.rs` returns `TreatAsWithdraw` for optional-transitive attributes (line 324-325) and `AttributeDiscard` for optional-non-transitive. This means that any UPDATE containing an extended community, large community (RFC 8092 type code 32), AS4_PATH, or any other attribute the implementation does not know about causes the route to be discarded. When FRR or BIRD sends routes with extended communities or large communities that are not in the attribute type list, the routes are silently dropped instead of forwarded.

The `PathAttribute::Unknown` variant and the `encode_attribute` arm for it already exist in `attributes.rs` and `update.rs` respectively — the parser just needs to use them instead of returning an error.

**Why it happens:**
RFC 7606 error handling was implemented for attribute malformation, but the unknown-attribute case was conflated with malformation. Unknown attribute forwarding is a completely separate requirement from malformation handling. The developer correctly prevented session resets on malformed optional attributes but mistakenly also prevented forwarding of well-formed unknown optional-transitive attributes.

**How to avoid:**
In the unknown-attribute match arm, check attribute flags:
- Optional-transitive and well-formed: store as `PathAttribute::Unknown { flags: flags_byte | PARTIAL_BIT, type_code, value }` and continue parsing. Do NOT discard or error.
- Optional-non-transitive and well-formed: silently discard (no error, just skip). This matches current `AttributeDiscard` intent but must NOT propagate as an error — just skip the attribute and continue.
- Well-known (non-optional) and unrecognised: this is a genuine protocol error; session reset is correct.

Also: when re-advertising a route carrying `PathAttribute::Unknown`, the PARTIAL bit in the stored flags must remain set. The encode path already handles this correctly.

**Warning signs:**
- Routes from FRR peers carrying extended communities (e.g., RT communities for VRF) are silently absent from the RIB
- Large community attributes (attribute type 32) cause routes to vanish
- AS4_PATH (type 17) sent by a 2-byte-legacy intermediate peer arrives and is discarded instead of being used for AS path reconstruction
- Any peer attribute type not in the explicit match list silently drops routes

**Phase to address:**
v1.1 Phase 1 (attribute completeness). Fix before any FRR integration testing that involves extended communities or large communities.

---

### Pitfall 2: Adding 4-Byte ASN Capability Negotiation to a System That Assumed 4-Byte

**What goes wrong:**
The current implementation always uses 4-byte ASN encoding in AS_PATH (correct for 4-byte-capable peers) and always puts AS_TRANS in the my_as field of OPEN when local_as > 65535 (correct for old-style peers). However, it does not implement the full RFC 6793 negotiation protocol, which means:

1. **AS4_PATH is never generated when sending to a 2-byte peer.** If the peer does not advertise the 4-byte-ASN capability, the implementation must encode AS_PATH with 2-byte ASNs only (using AS_TRANS for 4-byte ASNs), AND send the full path in AS4_PATH. Currently, the implementation only does the AS_TRANS substitution in my_as but does not generate AS4_PATH for the UPDATE path attributes.

2. **AS4_PATH is never parsed on receive.** When receiving from an intermediate 2-byte speaker that has added AS4_PATH to carry the real 4-byte path, the implementation must reconstruct the full AS_PATH by merging AS_PATH and AS4_PATH per RFC 6793 §4.2.3. Currently the `parse_as_path` function always reads 4-byte values regardless of peer capability, and AS4_PATH (type code 17) is not in the attribute match list, so it falls through to the unknown-attribute handler.

3. **AS4_PATH MUST NOT be sent between two 4-byte-capable speakers.** If the implementation starts storing AS4_PATH as an unknown attribute and blindly re-advertises it to 4-byte peers, it violates RFC 6793 §4.2.2. Some implementations (ExaBGP as documented in issue #353) crash when they receive AS4_PATH on a 4-byte session.

4. **AS4_AGGREGATOR (type code 18) parallels AS4_PATH.** AGGREGATOR encodes a 4-byte ASN as 4 bytes when sent between NEW speakers. When sending to an OLD speaker, the AGGREGATOR uses AS_TRANS and AS4_AGGREGATOR carries the real ASN. The current AGGREGATOR parser always reads 8 bytes (4-byte ASN + 4-byte IP) which is correct for NEW-to-NEW, but the encode path does not handle the case of a 2-byte peer.

**Why it happens:**
Using 2-byte lab ASNs (65001, 65002) makes this issue invisible. The bug only surfaces when: peering with a 2-byte-only speaker, using ASNs > 65535, or receiving routes from an AS path that passed through a 2-byte speaker. Most lab topologies avoid all three conditions.

**How to avoid:**
- Track per-session whether the peer advertised 4-byte-ASN capability (already parsed in `capabilities.rs`; needs to be stored in session state)
- When encoding AS_PATH for a 2-byte peer: write 2-byte ASN values (truncating/using AS_TRANS for large ASNs) and add AS4_PATH with the full 4-byte path if any AS number in the path requires it
- When encoding AS_PATH for a 4-byte peer: write 4-byte ASN values, no AS4_PATH
- On receive: if AS4_PATH (type 17) is present, apply the RFC 6793 §4.2.3 merge algorithm after parsing all attributes
- Never forward AS4_PATH to a 4-byte peer (strip it from the Adj-RIB-Out for those sessions)
- Add AS4_PATH and AS4_AGGREGATOR to the known-attribute type list to avoid the unknown-attribute path

**Warning signs:**
- FRR shows AS 23456 in received AS_PATH instead of the real large ASN
- Loop detection fails (a route is not rejected despite containing your own AS) because the path contains AS_TRANS instead of your real ASN
- AS4_PATH type code 17 reaches the unknown-attribute handler and is discarded
- Session resets from ExaBGP or strict implementations after receiving AS4_PATH on a 4-byte session

**Phase to address:**
v1.1 Phase 1 or Phase 2 (4-byte ASN capability negotiation). Must be addressed before any topology involving ASNs > 65535 or mixed 2-byte/4-byte peers.

---

### Pitfall 3: Route Refresh — Peer Capability Must Be Checked Before Sending

**What goes wrong:**
Route Refresh (RFC 2918) is a negotiated capability (code 2). A ROUTE-REFRESH message MUST NOT be sent to a peer that did not advertise the Route Refresh capability in its OPEN message. If a ROUTE-REFRESH message is sent to a peer that did not negotiate it, the peer treats it as an unknown message type (type 5), which RFC 4271 specifies should result in a NOTIFICATION (Finite State Machine Error) and session reset.

Additionally, when implementing route refresh handling (responding to an inbound ROUTE-REFRESH message), the handler must re-advertise the entire Adj-RIB-Out for the specified AFI/SAFI. If the implementation stores Adj-RIB-Out by peer but does not track which routes were last advertised per-peer per-AFI/SAFI, it cannot correctly fulfill a route refresh request.

A related FRR-specific pitfall documented in FRR issue #16126 (May 2024): FRR's Enhanced Route Refresh (RFC 7313) implementation ties the BoRR/EoRR sequence to the Graceful Restart capability. If your implementation advertises Enhanced Route Refresh capability (code 70) but does NOT advertise Graceful Restart capability, FRR will silently fail to fulfill route refresh requests. The workaround is either: advertise Graceful Restart capability alongside Enhanced Route Refresh, or do not advertise Enhanced Route Refresh (stick to basic RFC 2918).

**Why it happens:**
Route refresh is often tested only with FRR-to-FRR peering where both sides always negotiate the capability. The failure mode (sending refresh to a peer that did not negotiate it) only manifests with legacy or minimal BGP implementations. The Enhanced Route Refresh/Graceful Restart coupling in FRR is a FRR bug, but it affects interoperability.

**How to avoid:**
- Store per-peer negotiated capabilities after OPEN exchange
- Gate ROUTE-REFRESH sends on `peer.capabilities.contains(RouteRefresh)`
- When implementing the ROUTE-REFRESH receive handler, re-advertise the full Adj-RIB-Out for the requested AFI/SAFI
- For v1.1 scope: advertise RFC 2918 Route Refresh capability (code 2) only, not RFC 7313 Enhanced Route Refresh (code 70). This avoids the FRR Graceful Restart coupling pitfall entirely.
- If the ROUTE-REFRESH message format is malformed (wrong AFI/SAFI values), apply RFC 7313 error handling (error code 7), not a generic FSM error

**Warning signs:**
- Session resets from strict peers immediately after sending a ROUTE-REFRESH message
- Routes not refreshed after policy change on FRR side (FRR bug #16126 symptom when Enhanced Route Refresh was negotiated)
- NOTIFICATION with error code 1 (Message Header Error) or 5 (FSM Error) received immediately after ROUTE-REFRESH is sent

**Phase to address:**
v1.1 Phase for route refresh implementation. Do not advertise Enhanced Route Refresh capability until Graceful Restart is also implemented.

---

### Pitfall 4: Graceful Restart Helper Mode Activated Unintentionally by Advertising the Capability

**What goes wrong:**
When your implementation advertises the Graceful Restart capability (RFC 4724 code 64) in its OPEN message, peering implementations (FRR, BIRD, Junos) will attempt to act as Graceful Restart helpers. This means: when your session drops, they will keep your stale routes in their RIB for up to the configured restart timer (default 120 seconds in most implementations). This extends the convergence delay after a session failure from near-zero to 2+ minutes.

As documented in the ipSpace blog (January 2024): "After losing a BGP neighbor, the Graceful Restart procedure keeps BGP routes in the BGP table until the Graceful Restart timer expires, effectively prolonging the convergence process." A simple link failure that should converge in seconds becomes a 2+ minute outage because the helper waits for graceful restart that will never complete.

There are three distinct roles in Graceful Restart:
1. **Restarting speaker**: the router that crashed and is coming back up
2. **Helper/receiving speaker**: keeps stale routes from the restarting speaker
3. **Both**: a router that simultaneously acts as helper for others and restarts itself

If you advertise the capability without fully implementing the restart procedure (sending EoR markers after session re-establishment, clearing stale flag on routes), the helper's stale routes are never cleared and remain until the restart timer expires. This means your peers' RIBs contain stale routes pointing to your router for the entire restart timer duration even after the session re-establishes.

A reported FRR issue (FRR #20995): routes are removed immediately the first time BGP goes down without honoring the GR restart timer, but subsequent down events correctly apply the timer. This FRR bug means your GR implementation may not be consistently helped even when FRR is configured as a helper.

**Why it happens:**
Graceful Restart is complex: there are 4 flags in the capability (Restart State bit, Forwarding State bit, per-AFI preserved flag), an EoR marker mechanism, and two distinct timers (restart timer and stale-routes timer). Developers often advertise the capability to "enable the feature" without implementing the full protocol, causing helper peers to defer convergence indefinitely.

**How to avoid:**
- Do not advertise Graceful Restart capability in v1.1. PROJECT.md already lists it as a v2 concern. Consistent with this, do not add it prematurely.
- If adding GR capability in a future phase: implement the full EoR marker sequence. After re-establishing a session, resend the full Adj-RIB-Out and send an EoR UPDATE (an UPDATE with empty NLRI and empty withdrawn routes) to signal that the restart is complete. If this is not done, the helper holds stale routes forever.
- Implement NOTIFICATION GR (RFC 8538) at the same time as GR: allows GR to activate even when a NOTIFICATION is sent, not just on HOLD TIMER EXPIRED.
- Use BFD for fast failure detection to avoid the helper-mode convergence delay (out of v1.1 scope but important context).

**Warning signs:**
- Peers take 120+ seconds to converge after your session drops (stale routes being held by helper peers)
- Session re-establishes but peer still shows old routes as "stale" 5+ minutes later (EoR marker never sent)
- FRR shows "route stale" in `show bgp neighbors X detail` even after the session is back and routes are re-advertised

**Phase to address:**
v1.1: explicitly do NOT advertise GR capability. If GR is added in v2: implement the full EoR sequence in the same phase, not as an afterthought.

---

### Pitfall 5: PARTIAL Bit Management — Not Set on Forward, Not Preserved on Re-Advertise

**What goes wrong:**
When an implementation receives an unknown optional-transitive attribute and forwards it, RFC 4271 §5.1.8 requires the PARTIAL bit (0x20) to be set in the attribute flags. This signals to downstream peers that the attribute was not understood by at least one router in the path. Two common mistakes:

1. **Not setting PARTIAL bit when forwarding an unknown attribute.** A peer receives an unknown optional-transitive attribute without the PARTIAL bit set. Per RFC 4271, the forwarding router must set the PARTIAL bit. If it does not, a downstream router that understands the attribute cannot tell whether the attribute was validated by all intermediate routers.

2. **Resetting the PARTIAL bit when re-advertising a known attribute.** RFC 4271 explicitly states: "If a recognised transitive optional attribute is passed along to other BGP peers and the Partial bit in the Attribute Flags octet is set to 1 by some previous AS, it is NOT set back to 0 by the current AS." An implementation that strips the PARTIAL bit when processing a known attribute violates this rule. This was a real FRR bug: FRR PR #19065 fixed incorrect stripping of transitive extended communities where the non-transitive check used a bitmask comparison instead of equality, causing valid transitive encapsulation communities (type 0x03) to be stripped.

**Why it happens:**
PARTIAL bit semantics are subtle. Developers focus on attribute values and overlook the flag byte. The encode path often recomputes the flags byte from scratch (e.g., hardcoding `AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE` for known optional-transitive attributes) without preserving the incoming PARTIAL bit. This is correct for routes originating locally, but wrong when re-advertising routes received from peers.

**How to avoid:**
- When storing a received `PathAttribute::Unknown`, preserve the original flags byte including any PARTIAL bit already set, then set the PARTIAL bit: `flags | 0x20`
- When re-advertising any route received from a peer, preserve the original attribute flags for all attributes, not just Unknown ones. The encode path should not unconditionally clear the PARTIAL bit on known attributes.
- One clean approach: store all received attributes with their original flags byte, only recompute flags for attributes that the local router originates (i.e., adds to outgoing routes from its own Adj-RIB-Out policy).
- For well-known attributes (ORIGIN, AS_PATH, NEXT_HOP, LOCAL_PREF): PARTIAL must be 0 (RFC 4271). For optional attributes received from peers: preserve the PARTIAL bit.

**Warning signs:**
- RIPE Atlas tools or route analysis tools report "unexpected PARTIAL bit state" on attributes
- FRR logs warnings about malformed attribute flags on received routes
- Downstream peers that understand extended communities reject routes because the PARTIAL bit is unexpectedly set or cleared

**Phase to address:**
v1.1 Phase 1 (attribute completeness). Fix simultaneously with Pitfall 1 (unknown attribute forwarding). Both concern the same code path in `update.rs` and the flag byte handling in `encode_attribute`.

---

### Pitfall 6: OPEN Optional Parameters Length Overflow (RFC 9072 Not Implemented)

**What goes wrong:**
The BGP OPEN message's optional parameters section has a 1-byte length field in RFC 4271, limiting it to 255 bytes. When many capabilities are advertised (multiprotocol for multiple AFI/SAFIs, 4-byte ASN, route refresh, graceful restart, add-path, enhanced route refresh), the total optional parameters can exceed 255 bytes. RFC 9072 (Extended Optional Parameters Length for BGP OPEN Message) addresses this by using a special parameter type code 255 as a signal to switch to 2-byte length encoding.

If the implementation's `encode_capabilities` in `messages.rs` writes `inner.len() as u8` as the outer parameter length byte (line 97 in capabilities.rs), and `inner` exceeds 255 bytes, the length silently truncates mod 256, corrupting the OPEN message. The peer receives a malformed OPEN and sends NOTIFICATION (Finite State Machine Error or Bad Peer AS), with no diagnostic pointing to the length overflow.

In practice, the v1.1 capability set (4-byte ASN, route refresh, possibly multiprotocol IPv4 unicast) is small enough that 255 bytes is unlikely to be exceeded. However, when testing with FRR which advertises 10+ capabilities by default, the OPEN from FRR may use extended encoding. The decoder must handle both encoding styles.

**Why it happens:**
RFC 9072 is from 2022 and not covered in tutorials or classic BGP books. Developers implementing from RFC 4271 alone have no reason to know about the extended encoding. FRR added RFC 9072 support and may send the extended format when connecting to peers that advertise many AFI/SAFIs.

**How to avoid:**
- In the encode path: if the total capabilities payload exceeds 255 bytes, use the RFC 9072 extended encoding (set parameter type byte to 255, then encode a 2-byte length and the actual parameters starting at the following bytes)
- In the decode path (`parse_capabilities` in `capabilities.rs`): check for parameter type 255. If seen, read the next 2 bytes as the length instead of 1 byte, then continue parsing inner capability TLVs as usual
- For v1.1 scope (few capabilities, small payloads): the encode path likely will not hit the limit. But the decode path MUST handle RFC 9072 format because FRR might send it when advertising many AFI/SAFIs to a peer it views as a full router.

**Warning signs:**
- OPEN decode fails with `Truncated` error from a peer that is known to advertise many capabilities
- `encode_capabilities` returns a length of `0` or a small unexpected number for a large capability set (truncation mod 256)
- FRR OPEN messages fail to parse after adding many AFI/SAFI configurations on the FRR side

**Phase to address:**
v1.1 Phase 1 (capability infrastructure). The decode path fix is low-risk and should be done proactively; the encode path fix only matters if your capability set grows large.

---

## Moderate Pitfalls

### Pitfall 7: Per-Session Capability Tracking Not Propagated to Update Encoding

**What goes wrong:**
After OPEN exchange, capabilities are known. The capability-dependent decisions that must be made per-session include:
- Whether to use 2-byte or 4-byte AS encoding in AS_PATH and AGGREGATOR
- Whether to send a ROUTE-REFRESH message when policy changes
- Whether EoR markers are expected by the peer

The current code parses capabilities during OPEN but the resulting `Vec<Capability>` is stored in `OpenMessage` which lives in FSM state. The update encoder (`encode_update` in `update.rs`) has no access to this per-peer capability context. If sessions are handled by separate tasks (as in the current actor model), capability state must be explicitly threaded from the FSM into the update encoder, otherwise the encoder always uses one encoding style regardless of what was negotiated.

**How to avoid:**
- After OPEN exchange, derive a `NegotiatedCapabilities` struct (or equivalent) from both sides' capabilities
- Pass this struct to all functions that encode or decode UPDATE messages for that peer
- The minimum for v1.1: a `bool peer_supports_4byte_asn` per session that gates AS_PATH encoding style

---

### Pitfall 8: Route Refresh Response Sends Wrong AFI/SAFI Scope

**What goes wrong:**
The ROUTE-REFRESH message carries AFI (2 bytes) and SAFI (1 byte) to indicate which address family the refresh is requested for. A correct implementation refreshes only the Adj-RIB-Out for the requested AFI/SAFI. A common mistake is to re-advertise all routes regardless of the AFI/SAFI in the ROUTE-REFRESH message. In a pure IPv4-unicast deployment this makes no functional difference, but it wastes bandwidth and can confuse peers that expected a scoped refresh. When IPv6 is added in v2, responding to an IPv4 ROUTE-REFRESH with IPv6 routes will cause attribute validation failures on the peer.

**How to avoid:**
- Parse the AFI and SAFI from the ROUTE-REFRESH message body
- Only re-advertise Adj-RIB-Out entries matching the requested AFI/SAFI
- For v1.1 (IPv4 unicast only): AFI=1, SAFI=1. A ROUTE-REFRESH for any other AFI/SAFI can be safely ignored with a debug log

---

### Pitfall 9: Attribute Flag Byte Verification — Flags Must Match Expected Values for Known Attributes

**What goes wrong:**
RFC 4271 specifies exact required flag values for each well-known and optional-transitive attribute. For example:
- ORIGIN (type 1): MUST be well-known mandatory (flags = 0x40, Transitive bit set, Optional bit clear)
- AS_PATH (type 2): well-known mandatory (flags = 0x40)
- COMMUNITY (type 8): optional transitive (flags = 0xC0, both OPTIONAL and TRANSITIVE set)
- MED (type 4): optional non-transitive (flags = 0x80, OPTIONAL set, TRANSITIVE clear)

If a received UPDATE carries ORIGIN with flags = 0xC0 (optional-transitive instead of well-known), should it be accepted? RFC 7606 says that for well-known attributes, unexpected flags constitute a malformed attribute and should trigger the appropriate error action (in many cases TreatAsWithdraw). However, many implementations are lenient and accept well-known attributes with unexpected flags to avoid interoperability issues with legacy implementations.

FRR is lenient. BIRD is stricter. An implementation that is too strict (session reset for any flag mismatch on well-known attributes) will fail against legacy peers. An implementation that is too lenient (ignoring flags entirely) cannot detect the class of attack where a peer sends an ORIGIN attribute with optional-transitive flags to try to get it forwarded as if it were unknown.

**How to avoid:**
- For well-known mandatory attributes (ORIGIN, AS_PATH, NEXT_HOP): validate that the Optional bit is NOT set. If it is, treat as malformed (TreatAsWithdraw per RFC 7606)
- For optional attributes: accept the received flags; do not reject based on PARTIAL bit being set (the route may have passed through a router that did not understand the attribute)
- Do not reject based on flag mismatches for attributes the implementation understands — this is the FRR default behaviour and maintains interoperability

---

### Pitfall 10: AGGREGATOR Attribute Size Ambiguity in Mixed 2-byte/4-byte Environments

**What goes wrong:**
The AGGREGATOR attribute (type 7) encodes ASN + IPv4 address. In a 4-byte-capable peer session, the ASN is 4 bytes, making AGGREGATOR 8 bytes total. In a 2-byte peer session, the ASN is 2 bytes, making AGGREGATOR 6 bytes total. The current parser always expects 8 bytes (`if value.len() != 8`). A route received from a 2-byte speaker carries a 6-byte AGGREGATOR, which the current parser rejects with `AttributeDiscard`.

This means any route that was originated by a router with an AGGREGATOR attribute and passed through a 2-byte intermediate speaker will lose its AGGREGATOR attribute silently when received.

**How to avoid:**
- Accept both 6-byte (2-byte ASN) and 8-byte (4-byte ASN) AGGREGATOR values
- For 6-byte: read first 2 bytes as ASN (zero-extend to u32), last 4 bytes as IPv4
- For 8-byte: read first 4 bytes as ASN, last 4 bytes as IPv4
- When the 4-byte-ASN capability is negotiated: use 8-byte AGGREGATOR exclusively
- When sending to a 2-byte peer: use 6-byte AGGREGATOR with AS_TRANS if ASN > 65535, and send AS4_AGGREGATOR with the real 4-byte ASN

---

## Minor Pitfalls

### Pitfall 11: FRR Enhanced Route Refresh Capability (Code 70) Silently Breaks Route Refresh

**What goes wrong:**
FRR issue #2864 documents that FRR does not support Enhanced Route Refresh Capability (RFC 7313, code 70). If your implementation advertises code 70 and FRR also decides to advertise it, the EoR/BoRR sequence required by RFC 7313 will be sent by your router but FRR may not process it correctly. Additionally, as documented in FRR issue #16126 (2024), FRR ties the BoRR/EoRR response to Graceful Restart capability — if GR capability is absent, FRR silently skips the refresh response.

**Prevention:**
Do not advertise Enhanced Route Refresh capability (code 70) in v1.1. Advertise only standard Route Refresh capability (code 2). This avoids the FRR coupling pitfall entirely.

---

### Pitfall 12: AS4_PATH Forwarded to 4-Byte Peers Causes Session Resets

**What goes wrong:**
RFC 6793 §4.2.2 states: "the new attributes, AS4_PATH and AS4_AGGREGATOR, MUST NOT be carried in an UPDATE message between NEW BGP speakers." If your implementation stores AS4_PATH as an unknown optional-transitive attribute and forwards it to 4-byte peers (which is what the "store and forward unknown transitive" rule would normally do), those 4-byte peers must discard it per RFC 6793, but some implementations (notably older ExaBGP, as documented in ExaBGP issue #353) crash with a parse error when they receive AS4_PATH on a 4-byte session.

**Prevention:**
Explicitly parse AS4_PATH (type code 17) and AS4_AGGREGATOR (type code 18). In the Adj-RIB-Out, strip these attributes before sending to 4-byte peers. Store them for use in AS path reconstruction when received from 2-byte peers.

---

### Pitfall 13: BIRD Strictness on Attribute Ordering and Flags

**What goes wrong:**
BIRD is significantly stricter than FRR about attribute validation. Known divergences from FRR behaviour:
- BIRD validates that well-known mandatory attributes (ORIGIN, AS_PATH, NEXT_HOP) appear with correct flag bytes. An implementation that sends ORIGIN with incorrect flags will be rejected by BIRD but accepted by FRR.
- BIRD validates that NEXT_HOP is present for IPv4 unicast routes with NLRI. FRR is more lenient about missing NEXT_HOP in some edge cases.
- BIRD enforces that AS_PATH is non-empty for eBGP routes. FRR allows an empty AS_PATH in some iBGP scenarios.

If integration tests are conducted only against FRR, bugs in attribute encoding that violate RFC requirements may not be detected until BIRD is added to the topology.

**Prevention:**
Add BIRD to the Containerlab topology alongside FRR. Use BIRD as the strict validator and FRR as the lenient validator. A route that works with FRR but not BIRD is likely violating an RFC requirement that FRR silently tolerates.

---

### Pitfall 14: Stale Capability State After Session Reset

**What goes wrong:**
When a BGP session resets and re-establishes, the capabilities are renegotiated. If the implementation caches negotiated capabilities in a mutable field that is not cleared on session reset (e.g., in a `Peer` struct rather than being freshly derived from each OPEN exchange), the stale capabilities from the previous session govern encoding for the new session. If the peer changed its capabilities between sessions (e.g., added multiprotocol extensions), the mismatch causes encoding errors that are hard to diagnose.

**Prevention:**
Derive negotiated capabilities from the OPEN message exchange and store them as immutable session-scoped state, cleared explicitly on every session reset (transition to Idle). Never carry capability state across session resets.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Store attributes with hardcoded flags in encode path | Simpler encoding code | PARTIAL bit always cleared on re-advertise; violates RFC 4271 §5.1.8 | Never for a router that re-advertises routes to peers |
| Skip AS4_PATH/AS4_AGGREGATOR handling | Avoids 2-byte ASN compatibility code | AS path corruption when any path traverses a 2-byte speaker; loop detection fails | Never if the implementation will peer in mixed environments |
| Advertise GR capability without full EoR implementation | Enables GR helpers on peers | Peers hold stale routes indefinitely; convergence delay 2+ minutes after failure | Never — either implement GR fully or do not advertise the capability |
| Single capability struct applied to all peers | Simplest capability data model | Encoding is wrong for peers that negotiated different capabilities | Never for a multi-peer implementation |
| Advertise Enhanced Route Refresh (code 70) | More complete capability advertisement | FRR bug #16126: refresh silently broken for peers without GR capability | Never in v1.1; defer to when GR is implemented |
| `u8` cast for outer optional parameter length | Matches RFC 4271 original spec | Silently truncates mod 256 if capabilities exceed 255 bytes; corrupt OPEN message | Low risk with few capabilities; add a debug assertion that panics if exceeded |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| FRR with extended communities | Send routes with unknown extended community attributes; they are silently dropped | Fix unknown-attribute forwarding to use `PathAttribute::Unknown` variant, preserve and forward with PARTIAL bit set |
| FRR route refresh | Advertise Enhanced Route Refresh capability (code 70) without GR capability | Advertise only RFC 2918 code 2; avoid code 70 until GR is implemented |
| FRR with route refresh | Send ROUTE-REFRESH before checking peer negotiated it | Gate all ROUTE-REFRESH sends on per-peer capability flag from OPEN exchange |
| BIRD validation | Test attribute encoding only with FRR (lenient) | Add BIRD to Containerlab topology; BIRD will reject attributes that violate RFC requirements FRR silently accepts |
| FRR 4-byte ASN session | Receive AS4_PATH on a 4-byte session (forwarded from upstream 2-byte speaker) | Explicitly parse AS4_PATH and AS4_AGGREGATOR; strip from Adj-RIB-Out to 4-byte peers; use for path reconstruction when from 2-byte peers |
| 2-byte intermediate peer | AGGREGATOR attribute size mismatch (6 vs 8 bytes) | Accept both 6-byte and 8-byte AGGREGATOR; parse based on peer's 4-byte capability |
| FRR graceful restart helper | Advertise GR capability in OPEN causes FRR to hold stale routes 120+ seconds after session drop | Do not advertise GR capability until the full EoR sequence is implemented |
| OPEN message decode | FRR advertises many capabilities (10+) in OPEN; possible RFC 9072 extended encoding | Implement RFC 9072 decoder (check for parameter type 255 as length-extension signal) |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| Re-scanning all PathAttributes on each encode to decide whether to include AS4_PATH | CPU spike proportional to RIB size on every UPDATE send | Pre-derive whether AS4_PATH is needed once per route receive; store flag alongside route | At ~10k routes with frequent updates |
| Full Adj-RIB-Out scan on every route refresh request | Multi-second pause when a peer requests route refresh | Build incremental Adj-RIB-Out or maintain sorted structure per peer for fast full re-advertisement | At ~10k routes, any refresh request |
| Forwarding unknown attributes as cloned Vec<u8> per route in RIB | Memory pressure when routes with large unknown attributes are numerous | Intern unknown attributes (Arc<Vec<u8>> or similar) for routes that share the same attribute set | At ~100k routes with identical unknown attributes |

---

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Forwarding unknown optional-transitive attributes without validation | A distant attacker crafts a malformed transitive attribute that travels through your router to a targeted peer, causing that peer to reset its session (BGP attribute escape attack, CVE-2023-4481) | Apply RFC 7606 malformation check BEFORE forwarding: if the attribute value is malformed (e.g., odd length for community), treat-as-withdraw rather than forwarding a corrupt attribute; only forward well-formed unknown attributes |
| Setting PARTIAL bit to 0 when forwarding unknown transitive attributes | A downstream router that recognises the attribute cannot detect that it was passed through an unaware router; integrity check bypassed | Always set PARTIAL bit (0x20) when forwarding unrecognised optional-transitive attributes |
| Accepting ROUTE-REFRESH for unknown AFI/SAFI and re-advertising all routes | Full route table dump to peer on any garbage ROUTE-REFRESH; potential DoS | Parse AFI/SAFI; ignore ROUTE-REFRESH for AFI/SAFI values not in negotiated multiprotocol extensions |

---

## "Looks Done But Isn't" Checklist

- [ ] **Unknown attribute forwarding:** Unknown attributes are stored as `PathAttribute::Unknown` and forwarded with PARTIAL bit set — verify by sending a route with extended community from FRR and confirming it appears in the RIB of a third peer
- [ ] **4-byte ASN negotiation:** 4-byte-ASN capability is advertised AND the session state tracks whether the peer also negotiated it — verify by checking that AS_PATH encoding changes based on peer capability, not always assuming 4-byte
- [ ] **AS4_PATH handling:** AS4_PATH (type 17) is explicitly parsed, used for path reconstruction, and stripped from Adj-RIB-Out to 4-byte peers — verify with a mixed 2/4-byte topology
- [ ] **Route refresh capability gating:** ROUTE-REFRESH messages are only sent to peers that negotiated capability code 2 — verify by checking per-peer state before sending
- [ ] **Route refresh response completeness:** Responding to ROUTE-REFRESH re-advertises the FULL Adj-RIB-Out for the requested AFI/SAFI — verify by changing an inbound policy and triggering a refresh
- [ ] **PARTIAL bit preservation:** Re-advertising a received route with PARTIAL bit set does NOT clear the PARTIAL bit — verify by forwarding a route that arrived with PARTIAL bit set and confirming it is preserved on the wire
- [ ] **AGGREGATOR size handling:** Both 6-byte (2-byte ASN) and 8-byte (4-byte ASN) AGGREGATOR values are accepted — verify by peering with a router using a 2-byte ASN that originates aggregated routes
- [ ] **Graceful restart NOT advertised:** GR capability (code 64) is absent from the OPEN message — verify that session drops converge quickly (< 5 seconds) rather than waiting 120 seconds for the GR timer
- [ ] **Capability state cleared on session reset:** Negotiated capabilities from the previous session do not bleed into a re-established session — verify by changing FRR capabilities between session resets
- [ ] **RFC 9072 OPEN decode:** OPEN messages using extended parameter encoding (parameter type 255 as length-extension signal) are parsed correctly — verify by testing against a peer that forces extended encoding

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| Unknown attribute forwarding not implemented (routes silently dropped) | LOW | Change the unknown-attribute match arm to create `PathAttribute::Unknown` instead of returning an error; re-run route forwarding tests |
| AS4_PATH not parsed (path corruption with 2-byte intermediate peers) | MEDIUM | Add explicit AS4_PATH/AS4_AGGREGATOR parsing; implement RFC 6793 path reconstruction algorithm; requires careful testing of edge cases |
| GR capability advertised without full EoR implementation | LOW | Remove GR capability from the OPEN capability list; session drops will converge quickly again; no code change beyond removing the capability advertisement |
| PARTIAL bit not set on unknown attribute forwarding | LOW | Add `flags | 0x20` when constructing `PathAttribute::Unknown` from received attributes; no architectural change |
| Route refresh sent to peer without negotiated capability | LOW | Add per-peer capability check before constructing ROUTE-REFRESH message; targeted fix |
| AGGREGATOR size mismatch for 2-byte ASN (6-byte rejected) | LOW | Update `parse_aggregator` to accept both 6-byte and 8-byte values based on length; no architectural change |
| OPEN parse fails for RFC 9072 extended encoding | LOW | Add parameter-type-255 check in `parse_capabilities`; read 2-byte length when encountered; no architectural change |
| Per-session capability not tracked (encoding uses wrong ASN size) | MEDIUM | Add `NegotiatedCapabilities` struct derived from OPEN exchange; thread it into update encode path; requires session-scoped state change |

---

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| Unknown optional-transitive attribute forwarding | v1.1 Phase 1 (attribute completeness) | FRR peer sends route with extended community; third peer receives the route with PARTIAL bit set |
| AS4_PATH not generated for 2-byte peers | v1.1 Phase 2 (4-byte ASN negotiation) | Mixed 2-byte/4-byte topology; AS paths with large ASNs are not corrupted |
| AS4_PATH forwarded to 4-byte peers | v1.1 Phase 2 (4-byte ASN negotiation) | 4-byte peer never receives AS4_PATH attribute in an UPDATE; verify with Wireshark |
| Route refresh capability gating | v1.1 Phase 3 (route refresh) | ROUTE-REFRESH only sent when peer's capability set confirmed at OPEN time |
| Enhanced Route Refresh (code 70) FRR bug | v1.1 Phase 3 | Do not advertise code 70; verify FRR responds correctly to basic code-2 refresh |
| GR capability advertised without EoR | v1.1 any phase | GR capability absent from OPEN; session convergence < 5s after session drop |
| PARTIAL bit not set on forwarded unknown attributes | v1.1 Phase 1 | Wireshark capture shows PARTIAL bit set on re-advertised unknown attributes |
| AGGREGATOR size mismatch | v1.1 Phase 1 (attribute completeness) | Routes with AGGREGATOR from 2-byte peers are accepted and stored correctly |
| RFC 9072 OPEN decode | v1.1 Phase 1 (capability infrastructure) | OPEN from a peer advertising many capabilities parses without error |
| Stale capability state across session reset | v1.1 Phase 3 | Session reset followed by re-establishment uses fresh capabilities from new OPEN |
| Per-session capability not threaded to encoder | v1.1 Phase 2 | AS_PATH encoding verified against peer capability in unit tests |

---

## Sources

- [RFC 6793 — BGP Support for Four-Octet Autonomous System Number Space](https://www.rfc-editor.org/rfc/rfc6793.html) — AS4_PATH rules, AS_TRANS encoding, reconstruction algorithm
- [RFC 4271 — A Border Gateway Protocol 4 (BGP-4)](https://www.rfc-editor.org/rfc/rfc4271.html) — PARTIAL bit semantics §5.1.8, unknown attribute forwarding
- [RFC 7606 — Revised Error Handling for BGP UPDATE Messages](https://www.rfc-editor.org/rfc/rfc7606) — Malformation handling, treat-as-withdraw vs attribute-discard
- [RFC 2918 — Route Refresh Capability for BGP-4](https://www.rfc-editor.org/rfc/rfc2918) — Route refresh message format and capability code
- [RFC 7313 — Enhanced Route Refresh Capability for BGP-4](https://www.rfc-editor.org/rfc/rfc7313.html) — BoRR/EoRR sequence, error code 7
- [RFC 4724 — Graceful Restart Mechanism for BGP](https://www.rfc-editor.org/rfc/rfc4724.html) — GR capability, EoR markers, stale routes
- [RFC 8538 — Notification Message Support for BGP Graceful Restart](https://datatracker.ietf.org/doc/html/rfc8538) — GR triggered by NOTIFICATION
- [RFC 9072 — Extended Optional Parameters Length for BGP OPEN Message](https://datatracker.ietf.org/doc/html/rfc9072.html) — Extended encoding when capabilities > 255 bytes
- [RFC 4360 — BGP Extended Communities Attribute](https://www.rfc-editor.org/rfc/rfc4360.html) — Transitive bit in extended community type byte
- [RFC 8092 — BGP Large Communities Attribute](https://www.rfc-editor.org/rfc/rfc8092.html) — Large community type code 32
- [BGP Graceful Restart Considered Harmful — ipSpace.net (Jan 2024)](https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/) — GR causes 5+ minute convergence delay; do not advertise without full implementation
- [Grave flaws in BGP Error handling — benjojo.co.uk](https://blog.benjojo.co.uk/post/bgp-path-attributes-grave-error-handling) — Transitive attribute forwarding creates cascading session reset attacks
- [BGP Path Attribute Filtering — RIPE Labs](https://labs.ripe.net/author/berislav_todorovic/bgp-path-attribute-filtering-a-powerful-tool-to-mitigate-alien-attributes/) — Alien attributes, large communities initial deployment disruption
- [FRR issue #16126 — BGP does not refresh routes in response to a refresh request (May 2024)](https://github.com/FRRouting/frr/issues/16126) — FRR ties route refresh response to GR capability; enhanced route refresh without GR silently broken
- [FRR issue #2864 — FRR does not support Enhanced Route Refresh Capability code 70](https://github.com/FRRouting/frr/issues/2864) — Do not advertise code 70 when peering with FRR
- [FRR PR #19065 — Fix incorrect stripping of transitive extended communities](https://github.com/FRRouting/frr/pull/19065) — Bitmask vs equality bug stripped valid transitive encapsulation communities
- [FRR issue #20995 — Routes removed immediately on first BGP down without honoring GR restart timer](https://github.com/frrouting/frr/issues/20995) — FRR helper mode bug on first failure
- [ExaBGP issue #353 — ExaBGP fails parsing AS4_PATH attribute on an AS2 session](https://github.com/Exa-Networks/exabgp/issues/353) — AS4_PATH forwarded to 4-byte session causes crash
- [draft-haas-idr-bgp-attribute-escape-00 — BGP Attribute Escape](https://www.ietf.org/archive/id/draft-haas-idr-bgp-attribute-escape-00.html) — Design analysis of transitive attribute forwarding as an attack vector

---

*Pitfalls research for: OpenRouter v1.1 BGP production readiness — adding attributes, capability negotiation, route refresh, graceful restart*
*Researched: 2026-03-20*
