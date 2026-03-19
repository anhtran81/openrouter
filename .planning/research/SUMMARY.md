# Project Research Summary

**Project:** OpenRouter — Open Standards Network Router (BGP)
**Domain:** Software BGP router implementation in Rust — learning-focused, ISP-grade protocol correctness
**Researched:** 2026-03-19
**Confidence:** HIGH

---

## Executive Summary

OpenRouter is a from-scratch Rust implementation of BGP-4, targeting protocol correctness sufficient to peer with production implementations (FRR, BIRD) in a simulated ISP topology. The research across all four dimensions converges on a clear architectural model: a single-process, multi-Tokio-task design where each BGP peer runs as an isolated actor communicating with a central RIB manager via typed channels. This is not a novel architecture — it is exactly how FRR, BIRD, and RustyBGP structure their BGP engines, and it is a well-documented pattern in the Rust ecosystem. The correct implementation reference is the Holo routing suite (holo-routing/holo on GitHub), which uses the exact same Rust crate stack recommended here and can be read but not copied.

The stack is unambiguous: Tokio for async, `tokio-util::codec::Framed` for message framing, `bytes` + `nom` + `bitflags` for wire parsing, `iptrie` for the RIB data structure, `rtnetlink` for kernel FIB programming, and `tracing` for structured logging. The only genuinely risky component is the NETCONF/YANG management interface — no off-the-shelf Rust NETCONF server exists, and `yang4` binds to the `libyang4` C library via FFI. Everything else in the stack is well-supported, actively maintained, and used in production Rust networking code.

The highest-risk area across all research is building RFC compliance in the right order. Two pitfalls have architectural consequences that cannot be fixed cheaply after the fact: (1) using `tokio::select!` without `tokio_util::codec::Framed` for message framing leads to cancel-unsafe partial-message loss that requires rewriting the peer I/O layer to fix, and (2) skipping RFC 7606 error handling during UPDATE parsing leads to session-flap loops with FRR that persist until the error handling is rebuilt. Both must be addressed in the first phase of implementation, not retrofitted later. Everything else — hold timer negotiation, 4-byte ASN support, MED comparison rules, next-hop-self, cluster-id loop prevention — can be fixed incrementally without architectural rework.

---

## Key Findings

### Recommended Stack

The stack is anchored by Tokio and a handful of protocol-specific crates drawn directly from Holo's production implementation. There is no usable BGP library to depend on: RustyBGP is a daemon (not embeddable), bgp-rs and zettabgp are unmaintained, and bgpkit-parser targets MRT dump files. The correct approach is to implement the BGP-4 FSM, message codec, and RIB from scratch using low-level building blocks, with `holo-routing/holo` as the primary code reference.

The NETCONF/YANG component is the only area with meaningful ecosystem risk. `yang4` (Holo-maintained FFI bindings to `libyang4`) is the only viable Rust option, but the NETCONF server itself must be built from scratch using `russh` for SSH transport and `quick-xml` for XML parsing. A pragmatic fallback: implement a minimal gRPC API using `tonic` for the MVP management interface (as RustyBGP does), then add NETCONF/YANG once the BGP core is stable.

**Core technologies:**
- `tokio` 1.48+ — async runtime; every peer, the RIB manager, and the FIB sync task run as Tokio tasks
- `tokio-util::codec::Framed` + custom `BgpCodec` — message framing; eliminates cancel-unsafe partial-read bugs in `tokio::select!`
- `bytes` + `nom` + `bitflags` — zero-copy BGP wire parsing; `nom` for path attribute structure, `bitflags` for attribute flag fields
- `iptrie` 0.11.1 — RIB/FIB data structure; LC-Trie outperforms alternatives at real BGP table scale
- `rtnetlink` 0.14 — async Netlink for kernel FIB programming; the only serious Rust option
- `yang4` — YANG schema validation via libyang4 FFI; Holo-maintained, requires `libyang4` as system dependency
- `quick-xml` + `russh` — NETCONF XML parsing and SSH transport; both require custom integration
- `tracing` — structured async-aware logging; correctly associates log events with peer tasks
- `thiserror` (protocol library code) + `anyhow` (application code) — 2025 Rust error handling consensus
- Containerlab + FRR Docker image — integration testing; FRR is the primary correctness reference

### Expected Features

The v1 feature set is well-defined by the PROJECT.md requirements and confirmed by the RFC dependency chain in FEATURES.md. There are no conflicts between what the project requires and what the research shows is tractable.

