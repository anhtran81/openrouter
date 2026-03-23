# Project Research Summary

**Project:** OpenRouter v2.3 — BGP Security & Path Diversity
**Domain:** BGP protocol extensions (RPKI/ROV, Add-Path, BGP Roles/OTC, GTSM, Shutdown Communication)
**Researched:** 2026-03-23
**Confidence:** HIGH

## Executive Summary

OpenRouter v2.3 adds five BGP security and path-diversity features to an existing, well-tested Rust BGP router (21,200 LOC, 561 tests). These features are universally considered table stakes in production routing: RPKI origin validation (MANRS compliance), route-leak prevention via BGP Roles and the OTC attribute, path diversity via Add-Path, session hardening via GTSM TTL security, and human-readable shutdown reasons. All five have full RFC grounding, FRR/BIRD interop counterparts, and a clear fit into the existing codebase's actor and capability-negotiation patterns. Only one new dependency is required: the `rpki` crate (v0.19.2, `rtr` feature only) from NLnet Labs, which provides a production-quality RTR client state machine that would otherwise take ~800 lines to reimplement correctly.

The recommended build order is lowest-risk first: GTSM and Shutdown Communication (socket-layer and NOTIFICATION encoder changes only), then BGP Roles/OTC (new capability and attribute with RibManager enforcement), then RPKI/ROV (new async RpkiManager actor plus decision-process integration), and finally Add-Path (largest structural change — Vec<Route> per prefix in AdjRibIn/Out, per-session path ID allocator). This ordering ensures the RIB storage model is stable before the most disruptive change (Add-Path) touches it, and that the capabilities and attribute pipeline are exercised by BGP Roles before Add-Path extends it further.

The primary risk cluster is RPKI: RTR session state management has four pitfalls that are easy to implement incorrectly (stale VRP table on disconnect, Cache Reset handling, decision-process wiring, reconnect backoff). The secondary risk is Add-Path's path ID scoping — a global counter is the wrong abstraction and will cause silent RIB corruption when two peers advertise the same path_id for the same prefix. Both risk clusters are well-understood and preventable with upfront data structure design before implementation begins.

---

## Key Findings

### Recommended Stack

The existing dependency set (`tokio`, `socket2`, `libc`, `bytes`/`nom`, `ipnetwork`, `iptrie`) covers four of the five v2.3 features without any additions. GTSM uses `socket2::set_ttl_v4(255)` (already used for BFD) and `libc::setsockopt(IP_MINTTL)` (same FFI pattern as TCP-MD5). Add-Path, BGP Roles/OTC, and Shutdown Communication are pure wire-codec and capability-framework extensions. RPKI requires the single new dependency.

**Core technologies:**
- `rpki` 0.19.2 (`rtr` feature only): RTR client — NLnet Labs' canonical Rust RTR implementation; the only maintained Rust RTR client; handles serial numbers, Cache Reset, session state, and incremental updates correctly
- `socket2` 0.6 (existing): GTSM outbound TTL=255 via `set_ttl_v4(255)` — already in use for BFD
- `libc` 0.2 (existing): GTSM inbound enforcement via `setsockopt(IP_MINTTL=254)` — same raw FFI pattern as TCP-MD5
- `iptrie` 0.11 (existing): VRP table prefix lookups for ROV — already used for the FIB; required for O(log n) lookup at 500K+ ROA scale
- `bytes`/`nom` (existing): Add-Path NLRI path-ID encoding; BGP Roles capability and OTC attribute parsing

**Critical version note:** `rpki = { version = "0.19.2", default-features = false, features = ["rtr"] }` — must disable default features to avoid pulling in OpenSSL and the full RPKI relying-party stack (~80MB of transitive deps vs a lean RTR-only build).

See: [STACK.md](STACK.md)

### Expected Features

All five v2.3 features are P1 table stakes — they are mandated by scope (PROJECT.md) and by industry standards. The research confirms no features should be dropped or deferred within the milestone.

**Must have (all are committed v2.3 scope):**
- RPKI/ROV (RFC 6811 + RFC 8210) — MANRS compliance; absent = considered insecure by modern ISP standards; three validation states: Valid, Invalid, NotFound
- RTR client (RFC 8210) — needed to fetch VRPs from Routinator or any external RPKI cache; TCP with serial-number-based incremental updates
- Add-Path (RFC 7911) — prevents path hiding in RR topologies; Capability code 69; 4-byte path ID prepended to NLRI
- BGP Roles / OTC attribute (RFC 9234) — route-leak prevention; increasingly mandated at major IXPs; Capability code 9; OTC attribute type 35
- GTSM (RFC 5082) — eBGP session hardening against off-path CPU attacks; TTL=255 outbound + IP_MINTTL inbound
- Shutdown Communication (RFC 9003, obsoletes RFC 8203) — human-readable operator reason in Cease NOTIFICATION; max 255 UTF-8 octets

