# Project Research Summary

**Project:** OpenRouter — BGP Production Readiness (v1.1)
**Domain:** BGP-4 protocol implementation — production interoperability additions to existing Rust router
**Researched:** 2026-03-20
**Confidence:** HIGH

## Executive Summary

OpenRouter v1.1 is a targeted production readiness milestone on top of a working BGP-4 implementation. The v1.0 baseline is solid: FSM, RIB pipeline (Adj-RIB-In/Loc-RIB/Adj-RIB-Out), policy engine, FIB sync, eBGP/iBGP, route reflector, and gRPC management are all done. What v1.1 addresses are the gaps that cause silent route loss or session misbehavior when peering with FRR or BIRD in a realistic ISP topology: attribute encoding completeness, AS4 interoperability, the Route Refresh message handler, and MRAI compliance. No new crates are required — all v1.1 work is pure protocol logic using the existing Rust/Tokio/nom/bytes stack.

The recommended approach is three closely sequenced phases. First, fix attribute handling: correctly forward unknown optional-transitive attributes, add Extended Community and Large Community typed variants, encode ATOMIC_AGGREGATE and AGGREGATOR on re-advertisement, and parse AS4_PATH/AS4_AGGREGATOR. Second, wire per-session capability tracking so that AS_PATH encoding decisions (2-byte vs 4-byte) and Route Refresh gating are grounded in what each peer actually negotiated. Third, implement the Route Refresh message handler end-to-end (FSM event, RIB re-advertisement, End-of-RIB marker) and add configurable MRAI. This order avoids rework because capability tracking is a prerequisite for Route Refresh, and attribute parsing must be correct before the Route Refresh re-advertisement can send clean attributes.

The primary risk cluster is subtle correctness bugs that do not cause session resets but cause silent route divergence observable only in a multi-router topology: unknown optional-transitive attributes are currently discarded rather than forwarded (broken today), AS4_PATH could be incorrectly forwarded to 4-byte peers (which some strict implementations reject), and the PARTIAL bit is not preserved on re-advertised unknown attributes. A secondary risk is the Graceful Restart trap: advertising GR capability without a full EoR implementation causes helper peers to hold stale routes for 120+ seconds after session failure. Mitigations are clear and low-cost; none require architectural change.

---

## Key Findings

### Recommended Stack

The existing Cargo.toml is sufficient for all v1.1 features. No new crates are required. `nom 7` handles all attribute parsing (Extended Communities are 8-byte chunks; Large Communities are 12-byte chunks). `tokio::time` (included via `tokio = { features = ["full"] }`) provides MRAI timers. `thiserror` covers error propagation. The nom 7 constraint is hard — nom 8 is a breaking API rewrite with no compelling reason to upgrade.

**Core technologies (unchanged from v1.0):**
- `tokio 1` / `tokio-util 0.7` — async runtime and framed BGP codec
- `nom 7` — attribute parsing; do NOT upgrade to nom 8 (breaking API change)
- `bytes 1` — byte manipulation in UPDATE encoding
- `bitflags 2` — attribute flags (`AttrFlags`)
- `thiserror 2` — typed error propagation for RFC 7606 error classification
- `tonic` / prost — gRPC management interface (unchanged)

Deliberately not adding: `chrono` for route timestamps (v1.2+), `num_enum` for type code enums (not needed at current scale), `serde_with` for IP serialization (gRPC not JSON for operational state), any BGP library (`bgp-rs`, `zettabgp` — stale and inadequate).

### Expected Features

**Must have (table stakes — interop-breaking if missing):**
- Route Refresh message handler (RFC 2918, type 5) — FRR sends ROUTE-REFRESH after policy changes; ignoring it causes silent RIB divergence
- ATOMIC_AGGREGATE encoding on re-advertisement — RFC 4271 §5.1.6 mandatory propagation; currently parsed but not emitted
- AGGREGATOR encoding on re-advertisement — parsed but silently dropped on UPDATE output
- Extended Communities parse + pass-through (RFC 4360, type 16) — ubiquitous in FRR/BIRD topologies; currently causes silent route loss
- Large Communities parse + pass-through (RFC 8092, type 32) — standard modern ISP route policy; same issue
- AS4_PATH / AS4_AGGREGATOR decode (RFC 6793, types 17/18) — required for backward compat with any 2-byte speaker in the path
- Configurable MRAI (MinRouteAdvertisementInterval) — RFC 4271 §9.2.1.1 compliance; prevents update storms

