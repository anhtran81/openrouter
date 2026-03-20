# Project Research Summary

**Project:** OpenRouter v2.0 — Graceful Restart + TCP Session Authentication
**Domain:** BGP protocol extension — RFC 4724 (GR) + RFC 2385 / RFC 5925 (TCP auth)
**Researched:** 2026-03-20
**Confidence:** HIGH

## Executive Summary

OpenRouter v2.0 adds two production-readiness features to an already-validated BGP implementation: Graceful Restart (RFC 4724) and TCP session authentication (RFC 2385 TCP-MD5, RFC 5925 TCP-AO). GR is a protocol-level state machine extension that retains routes across peer restarts, while TCP auth is a kernel-level socket option applied before the TCP handshake. The two features are architecturally independent — they share only `PeerConfig` as an entry point — which means TCP auth can ship and be validated independently of GR. The recommended approach is to implement TCP-MD5 authentication first (simpler kernel API, universal interop with FRR and BIRD), then implement the GR helper role (peers retain our routes when we restart), and finally add the GR restarting speaker role (we defer route selection on our own restart). TCP-AO is a P2 stretch goal given higher API complexity and FRR interop status that needs verification.

The single most important constraint discovered in research is that GR capability (code 64) and stale-route helper-mode retention must be implemented and shipped atomically — advertising the capability without implementing retention causes helpers to hold stale routes for the full restart timer duration (up to 120s) on every session drop, which is worse behavior than no GR at all. This was the explicit reason v1.1 deferred the GR capability advertisement (PROJECT.md decision log). The v2.0 build order must enforce this invariant: capability advertisement and helper-mode behavior land in the same phase, never split.

The existing codebase provides strong foundations for both features. The TCP socket pattern (`TcpSocket::as_raw_fd()` before `connect()`) is already present in `peer_manager.rs`. The MRAI timer pattern in `RibManager` is the exact model for the GR stale-route expiry timer. The `PeerInfo` capability-propagation pipeline (used for route refresh and 4-byte ASN) is the correct path for GR capability flags. One new crate is required (`libc = "0.2"` for raw setsockopt FFI); all GR logic reuses existing tokio timers and bytes codec infrastructure.

## Key Findings

### Recommended Stack

The existing Cargo.toml requires only one addition: `libc = "0.2"` for `TCP_MD5SIG` setsockopt (constant value 14, struct `tcp_md5sig` defined in `unix/linux_like/mod.rs`). Neither `socket2` v0.6.3 nor `nix` v0.30.1 expose TCP authentication socket options at a high level, making `libc` the only correct path. `libc` is already an indirect dependency (pulled by `rtnetlink`), so adding it as a direct dependency makes the usage intentional with no binary size impact.

For TCP-AO (P2 stretch), the `libc` crate does not yet define `tcp_ao_add` or `TCP_AO_ADD_KEY`. The struct must be defined inline as a `#[repr(C, align(8))]` type (approximately 20 lines of Rust) — cleaner than adding a `bindgen` build-time C dependency. All GR logic (capability codec, stale-route timer, EoR detection) requires zero new crates.

**Core technologies:**
- `libc = "0.2"`: Raw `setsockopt` for `TCP_MD5SIG` and `TCP_AO_ADD_KEY` — only crate exposing these constants on Linux; already an indirect dep
- `tokio::time::sleep`: GR stale-route expiry timer and Selection_Deferral_Timer — same pattern as existing MRAI timer in `RibManager`
- `bytes::Buf / BufMut`: GR capability codec (code 64, variable-length TLV) — already used for all other capabilities
- `socket2` (already indirect dep): Listener socket manipulation before `accept()` for TCP-MD5 on incoming connections

**Kernel requirements:**
- TCP-MD5 (`CONFIG_TCP_MD5SIG=y`): kernel 2.6.20+; available on all modern distros including lab host (6.8.0-100-generic)
- TCP-AO (`CONFIG_TCP_AO`): kernel 6.7+ (merged January 2024); available on lab host but must be probed at startup for portability

### Expected Features

**Must have (table stakes — P1):**
- GR capability advertisement and parsing (code 64) — gates all GR helper behavior in FRR and BIRD
- GR helper role: mark routes stale on TCP drop (not on NOTIFICATION), stalepath timer (default 360s), EoR detection and stale flush
- GR restarting speaker role: R bit in OPEN after restart, Selection_Deferral_Timer (default 120s) deferring route selection until EoR received from all GR-capable peers
- TCP-MD5 (RFC 2385) — universal requirement for ISP peering; FRR and BIRD require it for any real topology
- F-bit set to 0 in GR capability (forwarding state not preserved) — conservative choice; always RFC-correct; F=1 requires daemon-reload infrastructure that does not exist