**Differentiators to include in v2.3 alongside must-haves:**
- RPKI "invalid = reject" as configurable policy — hooks into existing policy engine; RFC 6811 requires opt-in; low additional cost
- RTR cache stale-table retention on disconnect — correct per RFC 8210; fail-open behavior that prevents traffic black-holes on validator restart
- RFC 9003 full 255-octet length — backward compatible for messages under 128 bytes; no extra cost
- BGP Roles opportunistic mode default — proceed if peer lacks Role capability; matches FRR/Junos defaults; strict mode as per-peer opt-in

**Defer to v2.4+:**
- BGPsec (RFC 8205) — per-hop X.509 signatures; near-zero real-world deployment
- RTR over TLS — transport security for RPKI cache connection
- Multi-cache RTR failover with priority ordering
- ECMP FIB integration with Add-Path paths
- RPKI inline relying party (no external cache dependency)

See: [FEATURES.md](FEATURES.md)

### Architecture Approach

v2.3 is an extension milestone, not a rearchitecture. One new actor (`RpkiManager`, following the `BfdManager` actor pattern from v2.2) is added; all other changes modify existing components. The BGP wire layer gains two new capabilities (Add-Path code 69, BGP Role code 9) and one new attribute (OTC type 35). The RIB layer gains per-route validation state and per-prefix multi-path storage. Config gains five new `PeerConfig` fields and a new top-level `[rpki]` section. The components listed as unchanged (BFD, FIB, management, CLI, policy, persistence) stay completely untouched.

**Major components (new or significantly modified):**
1. `src/rpki/` (NEW) — RpkiManager actor: RTR client loop, VRP cache, `validate()` function; reconnects with exponential backoff; retains stale VRPs on disconnect per RFC 8210
2. `src/bgp/` (MODIFIED) — `capabilities.rs`: AddPath (code 69) + BgpRole (code 9); `attributes.rs`: OTC (type 35); `messages.rs`: `cease_with_reason()`; `update.rs`: path-ID-aware NLRI parser
3. `src/rib/` (MODIFIED) — `types.rs`: `rpki_validity` + `path_id` on Route/RouteV6; `adj_rib_in.rs`/`_v6.rs`: `Vec<Route>` per prefix for Add-Path; `adj_rib_out.rs`/`_v6.rs`: multi-path send with path ID assignment; `manager.rs`: OTC enforcement + RPKI query integration
4. `src/decision/select.rs` (MODIFIED) — new `step_rpki_validity()` tiebreaker, placed before `step_local_pref` per RFC 7115
5. `src/tcp_md5.rs` + `src/peer_manager.rs` (MODIFIED) — GTSM socket setup on both outbound connect and inbound accept sockets
6. `src/config/types.rs` (MODIFIED) — `gtsm`, `role`, `add_path_receive`, `add_path_send`, `shutdown_reason` on `PeerConfig`; new `RpkiConfig` struct on `RouterConfig`

**Key architectural patterns to follow:**
- Actor isolation: RpkiManager communicates with RibManager via channel (not synchronous call) — no blocking the decision hot path on RTR latency
- Parallel V4/V6 structs: Add-Path changes must be duplicated in both `adj_rib_in.rs` and `adj_rib_in_v6.rs` — do not introduce generics (established project convention from v2.1)
- PeerInfo as capability summary: new capabilities (add_path, role) stored as `PeerInfo` fields set on `PeerUp`; RibManager reads from `PeerInfo`, not from config

See: [ARCHITECTURE.md](ARCHITECTURE.md)

### Critical Pitfalls

The full pitfalls file (PITFALLS.md) documents 12 pitfalls across five features. The highest-severity ones:

1. **VRP table cleared on RTR disconnect** — RFC 8210 §7 requires retaining stale VRPs; clearing them causes ~35% of prefixes with ROAs to flip to NotFound and potentially re-admit hijacked routes. Prevention: separate `VrpTable` struct lifetime from `RtrConnectionState`; expire only after configurable staleness timer (default 3600s).

2. **RTR Cache Reset PDU treated as a fatal error** — on cache restart, Session ID changes; the router must flush the VRP table and send a Reset Query, not crash the session. Prevention: implement the full RTR FSM including the `Cache Reset → flush → Reset Query` branch before integration testing with Routinator.