**Must have (table stakes for FRR interoperability):**
- BGP FSM: all 6 states, all 4 message types, RFC 4271 §8 — nothing works without this
- Capabilities negotiation (RFC 5492) — FRR will not establish without 4-byte-ASN and route-refresh capabilities
- 4-byte ASN support (RFC 6793) — FRR always uses 4-byte ASNs; omitting this corrupts AS paths
- eBGP and iBGP peering — both required for the ISP topology goal
- Three-table RIB: Adj-RIB-In, Loc-RIB, Adj-RIB-Out — RFC 4271 §3.2; soft-reset requires Adj-RIB-In
- Full 9-step path selection algorithm (RFC 4271 §9.1) — wrong decisions without correct ordering
- RFC 7606 UPDATE error handling — treat-as-withdraw, not session-reset, for malformed optional attributes
- RFC 8212 eBGP policy enforcement — FRR rejects all eBGP routes without explicit inbound policy
- Prefix list filtering + route maps — required for RFC 8212 compliance and real ISP policy
- BGP communities (RFC 1997) — used in every real ISP route policy
- Next-hop-self — iBGP peers cannot reach eBGP-learned next-hops without this
- FIB programming via Linux netlink — without this the router learns routes but does not forward traffic
- Route reflector (RFC 4456) + ORIGINATOR_ID + CLUSTER_LIST — PROJECT.md explicit requirement

**Should have (v1 completion):**
- NETCONF/YANG management interface — PROJECT.md explicit requirement; defer only if blocking BGP development
- Containerlab virtual lab with FRR peers — end-to-end correctness validation
- Unit + integration test suite — protocol correctness is the entire point of the project

**Defer (v1.x after core validated):**
- Large BGP communities (RFC 8092), AS path access lists, TCP MD5 authentication, GTSM/TTL security, soft reconfiguration, BGP ECMP, structured event log

**Do not build in v1 (anti-features):**
- BGP Graceful Restart — documented interop issues, harmful in some topologies, not needed for learning
- RPKI/ROA validation — requires external RTR cache infrastructure; own research spike
- BMP — replace with structured internal event log
- IPv6/MP-BGP — AFI/SAFI abstraction doubles test surface; PROJECT.md explicit deferral
- BGP Confederations — route reflectors cover the same problem more commonly
- CLI/vtysh-style interface — NETCONF/YANG is the correct management plane

**Critical FRR interoperability requirement:** FRR enforces RFC 8212 (no implicit eBGP route acceptance) by default. A minimal prefix-list + route-map accepting routes must be in place before eBGP sessions produce any usable routes in tests. This means the policy engine must be built before the first FRR integration test.

### Architecture Approach

The recommended architecture is a single-process multi-task design following the "actor per peer" pattern. Each BGP peer runs as an independent Tokio task owning the TCP socket and FSM state. A central RIB manager task (not a shared Mutex) owns all route state and runs the decision process. A FIB sync task owns the Netlink socket and reconciles kernel routing state. The management plane (NETCONF server) communicates with the control plane only via the Config Store and typed command channels — never by directly touching FSM or RIB state.

This design maps directly to how FRR structures bgpd (3-thread: main event loop, I/O thread, keepalives thread), BIRD's import/export channel model, and GoBGP's library-first goroutine-per-peer approach. It avoids the shared-Mutex anti-pattern that causes lock contention under multi-peer UPDATE load.

**Major components:**
1. **Peer Task** (one per peer) — owns TCP socket via `Framed<BgpCodec>`, drives the 6-state FSM, manages hold/keepalive timers via `tokio::select!`, sends `PeerEvent` to RIB manager
2. **RIB Manager Task** (singleton) — owns all three RIB tables, runs decision process, invokes policy, triggers FIB sync and outbound UPDATE generation; receives `PeerEvent` from all peers
3. **Policy Engine** (pure functions) — `apply_inbound(route, config) -> Option<Route>` and `apply_outbound`; called by RIB manager; no state, independently unit-testable
4. **Decision Process** (pure functions) — RFC 4271 §9.1 nine-step comparator; pure function over candidate routes
5. **FIB Sync Task** (singleton) — owns rtnetlink handle, maintains "last-pushed" snapshot, issues only necessary RTM_NEWROUTE/RTM_DELROUTE diffs
6. **Peer Manager** — spawns/restarts peer tasks; accepts incoming TCP connections on port 179
7. **NETCONF Server** — SSH listener; validates YANG; writes Config Store; sends config change commands to Router coordinator via channel; never touches BGP session state directly
8. **Config Store** (`Arc<RwLock<RouterConfig>>`) — authoritative running configuration; read by all components, written only via NETCONF or startup loading