**Should have (differentiators — P2):**
- TCP-AO (RFC 5925) — stronger crypto (HMAC-SHA1, AES-CMAC), hitless key rotation via RNextKeyID; requires Linux 6.7+
- GR operational state in gRPC — `stale_route_count`, `gr_capable`, `restart_time_negotiated`, `stalepath_timer_remaining` per peer
- Configurable stalepath-time (`PeerConfig`) and Selection_Deferral_Timer (`RouterConfig`)

**Defer (v2.1+):**
- Long-Lived Graceful Restart (RFC 9494 LLGR) — requires solid GR foundation first; adds LLGR_STALE community handling and separate per-AFI timer
- BFD integration with GR (RFC 5880) — deferred to v2.2 in PROJECT.md; separate protocol with own state machine
- Forwarding state preservation (F=1) — requires daemon-reload without FIB teardown; separate infrastructure project
- Per-AFI GR for IPv6/MP-BGP — wait for MP-BGP to land in v2.1

### Architecture Approach

GR and TCP auth integrate into the existing layered actor model without restructuring it. TCP auth is a socket-level concern owned entirely by `peer_manager.rs` — a new `src/auth.rs` module provides `apply_md5()` and `apply_ao()` called before `connect()` or before the first `accept()`. The BGP FSM and session task receive a plain authenticated `TcpStream` with no awareness of auth. GR is a RIB-level concern owned by `rib/manager.rs` — the FSM correctly fires `ReportSessionDown` on TCP drop; what changes is what `RibManager` does with routes when it receives `PeerDown`. Making the FSM GR-aware is an explicit anti-pattern: GR is a routing policy decision, not a connection state machine decision.

Staleness is tracked per-peer at the `AdjRibIn` level (`stale_peers: HashSet<SocketAddr>`), not per-route. This correctly handles the case where new UPDATEs from a reconnecting peer replace individual stale routes during the hold period — marking staleness per-route would require tracking individual freshness transitions, while per-peer tracking makes EoR handling a simple `stale_peers.remove(peer)` call. The GR restart timer in `RibManager` mirrors the MRAI timer pattern exactly: a `next_gr_deadline()` helper feeds a combined `min(mrai_deadline, gr_deadline)` select! arm.

**Major components and their v2.0 changes:**
1. `src/auth.rs` (new) — `TcpAuthConfig`, `apply_md5()`, `apply_ao()`, unsafe libc setsockopt wrappers
2. `peer_manager.rs` (modified) — `socket2::Socket` for listener before `listen()`; call `apply_tcp_auth` before connect/accept
3. `bgp/capabilities.rs` (modified) — add `GracefulRestart` variant with restart flags, restart time, per-AFI tuples; parse/encode code 64
4. `bgp/update.rs` (modified) — detect EoR (empty UPDATE: zero withdrawn, zero NLRI, zero path attrs) and emit distinct `ParsedUpdate::EndOfRib`
5. `session.rs` (modified) — extract GR fields from peer OPEN; propagate via `PeerInfo`; forward `RibCommand::EorReceived`
6. `rib/manager.rs` (modified) — `GrPeerState` per peer; stale-aware `handle_peer_down`; restart timer in select! loop; `handle_eor_received`
7. `rib/adj_rib_in.rs` (modified) — `stale_peers: HashSet<SocketAddr>`; `mark_stale()`, `clear_stale()`, `is_stale()` methods
8. `config/types.rs` (modified) — `PeerConfig` gains `tcp_auth: Option<TcpAuthConfig>`, `graceful_restart: bool`, `restart_time_secs: u16`

### Critical Pitfalls

1. **Advertising GR capability (code 64) before implementing stale-route retention** — helpers hold stale routes for the full restart timer (FRR default 120s) on every session drop; worse than no GR. Mitigation: ship capability advertisement and helper-mode stale retention in the same atomic phase; gate the capability bit on `handle_peer_down` correctly implementing the stale-route path.

2. **Setting TCP-MD5 on `TcpStream` after `accept()` instead of on `TcpListener` before `accept()`** — the TCP handshake completes unauthenticated; the setsockopt call is silently ignored or returns EBUSY/EINVAL. Mitigation: use `socket2::Socket` to create the listener, set `TCP_MD5SIG` via raw fd before `listen()`, then convert to Tokio `TcpListener` via `from_std()`.