3. **RPKI validation not wired into the decision process** — RTR client and decision-process integration are in different modules; easy to implement the client without adding the `step_rpki_validity()` step. Prevention: define `ValidationState` and `Route::rpki_validity` field first; write the decision process unit test (inject VRP table, verify Invalid < NotFound < Valid) before building the RTR client.

4. **Add-Path path ID scope is per-session, not global** — a global counter causes `(prefix, path_id)` collisions in the Loc-RIB when two peers both use `path_id=1` for the same prefix. Prevention: per-session path ID allocator in `AdjRibIn`; Loc-RIB key must include `peer_addr`.

5. **Add-Path encoding direction is per-session, not global** — UPDATE NLRI gets the 4-byte path ID prefix ONLY for sessions with `Send` capability negotiated; a global `add_path_enabled` flag will corrupt NLRI for non-Add-Path peers. Prevention: `NegotiatedCapabilities` stores `add_path: HashMap<(Afi, Safi), AddPathDirection>`; codec checks per-session capability.

6. **GTSM requires IP_MINTTL on the inbound accept socket** — without `IP_MINTTL`, spoofed BGP SYNs with TTL=64 still complete the TCP handshake bypassing all GTSM protection. Prevention: `set_gtsm()` helper sets both options on both socket types; test by attempting a non-GTSM peer connection and confirming kernel-level rejection.

See: [PITFALLS.md](PITFALLS.md)

---

## Implications for Roadmap

Based on combined research, four phases are recommended, ordered by dependency depth and blast radius (lowest first).

### Phase 1: Foundation Security (GTSM + Shutdown Communication)

**Rationale:** Narrowest blast radius in v2.3. GTSM touches only socket setup in `tcp_md5.rs` and `peer_manager.rs`. Shutdown Communication touches only `NotificationMessage` encoding and the `PeerCommand` channel. Zero new data structures, zero RIB changes, zero new actors. Building these first validates the socket infrastructure and NOTIFICATION pipeline before any more complex work. If either breaks the 561-test suite, the root cause is immediately obvious.

**Delivers:** eBGP session hardening (GTSM) and operator UX (human-readable shutdown reasons); both are visible at the FRR/BIRD interop layer immediately.

**Features (from FEATURES.md):** GTSM (RFC 5082), Shutdown Communication (RFC 9003)

**Avoids pitfalls:** Pitfall 9 (GTSM listener IP_MINTTL omission — set on both sockets from day one), Pitfall 10 (Shutdown Communication length off-by-one — round-trip unit test before interop)

**Research flag:** Standard patterns — no additional research needed. BFD TTL code (`bfd/manager.rs`) provides the exact socket option pattern. Existing NOTIFICATION Cease constructors in `bgp/messages.rs` provide the encoding template.

---

### Phase 2: Route Leak Prevention (BGP Roles / OTC)

**Rationale:** First RibManager behavioral change in v2.3. Requires new capability (code 9) and new attribute (type 35) — both in already-stable codecs — plus OTC ingress/egress enforcement in RibManager. Building this before RPKI and Add-Path keeps the RIB storage model unchanged (single-path, no validation state), isolating any RibManager bugs to this phase. Validate against FRR `neighbor X role` before proceeding to RPKI.

**Delivers:** Route-leak detection and prevention meeting RFC 9234 requirements; IXP-compliance capability.

**Features (from FEATURES.md):** BGP Roles capability negotiation, OTC attribute parsing and enforcement, Role Mismatch NOTIFICATION (error 2, subcode 11)

**Avoids pitfalls:** Pitfall 7 (Role Mismatch must send error_code=2/subcode=11, not Cease — implement `role_mismatch()` constructor first), Pitfall 8 (OTC must not be forwarded via the unknown-transitive passthrough — add explicit OTC dispatch before the unknown-attribute fallback case)

**Research flag:** Standard patterns — RFC 9234 is fully specified; FRR interop (`neighbor X role provider/customer`) is documented. Implement `NotificationMessage::role_mismatch()` constructor before any FSM role-check logic.

---

### Phase 3: Origin Security (RPKI / ROV)

**Rationale:** New actor (RpkiManager) that is self-contained and introduces no structural changes to RIB storage. The decision-process integration (`step_rpki_validity`, `Route::rpki_validity` field) is additive. Building RPKI before Add-Path keeps the RIB key structure simple (single path per prefix) while the decision process integration is validated. RPKI is the highest-protocol-value feature and should be functional and tested before the most disruptive structural change (Add-Path) touches the RIB.