**Should have (operational quality, v1.1 stretch or v1.2):**
- Enhanced Route Refresh BoRR/EoRR (RFC 7313) — additive to Route Refresh handler; improves soft-reconfig correctness
- Route Refresh send side — enables `soft_reconfigure_in` gRPC trigger without session teardown
- Extended/Large Communities in route maps (match/set) — after pass-through is working
- MED always-compare-med / deterministic tie-breaking — stability in RR topologies
- Graceful Restart capability stub (code 64, Restart Flag=0) — signals GR awareness to peers without full state machine
- Negotiated hold time surfaced in operational state (gRPC)
- Configurable per-peer connect-retry interval

**Defer to v2+:**
- BGP Graceful Restart full state machine (RFC 4724) — PROJECT.md explicitly deferred; harmful without BFD
- BGP Add-Path (RFC 7911) — only needed for RR multipath path diversity
- BFD, IPv6/MP-BGP, RPKI/ROA — explicitly out of scope per PROJECT.md

**Anti-features (do not build in v1.1):**
- Route Dampening (RFC 2439) — RIPE-580 explicitly discourages; over-suppresses legitimate routes
- Long-Lived Graceful Restart (RFC 9494) — depends on full GR
- Enhanced Route Refresh capability code 70 advertisement — FRR bug #16126 silently breaks route refresh without GR capability; do not advertise in v1.1

### Architecture Approach

All v1.1 features integrate into the existing Tokio actor model without architectural changes. The existing design — pure FSM in `bgp/fsm.rs`, session task owning TCP I/O in `session.rs`, RIB actor in `rib/manager.rs`, FIB actor in `fib/task.rs` — is correct and must not be modified. New features are additive: new `PathAttribute` enum variants, a new `BgpMessage::RouteRefresh` variant, new FSM event/action variants, a new `RibCommand::RouteRefreshRequested` channel message, and `peer_supports_route_refresh: bool` in `SessionState`. No new source files are required.

**Major components and v1.1 touch points:**
1. `bgp/attributes.rs` + `bgp/update.rs` — ADD ExtendedCommunity, LargeCommunity, AS4Path, AS4Aggregator variants; FIX unknown optional-transitive forwarding; PRESERVE PARTIAL bit in encode path
2. `session.rs` (`SessionState`) + `bgp/fsm.rs` — ADD negotiated capability tracking; ADD RouteRefreshMsg event + RequestRouteRefresh action
3. `bgp/messages.rs` + `rib/manager.rs` — ADD BgpMessage::RouteRefresh; HANDLE RibCommand::RouteRefreshRequested with full Adj-RIB-Out re-advertisement; SEND End-of-RIB marker

**Key invariants to preserve:**
- FSM is pure (no I/O, no tokio, returns `Vec<Action>` only)
- Session task is the sole BGP I/O actor (all TCP reads/writes via `Framed<TcpStream, BgpCodec>`)
- RibManager is single-threaded (all RIB state in one actor task)
- Negotiated capabilities belong in `SessionState`, not in `RouterConfig`
- Do not add RouteRefresh re-advertisement logic to the FSM (it has no knowledge of RIB contents)

### Critical Pitfalls

1. **Unknown optional-transitive attributes are currently discarded, not forwarded** — The current unknown-attribute match arm in `update.rs` returns `TreatAsWithdraw` for optional-transitive attributes rather than storing them as `PathAttribute::Unknown` with PARTIAL bit set. This causes silent route loss for any route carrying extended or large communities. Fix: check flags; store well-formed unknown optional-transitive attrs with `flags | 0x20`; silently skip optional-non-transitive attrs. This is the highest-priority fix in v1.1.