**Recommended module structure:** `bgp/` (FSM + wire codec, knows nothing about RIB), `rib/` (three tables + manager, knows nothing about TCP), `decision/` (pure path selection functions), `policy/` (pure filter/transform functions), `fib/` (Netlink behind a trait for test mocking), `netconf/` (SSH + XML, isolated from protocol logic), `config/` (serde-deserializable types), `peer_manager.rs`.

**Build order that ensures testability at each phase:** types/codec first (no async), FSM second (no I/O), RIB data structures third (no async), async glue fourth (Tokio tasks + channels), iBGP/route reflector fifth, NETCONF sixth, Containerlab end-to-end last.

### Critical Pitfalls

The pitfall research identified 10 critical issues and 6 moderate issues. The five most consequential — combining severity and architectural impact — are:

1. **No `tokio_util::codec::Framed` from day one — cancel-unsafe framing causes sporadic message loss.** `tokio::select!` drops futures when another branch fires. Any partial-parse state stored in local variables inside a `select!` arm is silently discarded, causing message boundary corruption. The fix requires rewriting the peer I/O layer. Use `Framed<BgpCodec>` before writing the first line of message parsing code. Recovery cost: HIGH if retrofitted.

2. **RFC 7606 not implemented — malformed optional-transitive attributes cause permanent session-flap loops with FRR.** The naive RFC 4271 implementation resets the session on any UPDATE error. RFC 7606 (2015) changed this to treat-as-withdraw for optional attributes. Missing it causes FRR sessions to cycle: FRR sends malformed-attribute route → session tears down → reconnects → same route re-advertised → tears down again. Real-world 2023 attack vector. Must be built into the UPDATE parser before the first FRR integration test. Recovery cost: MEDIUM.

3. **Incomplete FSM — missing error state transitions cause silent state corruption.** RFC 4271 §8 defines 28 events across 6 states. Implementing only the happy path means receiving a KEEPALIVE in OpenSent state goes unhandled rather than triggering a NOTIFICATION. Strict peers (OpenBGPD) will not establish sessions. Implement the FSM as an exhaustive Rust `match` on `(state, event)` tuples so the compiler enforces completeness. Recovery cost: HIGH if found late.

4. **iBGP next-hop not resolved — routes appear in BGP RIB but traffic is silently blackholed.** iBGP does not modify NEXT_HOP. Without an IGP or `next-hop-self`, iBGP-learned routes have unreachable next-hops and are never installed in the FIB. The BGP table shows the route as "valid" but pings fail with no error surfaced. Implement `next-hop-self` as a mandatory feature of the iBGP phase, not optional. Log explicitly when FIB installation fails due to next-hop unreachability.

5. **Wrong BGP decision process — MED compared across different ASes, or LOCAL_PREF applied to eBGP routes.** The 9-step decision process has subtle ordering rules: MED is only compared when routes are from the same neighbouring AS (same first AS in AS_SEQUENCE); LOCAL_PREF is iBGP-only; WEIGHT is Cisco-proprietary and must never be wire-encoded. Errors here produce a different best-path than FRR for identical RIBs. Unit-test every comparator step before integration testing.

**Additional pitfalls requiring Phase 1 attention:** Connection collision detection (RFC 4271 §6.8), SendHoldTimer (RFC 9687), hold timer negotiation using `min(my_holdtime, peer_holdtime)`, 4-byte ASN capability always advertised in OPEN, and silent rejection of unknown OPEN capabilities (RFC 5492 requires ignoring, not rejecting, unknown capabilities).

---

## Cross-Cutting Conflicts and Observations

### No Conflicts Between Researchers

All four research files are internally consistent and mutually reinforcing. The architecture researcher's build sequence (types → FSM → RIB → async glue → iBGP → NETCONF → end-to-end) matches the dependency ordering in the features researcher's dependency graph exactly. The stack researcher's crate choices are confirmed by the architecture researcher's component analysis. The pitfall researcher's "phase to address" assignments map cleanly onto the architecture researcher's build order.

### Two Notable Tensions (Not Conflicts)