3. **FRR bug #20995 — routes removed on first session drop despite GR being negotiated** — the first GR test produces a false negative; routes disappear immediately, causing incorrect debugging of your implementation. Mitigation: document in test plan; validate on second session drop; cross-validate against BIRD which is more RFC-compliant on first failure.

4. **EoR/BoRR ordering violation when GR + Enhanced Route Refresh coexist** — RFC 7313 §3 prohibits BoRR before EoR for the same AFI/SAFI; FRR issue #16126 means code 70 (Enhanced RR) must never be advertised without code 64 (GR) in the same OPEN. Mitigation: add codes 64 and 70 atomically in the same commit; track `eor_sent: bool` per session and gate BoRR emission on it.

5. **TCP-AO setsockopt fails with ENOPROTOOPT on kernel < 6.7** — TCP-AO merged in Linux 6.7 (January 2024); earlier kernels reject the call. Mitigation: probe at startup with a test setsockopt; treat failure as fatal peer initialization error; log a clear diagnostic rather than proceeding unauthenticated.

## Implications for Roadmap

Based on the dependency graph and pitfall-to-phase mapping in research, four phases are recommended:

### Phase 1: TCP Authentication (MD5)

**Rationale:** TCP auth is fully independent of GR — no capability codec changes, no RIB changes. It provides immediate production value (ISP peering requires MD5) and its implementation validates the `socket2` listener pattern before GR adds more complexity. Implementing auth first also gives clean Containerlab sessions with FRR/BIRD MD5 before the GR state machine is added, establishing a verified baseline.

**Delivers:** MD5-authenticated BGP sessions; FRR and BIRD interop with `neighbor X password Y`; `src/auth.rs` module; `socket2` listener infrastructure reused by TCP-AO later.

**Addresses:** TCP-MD5 (P1 feature); `PeerConfig.md5_password` config field; listener socket MD5 setup before `listen()`.

**Avoids:** Pitfall 2 (MD5 set after accept) — the entire point of this phase is to build the correct `socket2` listener path.

**Research flag:** Standard patterns — libc setsockopt usage is fully documented; on-system verification of constants completed. Skip research-phase.

### Phase 2: Graceful Restart — Helper Role + GR Capability Advertisement

**Rationale:** The helper role (retain stale routes when a peer restarts) and GR capability advertisement must ship together — the single most dangerous pitfall is advertising capability without retention. This phase implements the capability codec (code 64), stale-peer tracking in `AdjRibIn`, stalepath timer in `RibManager`, and EoR detection. It atomically adds Enhanced Route Refresh capability code 70 alongside code 64 to avoid re-triggering FRR #16126. After this phase, FRR and BIRD can restart their BGP processes and see stale routes retained in OpenRouter's RIB for the configured stalepath-time.

**Delivers:** GR capability advertised and parsed; helper-mode stale route retention; stalepath timer (configurable); EoR detection and stale flush; Enhanced Route Refresh (code 70) unblocked.

**Uses:** tokio::time::sleep (GR timer mirrors MRAI pattern); bytes codec (capability TLV encoding); PeerInfo propagation pipeline (GR capability fields).

**Implements:** `rib/adj_rib_in.rs` stale-peer tracking; `rib/manager.rs` GR timer in select! loop; `bgp/capabilities.rs` code 64; `bgp/update.rs` EoR detection.