**Delivers:** MANRS-compliant RPKI origin validation; RTR client with stale-table retention; configurable invalid-route policy (accept/prefer-valid/reject-invalid).

**Features (from FEATURES.md):** RpkiManager actor, RTR client (RFC 8210), ROV decision integration (RFC 6811), VRP table with `iptrie` lookup, exponential backoff reconnect

**Avoids pitfalls:** Pitfall 1 (VRP table retained on disconnect — separate `VrpTable` from `RtrConnectionState`), Pitfall 2 (Cache Reset triggers flush+Reset Query, not fatal error), Pitfall 3 (ValidationState wired into decision process before local-pref), Pitfall 11 (exponential backoff on RTR reconnect — max 300s)

**Research flag:** Standard patterns — `rpki` crate API is confirmed at docs.rs; RTR FSM is fully specified in RFC 8210; Routinator Docker image is the test target. Implementation order matters: define `ValidationState` type and `Route::rpki_validity` field and write the decision-process unit test BEFORE implementing the RTR client. This ensures the integration interface is correct before the client is functional.

---

### Phase 4: Path Diversity (Add-Path)

**Rationale:** Most structurally disruptive change in v2.3. Requires `AdjRibIn` storage to change from `HashMap<Ipv4Network, Route>` to `HashMap<Ipv4Network, Vec<Route>>` — a change that touches 8+ files across the V4 and V6 parallel struct variants and has the highest regression risk against the 561-test suite. Building this last ensures all other features are locked in and tested before the RIB storage model changes. The parallel V4/V6 struct pattern means every AdjRibIn change doubles — budget time accordingly.

**Delivers:** Path diversity for RR topologies; prevents path hiding; enables multi-path advertisement to Add-Path-capable peers.

**Features (from FEATURES.md):** Add-Path capability negotiation (code 69, per-AFI/SAFI send/receive), NLRI path-ID encoding, per-session path ID allocator, multi-path AdjRibIn/Out storage

**Avoids pitfalls:** Pitfall 4 (path ID must be per-session; LocRib key must include `peer_addr`), Pitfall 5 (encoding direction is per-session per-AFI/SAFI, not global), Pitfall 6 (Add-Path config change requires Administrative Reset NOTIFICATION + session reestablishment), Pitfall 12 (GR stale-route tracking must include `path_id` in key)

**Research flag:** Standard patterns — RFC 7911 is fully specified; FRR (`neighbor X addpath-tx-all-paths`) is the interop target. Key design decision that must be made before any code: design `AdjRibInKey` and `LocRibKey` structs including `peer_addr + path_id`, and write the two-peer path_id=1 collision test before any RIB storage changes.

---

### Phase Ordering Rationale

- **Risk-ascending order:** Each phase has higher blast radius than the previous. Phase 1 is socket options; Phase 4 rewrites RIB storage. This isolates regressions to their originating phase and keeps the test suite green throughout.
- **Dependency-respecting order:** RPKI adds `rpki_validity` to `Route` (Phase 3) before Add-Path adds `path_id` (Phase 4) — no cross-phase struct conflicts. BGP Roles exercises the capability pipeline before Add-Path extends it further.
- **RIB stability:** The decision process tiebreaker (RPKI, Phase 3) is validated with the single-path RIB before Add-Path (Phase 4) changes storage to multi-path. This separates two independent dimensions of RibManager change.
- **Interop coverage:** FRR has counterparts for all five features. Phase ordering mirrors the natural complexity of FRR interop validation: GTSM and Shutdown are trivially testable; BGP Roles and RPKI require specific topology configs; Add-Path requires the most careful FRR session lifecycle testing (session reset on capability change).

### Research Flags

All phases have well-documented patterns. No phase needs a `gsd:research-phase` call.

Standard patterns (skip research-phase):
- **Phase 1 (GTSM + Shutdown):** Fully specified in RFC 5082 and RFC 9003; socket infrastructure pattern identical to existing BFD TTL code; encoding pattern identical to existing NOTIFICATION Cease constructors
- **Phase 2 (BGP Roles/OTC):** Fully specified in RFC 9234; FRR interop documented; OTC propagation nuances are all covered in pitfalls research
- **Phase 3 (RPKI/ROV):** `rpki` crate API confirmed; RTR FSM fully specified; Routinator Docker image is the test target; all pitfalls are documented and preventable upfront
- **Phase 4 (Add-Path):** RFC 7911 fully specified; FRR is the interop target; all structural decisions are pre-made in architecture research