2. **AS4_PATH forwarded to 4-byte peers causes interop failures** — After fixing unknown attribute forwarding (Pitfall 1), AS4_PATH (type 17) would become a `PathAttribute::Unknown` and be forwarded to all peers. RFC 6793 prohibits sending AS4_PATH on 4-byte sessions; ExaBGP crashes when it receives it (documented issue #353). Fix: explicitly parse AS4_PATH and AS4_AGGREGATOR, use them for AS path reconstruction, and strip them from Adj-RIB-Out to 4-byte peers.

3. **Route Refresh must be gated on per-peer capability negotiation** — Sending ROUTE-REFRESH to a peer that did not advertise capability code 2 causes a NOTIFICATION and session reset from strict implementations. Fix: store `peer_supports_route_refresh: bool` in `SessionState` derived from the peer's OPEN message; gate all ROUTE-REFRESH sends on this flag.

4. **Do not advertise Graceful Restart capability without full EoR implementation** — FRR and BIRD act as GR helpers and hold stale routes for 120+ seconds after session failure, extending outage from seconds to 2+ minutes. Fix: do not add GR capability (code 64) to the OPEN message in v1.1. PROJECT.md already lists this as v2.

5. **PARTIAL bit not preserved on re-advertisement** — The encode path recomputes attribute flags from scratch, clearing the PARTIAL bit on re-advertised routes received with it set. This violates RFC 4271 §5.1.8. Fix: store received attributes with their original flags byte; only recompute flags for locally originated attributes.

---

## Implications for Roadmap

The dependency graph for v1.1 is shallow. Three phases are sufficient and the ordering is clear.

### Phase 1: Attribute Completeness

**Rationale:** This is the foundational fix. All other features depend on correct attribute handling. Unknown optional-transitive attribute forwarding is currently broken — it causes silent route loss in any FRR/BIRD peering topology using extended or large communities. This phase is purely additive to existing types with no architectural risk and no dependency on other phases. It also addresses AS4_PATH interop (Pitfall 2 is a direct consequence of Pitfall 1 being fixed naively).

**Delivers:** Correct attribute pass-through for all RFC-defined attributes; interop with FRR/BIRD topologies using extended and large communities; RFC 4271 §5.1.8 PARTIAL bit compliance; AS4_PATH/AS4_AGGREGATOR parse + AS path reconstruction; AGGREGATOR size ambiguity resolution (6-byte vs 8-byte).

**Addresses (from FEATURES.md):**
- Unknown optional-transitive attribute forwarding (fix broken behavior)
- Extended Communities parse + pass-through (RFC 4360, type 16)
- Large Communities parse + pass-through (RFC 8092, type 32)
- ATOMIC_AGGREGATE encode on re-advertisement
- AGGREGATOR encode on re-advertisement
- AS4_PATH / AS4_AGGREGATOR parse + canonical AS_PATH reconstruction (RFC 6793)
- RFC 9072 OPEN decode-side fix (decode extended optional parameter length; encode side is low-risk at v1.1 capability count)

**Avoids (from PITFALLS.md):**
- Pitfall 1: Unknown optional-transitive attrs discarded rather than forwarded (the primary fix)
- Pitfall 5: PARTIAL bit not set on forwarded unknown attributes
- Pitfall 10: AGGREGATOR size ambiguity (6-byte vs 8-byte)
- Pitfall 12: AS4_PATH forwarded to 4-byte peers (explicit parsing + stripping prevents this)
- Pitfall 6: RFC 9072 OPEN decode (extended optional parameters)

**Files touched:** `bgp/attributes.rs`, `bgp/update.rs`, `bgp/capabilities.rs` (decode path only) — no changes to session layer, FSM, or RIB.

**Research flag:** Standard RFC patterns; wire formats are unambiguous. Holo BGP reference implementation verified (uses same building-block crates, no new dependencies). Skip research-phase.

---

### Phase 2: Capability Tracking and Per-Session State

**Rationale:** Capability negotiation data is already parsed but not stored in session state. This phase wires parsed capabilities into per-session state so that AS_PATH encoding (2-byte vs 4-byte) and Route Refresh send-gating are grounded in what the peer actually negotiated. It is a prerequisite for Phase 3 because sending ROUTE-REFRESH to a non-negotiating peer causes session reset from strict peers.

**Delivers:** `peer_supports_route_refresh: bool` and `peer_supports_4byte_asn: bool` in `SessionState`; negotiated hold time surfaced in `GetOperationalState` gRPC response; AS_PATH encoding correctly scoped per peer capability; capability state cleared on every session reset (not carried across resets).

**Addresses (from FEATURES.md):**
- Negotiated hold time surfaced in operational state
- Per-session capability tracking (prerequisite for Route Refresh send side)
- Correct AS_PATH encoding scoped to peer capability (prerequisite for 4-byte ASN interop in mixed topologies)

**Avoids (from PITFALLS.md):**
- Pitfall 2: 4-byte ASN encoding applied regardless of peer capability; AS4_PATH generated only when needed
- Pitfall 7: Per-session capability not propagated to UPDATE encoding
- Pitfall 14: Stale capability state after session reset (derive from OPEN exchange, clear on Idle)

**Files touched:** `session.rs` (`SessionState`), `bgp/fsm.rs` (`Action::ReportSessionEstablished`), `config/types.rs`.

**Research flag:** Pattern is already established in the codebase (`peer_is_ibgp` is stored this way). Low risk. Skip research-phase.

---

### Phase 3: Route Refresh and MRAI

**Rationale:** Route Refresh is the most externally visible v1.1 feature — FRR triggers it automatically after `clear bgp soft in`. It depends on Phase 2 for capability gating. MRAI is independent but belongs in this phase as the remaining RFC 4271 compliance gap; both affect Adj-RIB-Out flush behavior.

**Delivers:** Full RFC 2918 Route Refresh receive handling (re-advertise full Adj-RIB-Out for requested AFI/SAFI + End-of-RIB marker); Route Refresh send side for soft-reconfig trigger; configurable MRAI per peer (default 30s eBGP, 5s iBGP); verified interop against FRR `clear bgp soft` in Containerlab with BIRD added for strict RFC validation.

**Addresses (from FEATURES.md):**
- Route Refresh message handler (RFC 2918, type 5) — the primary P1 feature
- Route Refresh send side (soft-reconfig trigger) — P2, additive
- Configurable MRAI — RFC 4271 §9.2.1.1 compliance
- Enhanced Route Refresh BoRR/EoRR (RFC 7313) — P2 stretch; wrap re-advertisement with BoRR/EoRR markers after basic refresh is working

**Avoids (from PITFALLS.md):**
- Pitfall 3: ROUTE-REFRESH sent without checking peer negotiated capability code 2
- Pitfall 4: GR capability advertised without full EoR — do NOT advertise code 64 in v1.1
- Pitfall 8: Route Refresh response scoped to correct AFI/SAFI (IPv4 unicast only in v1.1)
- Pitfall 11: Do NOT advertise Enhanced Route Refresh capability code 70 (FRR bug #16126 — silently breaks refresh without GR capability)
- Pitfall 13: Add BIRD to Containerlab alongside FRR; BIRD provides strict RFC attribute validation that FRR silently tolerates

**Files touched:** `bgp/messages.rs`, `bgp/fsm.rs`, `session.rs`, `rib/manager.rs`, `config/types.rs`.

**Research flag:** RFC 2918 is a simple 3-page RFC with a 3-byte payload. The complexity is FRR-specific pitfalls (code 70, GR coupling) — already documented. Run Containerlab verification against both FRR and BIRD before marking phase done. Skip research-phase; use Containerlab as the validation gate.

---

### Phase Ordering Rationale

- **Attribute completeness first** because broken unknown-attribute forwarding is an existing bug that corrupts routes today in any topology using extended or large communities. It is the broadest-impact fix with the simplest architecture surface (additive enum variants only, no session or channel changes).
- **Capability tracking second** because it creates session-scoped state that Phase 3 must gate Route Refresh sends on. Doing it after Phase 1 means attribute parsing changes are stable and tested before session-layer changes are introduced.
- **Route Refresh and MRAI third** because Route Refresh has the most cross-cutting changes (FSM + session task + RIB manager) and is safest to add once Phases 1 and 2 are verified. MRAI is independent but shares the Adj-RIB-Out flush concern with Route Refresh.

### Research Flags

Phases with standard RFC patterns — skip `/gsd:research-phase`:
- **Phase 1:** RFC wire formats for Extended Communities (RFC 4360), Large Communities (RFC 8092), AS4_PATH (RFC 6793) are unambiguous. Holo BGP reference implementation verified. The only subtlety (Pitfall 1 root cause) is already documented in PITFALLS.md.
- **Phase 2:** SessionState extension is a well-established pattern in this codebase. Low risk.
- **Phase 3:** RFC 2918 is simple. FRR-specific pitfalls are documented. Containerlab verification is the validation mechanism, not additional research.

---

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | No new crates required; verified against Holo BGP Cargo.toml and direct source code inspection |
| Features | HIGH | RFC-backed for all P1 features; MEDIUM for operational recommendations from FRR community sources (multiple sources agree) |
| Architecture | HIGH | Based on direct inspection of the full `src/` tree; integration points identified at function signature and type level |
| Pitfalls | HIGH | Critical pitfalls verified against RFCs, FRR issue tracker (#16126, #2864, #19065, #20995), ExaBGP issue tracker (#353), and ipSpace.net production postmortems |

**Overall confidence:** HIGH

### Gaps to Address

- **FRR-specific interop bugs in testing:** FRR issue #16126 (Enhanced Route Refresh / GR coupling) and #2864 (code 70 not supported) are the most likely surprises in Containerlab testing. Mitigation is in the plan: do not advertise code 70 or GR capability in v1.1.
- **BIRD not yet in Containerlab topology:** BIRD is stricter than FRR on attribute flag validation. Adding BIRD to the topology is a Phase 3 acceptance criterion, not optional. BIRD rejects attribute encoding errors that FRR silently tolerates.
- **2-byte ASN lab scenario missing:** The current Containerlab topology uses 2-byte ASNs (65001, 65002), making AS4_PATH/AS4_AGGREGATOR bugs invisible. A test scenario with ASN > 65535 or a simulated 2-byte intermediate peer is needed to validate Phase 1 AS4 work.
- **RFC 9072 encode path:** The decode path for extended optional parameter length must be implemented. The encode path is low risk at current capability count but warrants a `debug_assert!(inner.len() <= 255)` guard to surface future overflow early.

---

## Sources

### Primary (HIGH confidence)
- RFC 4271 — BGP-4 (PARTIAL bit semantics §5.1.8, unknown attribute forwarding, MRAI §9.2.1.1)
- RFC 6793 — 4-byte ASN; AS4_PATH reconstruction algorithm §4.2.3
- RFC 2918 — Route Refresh message format and capability code 2
- RFC 4360 — Extended Communities wire format (8-byte values, type code 16)
- RFC 8092 — Large Communities wire format (12-byte values, type code 32)
- RFC 7606 — Revised error handling (treat-as-withdraw vs attribute-discard rules)
- RFC 9072 — Extended optional parameter length for OPEN messages
- Holo BGP `holo-bgp/src/packet/attribute.rs` — reference implementation confirming all attribute variants require no new crates
- Direct source inspection: `src/bgp/attributes.rs`, `src/bgp/capabilities.rs`, `src/bgp/messages.rs`, `src/bgp/update.rs`, `src/session.rs`, `src/rib/manager.rs`

### Secondary (MEDIUM confidence)
- FRR BGP documentation — default capability behavior and `clear bgp soft` behavior
- FRR issue #16126 — Enhanced Route Refresh / GR capability coupling bug (May 2024)
- FRR issue #2864 — code 70 (Enhanced Route Refresh) not supported in FRR
- FRR PR #19065 — transitive extended community stripping bitmask bug
- FRR issue #20995 — GR helper timer not honored on first failure
- ExaBGP issue #353 — AS4_PATH forwarded to 4-byte session causes parse crash
- ipSpace.net blog (Jan 2024) — BGP Graceful Restart considered harmful; GR without BFD extends outage to 2+ minutes
- RIPE-580 — Route Flap Damping recommendation against enabling on production networks

---

*Research completed: 2026-03-20*
*Ready for roadmap: yes*