**Avoids:** Pitfall 1 (capability without retention — atomic phase); Pitfall 3 (EoR/BoRR ordering — track `eor_sent` per session); Pitfall 7 (FRR #20995 first-failure bug — document in test plan, validate on second failure); Pitfall 8 (code 70 without code 64 — add atomically).

**Research flag:** Skip additional research — RFC 4724 helper role is fully specified; all architecture patterns verified against source; FRR/BIRD interop bugs documented with workarounds.

### Phase 3: Graceful Restart — Restarting Speaker Role

**Rationale:** The restarting speaker role (our router itself restarts and defers route selection) is more complex and less immediately observable than the helper role. It requires the Selection_Deferral_Timer, R bit in our own OPEN on restart, and coordination across all GR-capable peers' EoR signals before running the decision process. Building it after the helper role is fully validated in Containerlab means capability negotiation, EoR detection, and timer infrastructure are all proven. Helper-role Containerlab tests provide a regression baseline.

**Delivers:** R bit set in OPEN after restart; Selection_Deferral_Timer (configurable, default 120s) deferring decision process until all GR-capable peers' EoR received or timer fires; correct GR behavior when our own router restarts.

**Addresses:** Restarting speaker features (P1); Selection_Deferral_Timer config (P2, low cost to include).

**Avoids:** Pitfall 4 (restarting speaker deferral missing — verify by delaying a peer's EoR and confirming no route export during deferral window).

**Research flag:** Skip additional research — RFC 4724 §4.1 is fully specified; the deferral timer pattern mirrors MRAI exactly.

### Phase 4: TCP-AO + GR gRPC State (P2 Stretch)

**Rationale:** TCP-AO depends on the same `src/auth.rs` infrastructure from Phase 1 and the same `libc::setsockopt` pattern, with the addition of an inline `TcpAoAdd` repr(C) struct and a kernel version probe at startup. GR operational state in gRPC is low-cost and depends on GR state being fully settled after Phases 2 and 3. Both are P2 features with no hard dependencies that would block v2.0 shipping after Phase 3. FRR TCP-AO interop status needs pre-phase verification.

**Delivers:** TCP-AO authenticated sessions (kernel 6.7+); startup kernel version probe with clear diagnostic; gRPC `GetOperationalState` extended with per-peer GR fields (`gr_capable`, `stale_route_count`, `restart_time_negotiated`, `stalepath_timer_remaining`).

**Addresses:** TCP-AO (P2); GR gRPC state (P2); AO kernel version detection (Pitfall 5).

**Avoids:** Pitfall 5 (TCP-AO on kernel < 6.7 — startup probe); TCP-AO/MD5 coexistence rejection (per-peer auth type is mutually exclusive in config; Linux kernel prohibits mixing on same socket).

**Research flag:** Needs pre-phase verification — FRR TCP-AO support status (issue #7240) needs confirmation before committing to FRR interop testing for AO; BIRD TCP-AO requires version 2.14+ (verify Containerlab image version). If FRR AO interop is unconfirmed, scope Phase 4 to BIRD-only AO testing.

### Phase Ordering Rationale

- **Auth before GR:** TCP auth has no GR dependency, validates the socket setup infrastructure (`socket2` listener pattern) that GR partially reuses, and provides a verified Containerlab baseline before GR state machine complexity is added.
- **Helper before restarting speaker:** The helper role is directly testable (kill a peer, verify stale retention) and builds all shared infrastructure — capability negotiation, EoR detection, timers — that the restarting speaker role reuses. The restarting speaker role is only meaningful to test once helper behavior is proven.
- **Capability + retention are atomic within Phase 2:** The highest-severity pitfall (advertising GR without implementing retention) is structurally prevented by treating these as one phase with a single Containerlab acceptance criterion.
- **TCP-AO deferred to Phase 4:** FRR TCP-AO interop status is uncertain; the inline FFI struct adds complexity beyond TCP-MD5; P2 priority makes deferral appropriate while keeping the path forward clear.

### Research Flags

Phases needing deeper research during planning:
- **Phase 4 (TCP-AO):** FRR TCP-AO support status (issue #7240) needs verification before committing to interop test scope. BIRD 2.14+ image availability in Containerlab needs confirmation. Run this research before the phase starts, not during.

Phases with standard patterns (skip research-phase):
- **Phase 1 (TCP-MD5):** libc setsockopt pattern fully documented; constants verified on lab host (`/usr/include/linux/tcp.h`); socket2 listener pattern is established Rust idiom.
- **Phase 2 (GR helper):** RFC 4724 helper role is authoritative; all architecture patterns verified against source files; FRR/BIRD interop bugs documented with confirmed workarounds.
- **Phase 3 (GR restarting):** RFC 4724 §4.1 is fully specified; deferral timer mirrors MRAI pattern already in production in the codebase.

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| Stack | HIGH | libc `TCP_MD5SIG=14` verified against libc 0.2.183 source; `as_raw_fd()` + setsockopt pattern confirmed in tokio docs and existing `peer_manager.rs`; TCP-AO struct verified against `/usr/include/linux/tcp.h` on lab host; socket2/nix gaps confirmed by source inspection |
| Features | HIGH | All P1 features backed by RFC text verified from rfc-editor.org; FRR/BIRD behaviors documented against issue tracker with issue numbers; anti-features rationale is explicit with RFC citations |
| Architecture | HIGH | All integration points verified directly against source files (`peer_manager.rs`, `session.rs`, `rib/manager.rs`, `rib/adj_rib_in.rs`, `bgp/capabilities.rs`); no assumed interfaces |
| Pitfalls | HIGH | Critical pitfalls verified against RFC text, FRR issue tracker (#20995, #8425, #16126), Linux kernel docs, and ipSpace.net operational documentation; FRR-specific bugs have reproducible issue numbers |

**Overall confidence:** HIGH

### Gaps to Address

- **TCP-AO FRR interop status:** FRR TCP-AO support (issue #7240) was tracked but production-readiness in 2026 needs verification before Phase 4. Fallback: scope Phase 4 AO testing to BIRD only if FRR AO support is not confirmed.
- **BIRD TCP-AO version in Containerlab images:** BIRD 2.14+ is required for TCP-AO; verify the Containerlab BIRD image version before Phase 4 work begins.
- **FRR bug #20995 on target FRR version:** The first-session-drop GR bug may be fixed in newer FRR releases. Verify the FRR version in Containerlab images and check if #20995 is resolved to determine whether the test plan workaround is still needed.
- **Forwarding state (F=0 vs F=1):** Research confirms F=0 is the correct conservative choice. F=1 requires daemon-reload without FIB teardown — document this constraint explicitly in Phase 2 implementation notes so future work understands the gap.

## Sources

### Primary (HIGH confidence)
- [RFC 4724](https://www.rfc-editor.org/rfc/rfc4724) — GR capability format, EoR definition, helper and restarting speaker procedures, timer values, Selection_Deferral_Timer
- [RFC 2385](https://www.rfc-editor.org/rfc/rfc2385) — TCP-MD5 signing mechanism; signing scope; key management constraints (no rotation)
- [RFC 5925](https://www.rfc-editor.org/rfc/rfc5925) — TCP-AO MKT framework; SNE replay protection; algorithm agility; migration from TCP-MD5
- [RFC 7313](https://www.rfc-editor.org/rfc/rfc7313) — BoRR/EoRR ordering constraints relative to GR EoR (§3 interaction rules)
- [Linux kernel TCP-AO docs](https://docs.kernel.org/networking/tcp_ao.html) — setsockopt API for TCP_AO_ADD_KEY/DEL_KEY/INFO; MD5/AO coexistence prohibition; accept() race conditions
- `docs.rs/libc/latest/libc/constant.TCP_MD5SIG.html` — TCP_MD5SIG = 14 confirmed in libc 0.2.183
- `/usr/include/linux/tcp.h` on lab host (6.8.0-100-generic) — TCP_MD5SIG (14), TCP_MD5SIG_EXT (32), TCP_AO_ADD_KEY (38) verified present on-system
- Codebase inspection (`src/peer_manager.rs` lines 221-246, `src/rib/manager.rs`, `src/bgp/capabilities.rs`) — integration points verified against actual source; `as_raw_fd()` pattern confirmed in use

### Secondary (MEDIUM confidence)
- [BGP Graceful Restart Considered Harmful — ipSpace.net (Jan 2024)](https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/) — operational case for 5+ minute convergence delays without EoR; BFD dependency analysis
- [FRR issue #20995](https://github.com/frrouting/frr/issues/20995) — routes removed on first GR failure; helper timer not honored on first session down
- [FRR issue #8425](https://github.com/FRRouting/frr/issues/8425) — NOTIFICATION path does not activate GR helper without RFC 8538 negotiation
- [FRR issue #16126](https://github.com/FRRouting/frr/issues/16126) — BoRR/EoRR handling tied to GR capability code 64; route refresh silently broken without code 64
- [LWN.net TCP-AO merge](https://lwn.net/Articles/940178/) — TCP-AO merged into Linux 6.7 (January 2024); HIGH confidence
- [TCP MD5 — blog.habets.se (2019)](https://blog.habets.se/2019/11/TCP-MD5.html) — listen socket caveat; C reference code; MEDIUM confidence (older but verified against RFC)

### Tertiary (MEDIUM-LOW confidence)
- [GoBGP issue #2524](https://github.com/osrg/gobgp/issues/2524) — GR deferral timer interaction causing slow startup in practice
- [BIRD bird-users mailing list (Dec 2016)](https://bird.network.cz/pipermail/bird-users/2016-December/010757.html) — BIRD GR admin shutdown vs TCP drop behavior; F-bit checking stricter than FRR

---
*Research completed: 2026-03-20*
*Ready for roadmap: yes*