---

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | One new dep (`rpki` 0.19.2) verified at docs.rs and rpki-rs Changelog; all other features use existing crates verified in codebase. `IP_MINTTL = 21` confirmed on this Linux host. |
| Features | HIGH | All five features grounded in official RFCs; FRR/BIRD/Junos interop documented; MANRS and IXP deployment context verified via APNIC/MANRS sources. |
| Architecture | HIGH | Based on direct source code inspection of the 21,200 LOC codebase; integration points identified at file and struct level; build order validated against dependency graph. |
| Pitfalls | HIGH | All 12 pitfalls grounded in RFC text or FRR/BIRD interop behavior; warning signs and recovery steps specified; prevention strategies are concrete code patterns. |

**Overall confidence:** HIGH

### Gaps to Address

- **GTSM IPv6 (`IPV6_MINHOPCOUNT`):** Available on Linux 3.7+. All Containerlab hosts are Linux 5.x+ so no compatibility concern, but no existing IPv6 GTSM test infrastructure exists. Validate IPv6 GTSM path separately from IPv4 during Phase 1.

- **Add-Path + GR stale-route tracking:** The existing GR state machine (v2.0) tracks stale routes by `(prefix, peer_addr)`. Add-Path requires extending this to `(prefix, peer_addr, path_id)`. The architecture research lists `gr_state.rs` as "unchanged," but Add-Path will require touching it for correct stalepath timer behavior. Confirm scope at the start of Phase 4.

- **RPKI revalidation on VRP table update:** Architecture research specifies that VRP table changes should trigger re-evaluation of affected routes. The exact trigger mechanism (batch revalidation vs. delta-driven per-changed-prefix) is not fully specified and needs a concrete design decision at the start of Phase 3 before the RpkiManager actor is implemented.

- **RTR connection authentication:** RTR over plain TCP to a local Routinator instance is the v2.3 deployment model. No authentication is implemented. Document as an accepted limitation for v2.3; flag RTR-over-TLS as v2.4+ work.

---

## Sources

### Primary (HIGH confidence)
- RFC 6811 — BGP Prefix Origin Validation (Valid/Invalid/NotFound states, decision process integration)
- RFC 8210 — RPKI to Router Protocol v1 (RTR PDU format, serial numbers, Cache Reset, staleness handling)
- RFC 7115 — Origin Validation Operation Based on RPKI (fail-open, prefer-Valid, do not manipulate LOCAL_PREF)
- RFC 7911 — Advertisement of Multiple Paths in BGP (path ID scoping, direction encoding, GR interaction)
- RFC 9234 — Route Leak Prevention Using BGP Roles (Role Mismatch subcode 11, OTC propagation rules)
- RFC 5082 — GTSM (TTL=255 outbound, IP_MINTTL inbound, single-hop enforcement)
- RFC 9003 — Extended BGP Administrative Shutdown Communication (255 octets, 8-bit length, UTF-8)
- docs.rs rpki 0.19.2 — `rtr::client::Client`, `PayloadTarget`, `PayloadUpdate` traits confirmed
- rpki-rs Changelog — v0.19.2 released 2026-01-29 confirmed
- Linux headers `/usr/include/linux/in.h` — `IP_MINTTL = 21` confirmed on this host
- Codebase inspection: `src/bgp/capabilities.rs`, `src/decision/select.rs`, `src/tcp_md5.rs`, `src/bfd/manager.rs`, `src/rib/types.rs`, `src/config/types.rs`

### Secondary (MEDIUM confidence)
- APNIC Blog: RFC 9234 observed in the wild (May 2023) — deployment patterns, strict vs opportunistic mode
- MANRS: Preventing and Detecting BGP Route Leaks With RFC 9234 — IXP mandate context
- RIPE Labs: RPKI ROV stale RTR servers — real-world stale VRP incidents, monitoring requirements
- ipSpace.net: BGP GTSM shortcomings — real-world GTSM implementation gaps across platforms
- LWN.net: IP_MINTTL socket option (Linux 2.6.34) — kernel-level TTL enforcement confirmed
- BIRD users list: RFC 9234 implementation edge case — strict mode nuance
- FRR documentation: GTSM, Add-Path, BGP Roles config patterns for interop testing
- Routinator RTR Service docs — default port 3323, RTR v1 (RFC 8210) support confirmed

### Tertiary (LOW confidence — for awareness only)
- BIRD GTSM mailing list discussion — BIRD uses `IP_MINTTL` via raw setsockopt (mailing list, not official docs)

---
*Research completed: 2026-03-23*
*Ready for roadmap: yes*