**Tension 1: NETCONF/YANG scope vs. MVP timeline.** FEATURES.md lists NETCONF/YANG as a SHOULD-have for v1, but STACK.md rates it the highest-risk component and notes there is no off-the-shelf Rust NETCONF server. FEATURES.md explicitly notes "Define YANG schema after BGP data structures stabilize." The synthesis recommendation: treat NETCONF/YANG as the final v1 phase, not a hard blocker for the BGP core. A simple gRPC interface via `tonic` is acceptable as a development-time management shim.

**Tension 2: `iptrie` vs. `prefix-trie`.** STACK.md recommends `iptrie` (LC-Trie, better performance at BGP table scale). ARCHITECTURE.md references `prefix-trie` (Holo's choice). For a learning project that will not run a 800k-route full table, either works. The synthesis recommendation: use `iptrie` as specified in STACK.md, but document that switching to `prefix-trie` is trivial if the API proves more convenient.

### Key Insight Across All Research

The project is well-scoped. The RFC dependency graph is clear, the ecosystem is adequate (with one gap: NETCONF server), and the architecture pattern is proven by production implementations. The risk is not "will this design work?" — it is "will all the RFC edge cases be implemented correctly?" The pitfall research identifies the specific edge cases most likely to cause interoperability failures with FRR. Those pitfalls should drive the test strategy more than the happy-path test scenarios.

---

## Implications for Roadmap

Based on the combined research, the natural phase structure follows the architecture researcher's build sequence, with pitfall-driven sequencing constraints applied on top.

### Phase 1: Foundation — Types, Codec, and FSM

**Rationale:** Everything else depends on correct message parsing and a complete FSM. Both of the architectural-consequence pitfalls (cancel-unsafe framing, incomplete FSM) must be addressed here. This phase has no external dependencies — it can be built and unit-tested entirely with fixed byte sequences, no network, no async runtime needed for most of it.

**Delivers:** BGP message types and wire codec (OPEN, UPDATE, KEEPALIVE, NOTIFICATION); `tokio_util::codec::Framed` + `BgpCodec`; 6-state FSM as pure `(state, event) -> (state, Vec<Action>)` transition function; TCP session task with `tokio::select!`; hold timer, keepalive timer, ConnectRetry timer; connection collision detection; SendHoldTimer (RFC 9687); eBGP session establishment with FRR in Containerlab (the first end-to-end milestone)

**Features from FEATURES.md:** BGP FSM (RFC 4271 §8), TCP session management (active + passive), OPEN/KEEPALIVE/NOTIFICATION handling, capabilities negotiation (RFC 5492), 4-byte ASN capability advertisement (RFC 6793), FSM error subcodes (RFC 6608), configurable hold time

**Avoids:** Pitfall 3 (incomplete FSM — use exhaustive match from the start), Pitfall 7 (cancel-unsafe framing — use Framed from the start), Pitfall 9 (SendHoldTimer — implement alongside HoldTimer), Pitfall 12 (unknown capabilities — silently ignore per RFC 5492), Pitfall 13 (negotiated hold time — use min of both peers)

**Research flag:** Standard patterns, well-documented. The FSM state table in RFC 4271 §8.2.2 is the specification. No additional research needed.

---

### Phase 2: UPDATE Processing, RIB, and Path Selection

**Rationale:** The RIB pipeline (Adj-RIB-In → decision process → Loc-RIB → Adj-RIB-Out) is the intellectual core of BGP. RFC 7606 error handling must be built here, not retrofitted. The decision process must be unit-tested exhaustively before any FRR cross-validation. Policy engine (prefix lists, route maps) must exist before eBGP sessions produce usable results, because FRR enforces RFC 8212.

**Delivers:** UPDATE message parsing with RFC 7606 error handling (treat-as-withdraw for malformed optional attributes); all mandatory path attributes (ORIGIN, AS_PATH, NEXT_HOP); well-known discretionary attributes (LOCAL_PREF, ATOMIC_AGGREGATE); optional attributes (MED, COMMUNITY, AGGREGATOR); Adj-RIB-In (raw received routes), Loc-RIB (best-path results), Adj-RIB-Out (per-peer advertised routes); 9-step decision process with unit tests for every comparator; prefix list filtering (inbound + outbound); route maps (match/set clauses); BGP communities (RFC 1997); UPDATE packing (multiple NLRI per UPDATE); RIB manager Tokio actor; first complete eBGP route exchange with FRR

**Features from FEATURES.md:** UPDATE message processing, all mandatory/optional attributes, RFC 7606, RIB (three tables), 9-step path selection, prefix list filtering, route maps, BGP communities, RFC 8212 compliance, multiple simultaneous peers

**Avoids:** Pitfall 1 (RFC 7606 — built into parser from the start), Pitfall 2 (no `unwrap()` in parsing, fuzz harness added), Pitfall 8 (decision process — unit-test every step including MED same-AS rule), Pitfall 17 (UPDATE packing — batch NLRI with same attributes), Pitfall 18 (withdrawal clears all attributes)

**Research flag:** Standard patterns, well-documented in RFC 4271. Path selection edge cases (MED, LOCAL_PREF scope) are documented in pitfall research. No additional research needed.

---

### Phase 3: FIB Programming and eBGP Forwarding

**Rationale:** FIB programming is what makes the difference between a BGP speaker that learns routes and a router that actually forwards traffic — the stated project goal. It must be isolated as a separate phase because the pitfall of conflating BGP RIB with the kernel FIB is architectural. The FIB sync task must be hidden behind a trait from the beginning so tests can use `MockFib`.

**Delivers:** FIB sync Tokio actor; async `rtnetlink` wrapper for RTM_NEWROUTE/RTM_DELROUTE; reconcile-based FIB sync (diff against last-pushed state); next-hop reachability validation before kernel installation; explicit logging of FIB failures; `ip route show` validation in Containerlab; first end-to-end packet forwarding through OpenRouter

**Features from FEATURES.md:** FIB programming via Linux netlink, eBGP route forwarding

**Avoids:** Pitfall 4 (next-hop resolution — log failures explicitly, do not silently drop), Pitfall 14 (RIB/FIB conflation — separate in-memory FIB from kernel FIB), Pitfall 4b (blocking Netlink in async — use rtnetlink crate, not blocking syscalls)

**Uses from STACK.md:** `rtnetlink` 0.14, `ipnetwork` 0.20, `iptrie` LC-Trie for FIB representation

**Research flag:** Standard patterns. rtnetlink API is well-documented. No additional research needed.

---

### Phase 4: iBGP, Route Reflector, and ISP Topology

**Rationale:** iBGP and route reflection are sequenced after eBGP forwarding is proven correct, because route reflector correctness depends on a working iBGP foundation. Next-hop-self is a mandatory feature of this phase (not optional) because without it iBGP routes are learned but never forwarded. Cluster-ID loop prevention requires a two-RR Containerlab topology to test properly.

**Delivers:** iBGP peering (no AS path prepend, no next-hop modification); LOCAL_PREF propagation within AS; next-hop-self; route reflector role (RFC 4456); ORIGINATOR_ID attribute (type 9); CLUSTER_LIST attribute (type 10); ORIGINATOR_ID loop prevention (drop if ORIGINATOR_ID == own BGP ID); CLUSTER_LIST loop prevention (drop if own cluster-id in list); two-RR Containerlab topology test

**Features from FEATURES.md:** iBGP peering, route reflector (RFC 4456), ORIGINATOR_ID, CLUSTER_LIST, next-hop-self, LOCAL_PREF

**Avoids:** Pitfall 4 (next-hop-self required for iBGP, not optional), Pitfall 5 (explicit cluster-id, test with two RRs), Pitfall 14 (iBGP routes with unresolvable next-hops logged and excluded from FIB)

**Research flag:** Route reflector loop prevention (CLUSTER_LIST with two RRs) is worth reviewing ipSpace.net's cluster-id analysis before implementation. Otherwise standard RFC 4456 patterns.

---

### Phase 5: NETCONF/YANG Management Interface

**Rationale:** NETCONF/YANG is sequenced last among v1 features because the YANG schema must reflect stable BGP data structures. Building it before the BGP core is stable causes constant schema churn. The STACK.md identifies this as the highest-risk component — FFI dependency on `libyang4`, no off-the-shelf Rust NETCONF server, build-from-scratch SSH transport.

**Delivers:** YANG data model for BGP configuration and operational state; `yang4` integration for schema validation; `russh`-based SSH listener; NETCONF `get-config`, `edit-config`, `get` RPC handlers; `quick-xml` parsing for NETCONF XML envelopes; Config Store integration (NETCONF writes config, sends change commands to Router coordinator via channel); soft-reset on policy change (replay Adj-RIB-In through new policy without tearing down sessions)

**Features from FEATURES.md:** NETCONF/YANG management interface (RFC 6241, RFC 7950), soft reconfiguration via policy change

**Avoids:** Pitfall (NETCONF calling BGP internals directly — NETCONF writes Config Store only, never touches FSM)

**Research flag:** NEEDS DEEPER RESEARCH. No off-the-shelf Rust NETCONF server exists. The `russh` crate maintenance status should be verified. The `yang4` + `libyang4` FFI integration needs a proof-of-concept before committing to the full YANG model. Consider scoping to minimal NETCONF (get-config, edit-config only) with a simple YANG module covering peer configuration. A gRPC fallback via `tonic` is acceptable if NETCONF blocks progress.

---

### Phase 6: End-to-End Lab Validation and v1.x Extensions

**Rationale:** Structured Containerlab testing against a complete ISP topology is the validation gate for v1. All prior phases have their own Containerlab milestones, but this phase formalises the complete topology (multiple eBGP upstreams, iBGP full mesh or RR, customer prefixes, policy filtering) and documents it as a reproducible lab. v1.x extensions (large communities, AS path ACLs, TCP MD5, GTSM, soft reconfiguration, ECMP) are added here once core correctness is proven.

**Delivers:** Documented, reproducible Containerlab ISP topology YAML; automated test assertions on route tables and packet forwarding; regression test suite for all pitfall scenarios; v1.x extensions based on validated core

**Features from FEATURES.md:** Containerlab virtual lab, unit + integration test suite, large BGP communities (RFC 8092), AS path access lists, TCP MD5 (RFC 2385), GTSM (RFC 5082), BGP ECMP, structured event log

**Avoids:** Pitfall 11 (eBGP multihop for loopback peers — configure interface IP peering for simplicity unless testing multihop), Pitfall 15 (TCP MD5 — use socket2 crate for TCP_MD5SIG socket option)

**Research flag:** Standard Containerlab patterns. FRR Docker configuration is well-documented. No additional research needed.

---

### Phase Ordering Rationale

The ordering is driven by three constraints derived from combined research:

1. **Dependency chain from FEATURES.md.** The FSM must precede UPDATE processing. UPDATE processing must precede the RIB. The RIB must precede FIB programming. FIB programming must precede iBGP (because next-hop resolution requires a working FIB). The policy engine (prefix lists, route maps) must precede FRR integration testing (RFC 8212). NETCONF/YANG must follow stable BGP data structures.

2. **Architectural consequence pitfalls from PITFALLS.md.** Pitfalls 7 (cancel-unsafe framing) and 3 (incomplete FSM) require specific architectural choices in Phase 1. Pitfall 1 (RFC 7606) requires a specific design choice in Phase 2. These cannot be deferred because fixing them later requires rewriting substantial components.

3. **Testability at each increment from ARCHITECTURE.md.** The build sequence ensures every phase ends with something testable. Phase 1 ends with a BGP session establishment. Phase 2 ends with route exchange. Phase 3 ends with packet forwarding. Phase 4 ends with a working ISP topology (minus management plane). Each phase's output can be validated before starting the next.

### Research Flags Summary

Phases needing deeper research during planning:
- **Phase 5 (NETCONF/YANG):** No off-the-shelf Rust NETCONF server. Verify `russh` maintenance status. Proof-of-concept `yang4` + `libyang4` FFI integration before committing to full YANG schema. Scope carefully — minimal NETCONF covering peer configuration is acceptable for v1.

Phases with well-documented patterns (standard implementation):
- **Phase 1 (FSM + Codec):** RFC 4271 §8 is the specification. Holo is the code reference. No surprises expected.
- **Phase 2 (UPDATE + RIB + Policy):** RFC 4271 §9.1 decision process is fully specified. RFC 7606 error table is explicit. Pitfalls are documented and avoidable.
- **Phase 3 (FIB):** rtnetlink API is well-documented. Holo shows the pattern.
- **Phase 4 (iBGP + RR):** RFC 4456 is unambiguous. Pitfall 5 (cluster-id) is documented.
- **Phase 6 (Lab + Extensions):** Containerlab + FRR integration is well-documented with multiple reference topologies.

---

## Open Questions Requiring Resolution

1. **NETCONF vs. gRPC for MVP management interface.** The stack recommends `yang4` + custom NETCONF server; the features researcher acknowledges this is the highest-risk component. Decision needed before Phase 5: implement minimal NETCONF, use gRPC via `tonic` as a placeholder, or build NETCONF incrementally? Recommendation: start with a gRPC shim in Phase 4 for operational access, commit to NETCONF/YANG in Phase 5 only after the BGP core passes FRR validation.

2. **`russh` maintenance status for NETCONF SSH transport.** STACK.md flags this as "verify current maintenance." The ARCHITECTURE.md lists it as MEDIUM confidence. Before Phase 5 planning, verify the latest `russh` release date and issue activity. Alternative: `openssh-rs` (thin wrapper around the `ssh2` C library).

3. **`iptrie` vs. `prefix-trie` for RIB.** STACK.md recommends `iptrie` for performance; ARCHITECTURE.md references `prefix-trie` (Holo's actual choice). For a learning project at lab scale, either works. Resolve before Phase 2 starts by checking both APIs against the Adj-RIB-In/Loc-RIB/Adj-RIB-Out data model. The decision does not affect architecture.

4. **Connection collision detection timing.** RFC 4271 §6.8 requires the higher BGP-ID peer to keep the connection. Implementing this correctly requires tracking multiple in-progress TCP connections per peer address and comparing BGP IDs at OPEN exchange time. This is specified as Phase 1 work but the exact Tokio task coordination pattern (how Peer Manager tracks pending connections) is not fully specified in the research. Address during Phase 1 design.

5. **FRR RFC 8212 workaround during early development.** FRR enforces RFC 8212 (no implicit eBGP route acceptance) by default. During Phase 1 (session-only, no policy engine yet), FRR sessions will be Established but no routes will flow — potentially confusing debugging. Mitigations: (a) configure FRR with `no bgp ebgp-requires-policy` for initial session-only testing, or (b) build a minimal stub prefix-list in Phase 1 even before the full policy engine. Decide which approach before Phase 1 Containerlab testing.

6. **YANG schema scope for v1.** The YANG module for BGP configuration can be as minimal as peer definitions (remote-as, neighbor address, local-as) or as complete as FRR's northbound YANG model. Define scope before Phase 5 to bound the work. Recommendation: model only what is needed to configure all v1 BGP features (peers, route reflector, prefix lists, route maps, communities). Operational state (show bgp equivalent) can be a Phase 6 extension.

---

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | Core crates verified via Holo's Cargo.toml (production reference). NETCONF components (yang4, russh) are MEDIUM — functional but require custom integration work. |
| Features | HIGH | Feature set driven directly by RFCs (4271, 4456, 7606, 8212, 6793) and PROJECT.md requirements. Dependencies well-documented. FRR interoperability requirements verified against FRR docs. |
| Architecture | HIGH | Convergent evidence from FRR, BIRD, GoBGP, and RustyBGP. All production implementations use the same decomposition (actor per peer, central RIB, FIB sync). Holo provides a Rust reference. |
| Pitfalls | HIGH | Verified against RFCs, FRR bug tracker, CVE databases, and published postmortems. Real-world attack vectors cited (2023 transitive attribute cascade). RFC 9687 SendHoldTimer is a 2024 RFC — high confidence it is correct. |

**Overall confidence:** HIGH

NETCONF/YANG is the only area with meaningful uncertainty. All BGP protocol implementation work is well-documented in RFCs and backed by reference implementations.

### Gaps to Address

- **NETCONF server implementation:** No Rust library covers this. Needs a proof-of-concept spike before Phase 5 planning to confirm `russh` + `quick-xml` + `yang4` can integrate. If the spike reveals blockers, fall back to gRPC + minimal CLI for v1 management.
- **Fuzz testing infrastructure:** PITFALLS.md calls for `cargo-fuzz` against the message parser from Phase 1. The Rust fuzzing ecosystem (`cargo-fuzz`, `AFL`) setup for BGP message parsing is not covered in detail in any research file. Worth a brief investigation before Phase 1 starts to ensure it can be wired into CI.
- **Containerlab topology design for ISP scenario:** The specific Containerlab YAML topology (how many FRR nodes, which ASNs, which prefix ranges) is not defined in the research. This is a planning task for Phase 6, but should be sketched during Phase 1 so Containerlab milestones in earlier phases use consistent IP and AS numbering.
- **`libyang4` system dependency in Containerlab container:** `yang4` requires `libyang4` as a system library. In Containerlab, OpenRouter will run in a container. The Dockerfile must install `libyang4` from source or a package repository. This is an operational concern with no research coverage — verify package availability for the target base image before Phase 5.

---

## Sources

### Primary (HIGH confidence)
- RFC 4271 — BGP-4 (FSM, RIB model, decision process, message formats): https://www.rfc-editor.org/rfc/rfc4271
- RFC 4456 — BGP Route Reflection (ORIGINATOR_ID, CLUSTER_LIST): https://www.rfc-editor.org/rfc/rfc4456.html
- RFC 7606 — Revised UPDATE Error Handling (treat-as-withdraw): https://www.rfc-editor.org/rfc/rfc7606
- RFC 8212 — Default eBGP route propagation (FRR enforces by default): https://datatracker.ietf.org/doc/html/rfc8212
- RFC 6793 — 4-byte ASN support (AS4_PATH, AS_TRANS): https://www.rfc-editor.org/rfc/rfc6793.html
- RFC 9687 — BGP Send Hold Timer (2024): https://www.rfc-editor.org/rfc/rfc9687.html
- RFC 6608 — FSM Error Subcodes: https://www.rfc-editor.org/rfc/rfc6608.html
- RFC 5492 — Capabilities Advertisement: https://datatracker.ietf.org/doc/html/rfc5492
- Holo BGP Cargo.toml — production Rust BGP dependency reference: https://raw.githubusercontent.com/holo-routing/holo/master/holo-bgp/Cargo.toml
- Holo workspace Cargo.toml — full workspace deps: https://raw.githubusercontent.com/holo-routing/holo/master/Cargo.toml
- FRR BGP documentation — FRR capability defaults, neighbor configuration: https://docs.frrouting.org/en/latest/bgp.html
- FRR Process Architecture — threading model, bgpd 3-thread design: https://docs.frrouting.org/projects/dev-guide/en/latest/process-architecture.html
- iptrie on lib.rs — v0.11.1, Jan 2026, actively maintained: https://lib.rs/crates/iptrie
- Actors with Tokio — Alice Ryhl, canonical Rust actor pattern: https://ryhl.io/blog/actors-with-tokio/
- Containerlab BGP FRR examples: https://containerlab.dev/lab-examples/srl-frr/

### Secondary (MEDIUM confidence)
- holo-routing/holo GitHub — Holo routing suite overview: https://github.com/holo-routing/holo
- RustyBGP on GitHub — module structure, gRPC management design: https://github.com/osrg/rustybgp
- GoBGP — library-first API design, import/export policy model: https://github.com/osrg/gobgp
- BIRD Internet Routing Daemon — single-process event loop, channel/filter model: https://bird.network.cz/
- FRR Northbound Architecture — YANG callbacks, NETCONF plugins: https://docs.frrouting.org/projects/dev-guide/en/latest/northbound/architecture.html
- yang4 on docs.rs — holo-maintained bindings to libyang4: https://docs.rs/yang4
- ipSpace.net — NETCONF tooling sparseness, BGP route reflector cluster myths: https://blog.ipspace.net
- BGP Route Reflection cluster-id myths: https://blog.ipspace.net/2022/02/bgp-rr-cluster-myths/
- BGP Graceful Restart Considered Harmful: https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/
- FRR issue #6915 — capability negotiation interop failure: https://github.com/FRRouting/frr/issues/6915
- Containerlab FRR reference topology: https://github.com/martimy/clab-bgp-frr
- Comparing Open Source BGP Stacks: https://elegantnetwork.github.io/posts/comparing-open-source-bgp-stacks/
- Cancel safety in tokio::select! — Oxide RFD 400: https://rfd.shared.oxide.computer/rfd/400

### Tertiary (MEDIUM-LOW confidence)
- prefix-trie on docs.rs — v0.8.1, benchmark data: https://docs.rs/prefix-trie
- BGP Connection Collision Detection walkthrough: https://brianrlarson.blogspot.com/2014/07/bgp-connection-collision-detection.html
- MikroTik BGP best-path selection MED bug (documented routing loop from wrong MED comparison): https://forum.mikrotik.com/viewtopic.php?t=186823
- 2025 Guide to Open-Source Routing Daemons: https://bizety.com/2025/10/09/2025-guide-to-open-source-routing-daemons-frr-bird-and-exabgp/

---

*Research completed: 2026-03-19*
*Ready for roadmap: yes*
