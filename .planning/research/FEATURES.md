# Feature Research

**Domain:** BGP Graceful Restart (RFC 4724) + TCP peer authentication (RFC 2385 / RFC 5925)
**Researched:** 2026-03-20
**Confidence:** HIGH (RFC-backed behavioral specs verified from rfc-editor.org; Linux kernel API verified from kernel.org docs; operational pitfalls from ipSpace.net 2024 cross-checked against RFC text)

---

## Context: v2.0 Scope Only

v1.1 shipped all production-readiness features (Route Refresh, MRAI, Extended/Large Communities, AS4, BIRD interop). This file covers ONLY what is new in v2.0.

**Do not re-implement:**

| Feature | Status |
|---------|--------|
| BGP FSM (RFC 4271 §8) | DONE |
| Capability negotiation (4-byte ASN, Route Refresh) | DONE |
| Per-session capability tracking | DONE |
| End-of-RIB empty UPDATE sent after initial table dump | DONE (RFC 4724 §2 prerequisite) |
| Route Refresh lifecycle (RFC 2918 + RFC 7313 BoRR/EoRR) | DONE |
| Multi-vendor interop (FRR + BIRD) | DONE |

**v1.1 decision that gates v2.0:** GR capability (code 64) was deliberately NOT advertised in v1.1 because full EoR detection and the stale-route state machine were not implemented. This was the correct call. v2.0 now builds exactly those missing pieces.

---

## Feature Landscape

### Table Stakes (Required for Correct GR + Auth Behavior)

Features that production peers expect when GR capability is advertised. Missing these after advertising the GR capability causes 120s+ stale route retention, blackholes, or peer NOTIFICATION errors.

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| **GR capability advertisement and negotiation (code 64)** | RFC 4724 §3: GR capability is the signal that triggers helper behavior in the peer. Without advertising it, peers do not enter helper mode when we restart — so there is no GR at all | LOW | Extend `capabilities.rs` Capability enum with `GracefulRestart { restart_time: u16, flags: u8, afi_list: Vec<(u16, u8, u8)> }`. Format: 4-bit flags (Restart State R bit), 12-bit restart time, then zero or more (AFI=2B, SAFI=1B, AF-flags=1B) tuples. For IPv4 unicast: include (AFI=1, SAFI=1, F-bit=0 or 1). Code = 64. |
| **Helper role: mark routes stale on TCP drop** | RFC 4724 §4.2: when the peer's TCP session drops (not a NOTIFICATION — only TCP failure), the helper MUST retain routes and mark them stale rather than immediately withdrawing them from Loc-RIB/FIB | MEDIUM | Add `stale: bool` flag to route entries in Adj-RIB-In. On `SessionDownReason::TcpConnectionFailed` (already tracked in FSM), if the peer advertised GR capability, mark all their routes stale instead of deleting. Do NOT enter helper mode on NOTIFICATION — stale routes must be cleared immediately if the peer sent a clean NOTIFICATION. |
| **Helper role: stalepath timer** | RFC 4724 §4.2: stale routes MUST be deleted if the session is not re-established within the advertised Restart Time. FRR default stalepath-time = 360s. Without this, stale routes persist indefinitely after a peer that never comes back | MEDIUM | Per-peer timer. Start when marking routes stale. Duration = MIN(peer's advertised restart_time, local stalepath-time config). On expiry, delete all stale routes and trigger RIB re-convergence. Configurable via `PeerConfig.stalepath_time`. |
| **Helper role: EoR detection — replace stale on EoR** | RFC 4724 §4.2: once the restarting peer sends EoR (empty UPDATE for IPv4 unicast), immediately delete any remaining stale routes. Until then, new updates from the peer replace individual stale routes | MEDIUM | EoR for IPv4 unicast = UPDATE message with zero withdrawn-routes length AND zero NLRI length (minimum UPDATE). Already sending this; now must DETECT it on receive. In `parse_update()`, detect the EoR pattern and emit `ParsedUpdate::EndOfRib { afi: 1, safi: 1 }`. Route the EoR event to the RIB manager to flush remaining stale routes for that peer. |
| **Restarting speaker role: set Restart State (R) bit** | RFC 4724 §4.1: when we restart and re-open the session, we MUST set the R bit in the GR capability in our OPEN message. This tells peers we just restarted and they should retain our routes | LOW | Add `restarting: bool` state to session startup. When set, include R bit (0x8000 in the capability flags field) in the GR capability of the OPEN message. Cleared after route selection is complete. |
| **Restarting speaker role: defer route selection** | RFC 4724 §4.1: after restart, we MUST defer running the decision process until we receive EoR from all peers (that advertised GR capability) OR the Selection_Deferral_Timer expires. Without deferral, we may select suboptimal routes based on a partially-received RIB | HIGH | `Selection_Deferral_Timer` is configurable; RFC suggests a value large enough for all peers to complete sending. Track per-peer EoR receipt. Only run decision process once all non-restarting peers have sent EoR or the timer fires. This touches the decision process and RIB manager coordination. |
| **F-bit (Forwarding State) in GR capability** | RFC 4724 §3: the F bit in the per-AFI flags tells the helper whether our forwarding plane (FIB/dataplane) survived the restart. If F=0, the helper must immediately delete stale routes for that AFI instead of retaining them | LOW | Initially: always set F=0 (no forwarding state preserved). This is the safe/conservative choice — peers will not retain our routes if we set F=0, but it is always RFC-correct. A future enhancement can set F=1 when the FIB is preserved across a graceful daemon reload. |
| **TCP-MD5 signature option (RFC 2385)** | Production BGP deployments universally use MD5 authentication. FRR and BIRD require it for any real-ISP peering scenario. Without it, anyone on the same L2 segment can inject BGP packets | MEDIUM | Linux kernel: `setsockopt(fd, IPPROTO_TCP, TCP_MD5SIG_EXT, &tcp_md5sig, sizeof(...))`. Must be called before `connect()` on outgoing sockets AND before `accept()` on listening sockets (set on the listener socket with the peer address pre-configured). Key in `PeerConfig.md5_password: Option<String>`. Requires `libc` crate bindings — no nix crate support as of 2025; use raw `unsafe libc::setsockopt`. Kernel must have `CONFIG_TCP_MD5SIG=y` (default on most distros). |

### Differentiators (Operationally Valuable, Not Strictly Required)

Features that improve correctness in edge cases or support more realistic ISP topologies. Not required by the RFCs for a minimally compliant implementation, but needed for real-world interoperability.

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| **Configurable stalepath-time** | FRR exposes `neighbor X graceful-restart-helper stalepath-time N`. Being able to tune this without recompiling matters in a Containerlab ISP topology where convergence time is observable and tunable | LOW | `PeerConfig.stalepath_time_secs: Option<u64>`. Default: 360 (FRR default). Min: peer's advertised restart_time. Validated at startup. |
| **Configurable Selection_Deferral_Timer** | RFC 4724 §4.1 mandates this is configurable. In a lab with many simulated peers, the time to receive all EoRs varies; too short causes premature selection; too long delays convergence after restart | LOW | `RouterConfig.selection_deferral_time_secs: Option<u64>`. Default: 120. |
| **TCP-AO (RFC 5925)** | Stronger than TCP-MD5: algorithm agility (HMAC-SHA1, AES-CMAC), replay protection via 64-bit SNE, key rotation without session teardown. Linux 6.7+ supports it via `TCP_AO_ADD_KEY` / `TCP_AO_INFO` / `TCP_AO_DEL_KEY` socket options | HIGH | Separate MKT (Master Key Tuple) config in `PeerConfig`. More complex API than TCP-MD5: must manage KeyID / RNextKeyID for key rotation. AES-CMAC and HMAC-SHA1 algorithm selection. Use `libc` crate with unsafe setsockopt for `TCP_AO_ADD_KEY` (option value defined in `linux/tcp.h`). Requires kernel >= 6.7 (Ubuntu 24.04 and later ship 6.8+). |
| **GR operational state exposure via gRPC** | Operators need visibility into GR state: is a peer currently in restart, how many stale routes are retained, what timer value was negotiated | LOW | Extend `GetOperationalState` response with per-peer GR fields: `gr_capable`, `restarting`, `stale_route_count`, `restart_time_negotiated`, `stalepath_timer_remaining`. |
| **EoR send to peer after re-establishing** | RFC 4724 §4.1: the restarting speaker MUST send EoR after completing its initial UPDATE batch. Already done for normal session establishment (v1.1), but must be done explicitly after a GR-triggered re-establishment to signal end of recovery to the helper | LOW | Already implemented for normal EoR. The v2.0 task is confirming it is also sent when the session comes up post-GR, and that the helper correctly transitions out of stale-retention mode upon receiving it. |

### Anti-Features (Do Not Build in v2.0)

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|-----------------|-------------|
| **Long-Lived Graceful Restart (RFC 9494, LLGR)** | Retains stale routes for maintenance windows beyond the standard restart timer | GR must be fully working first. LLGR adds per-community stale marking (`LLGR_STALE` community 0xFFFF0006), a separate per-AFI timer, and interactions with NO_EXPORT and NO_ADVERTISE. Adding LLGR on top of incomplete GR = two bugs instead of one | Ship standard GR correctly; LLGR is v2.1 or later |
| **Forwarding state preservation (F=1 in GR capability)** | Setting F=1 tells peers our FIB survived the restart, so they retain our routes during restarts. This is the "real" GR value proposition for NSF (Non-Stop Forwarding) | Requires the FIB (netlink routes) to actually survive the daemon restart. OpenRouter restarts its entire process — there is no ISSU/NSF infrastructure to preserve netlink state across a process restart. Setting F=1 when the FIB is actually lost causes blackholes: peers retain our stale routes pointing to us, but we are no longer forwarding | Always set F=0 initially. Document F=1 as a future enhancement contingent on daemon-reload without FIB teardown. |
| **Planned shutdown notification before GR** | Some implementations send a special NOTIFICATION with Cease / BGP Restart before restarting, signaling a "planned" restart | RFC 4724 does not define this mechanism. The Graceful Notification / Administrative Reset subcode (RFC 8538) covers it but is a separate RFC. Implementing this as part of v2.0 is scope creep | GR handles unplanned (TCP drop) restarts correctly. Planned shutdowns that send NOTIFICATION are treated as normal session teardown (stale routes cleared, not retained) — which is the correct RFC behavior |
| **Per-AFI/SAFI GR for IPv6 / MP-BGP** | Multi-protocol GR would cover IPv6 unicast AFI | IPv6 / MP-BGP is explicitly deferred to v2.1. GR capability format supports per-AFI tuples; when MP-BGP lands, adding IPv6 to the GR capability tuple list is straightforward | Implement GR for IPv4 unicast only (AFI=1, SAFI=1). Structure the code to accept additional AFIs without refactoring. |
| **BFD integration with GR** | BFD is the correct companion to GR: BFD fast-detects link failures so helpers can distinguish "peer restarted" from "link failed and peer is not coming back". Without BFD, GR helpers hold stale routes for the full stalepath-time even during link failures | BFD is a separate protocol (RFC 5880) with its own state machine, raw IP socket handling, and packet exchange timing. It is explicitly deferred to v2.2 in PROJECT.md | Acknowledge the BFD gap in documentation. Recommend conservative stalepath-time (60-120s) rather than default 360s in lab configs. Note that GR without BFD works correctly for control-plane-only restarts but extends outage time on link failures. |
| **Multiple MD5 keys / key rotation for TCP-MD5** | Key rotation without session reset would be operationally useful | TCP-MD5 (RFC 2385) has no key rotation mechanism. A key change requires session teardown and re-establishment. This is an inherent RFC limitation, not an implementation gap | Use TCP-AO (RFC 5925) if key rotation is required. TCP-AO's MKT system supports rotation via RNextKeyID coordination without packet loss. |

---

## Feature Dependencies

```
[GR capability advertisement (code 64)]
    └──required by──> [Helper role: mark routes stale]
    └──required by──> [Restarting speaker role: R bit in OPEN]
    └──depends on──> [Per-session capability tracking] (DONE v1.1)
    └──depends on──> [Capability encode/decode infrastructure] (DONE v1.1)

[Helper role: mark routes stale on TCP drop]
    └──required by──> [Helper role: stalepath timer]
    └──required by──> [Helper role: EoR detection — flush stale routes]
    └──depends on──> [SessionDownReason::TcpConnectionFailed tracking] (DONE in FSM v1.0)
    └──depends on──> [Adj-RIB-In route entries] (DONE v1.0)

[Helper role: stalepath timer]
    └──depends on──> [Helper role: mark routes stale]
    └──fires──> [Delete all stale routes + RIB re-convergence]

[Helper role: EoR detection]
    └──depends on──> [parse_update() UPDATE parsing] (DONE v1.0)
    └──depends on──> [Helper role: mark routes stale]
    └──fires──> [Delete remaining stale routes for peer]

[Restarting speaker role: defer route selection]
    └──depends on──> [GR capability advertisement]
    └──depends on──> [Helper role: EoR detection] (same EoR logic, used as completion signal)
    └──depends on──> [Selection_Deferral_Timer config]
    └──touches──> [Decision process (select.rs)] — must be gated until deferral completes
    └──touches──> [RIB manager (rib/manager.rs)] — must hold off advertising during deferral

[TCP-MD5 (RFC 2385)]
    └──independent of GR
    └──depends on──> [TcpStream setup in session.rs] — setsockopt must be called before connect/accept
    └──depends on──> [PeerConfig.md5_password config field]
    └──uses──> [libc crate unsafe setsockopt bindings]

[TCP-AO (RFC 5925)]
    └──independent of GR
    └──independent of TCP-MD5 (different socket option, cannot mix on same socket)
    └──depends on──> [TcpStream setup in session.rs]
    └──depends on──> [PeerConfig.tcp_ao config fields] — KeyID, master key, algorithm
    └──requires──> [Linux kernel >= 6.7] — TCP_AO_ADD_KEY available since kernel 6.7
    └──uses──> [libc crate unsafe setsockopt bindings]

[GR operational state in gRPC]
    └──depends on──> [Helper role: mark routes stale] (for stale_route_count)
    └──depends on──> [GR capability advertisement] (for gr_capable, restart_time_negotiated)
    └──depends on──> [GetOperationalState gRPC method] (DONE v1.1)
```

### Dependency Notes

- **EoR detection reuses existing parse_update() code.** The empty UPDATE format that signals EoR for IPv4 unicast (zero withdrawn routes, zero NLRI) already passes through `parse_update()`. The change is to emit a typed `EndOfRib` event rather than treating it as an empty update.

- **Stale route marking is an Adj-RIB-In concern.** The decision process and Adj-RIB-Out are unaffected by staleness until the decision process runs. Stale routes participate in path selection normally until EoR is received or the stalepath timer fires — at that point they are deleted and the decision process runs to re-converge.

- **TCP-MD5 and TCP-AO are mutually exclusive on a single socket.** Linux does not permit both on the same TCP connection. The config must enforce at most one per peer. On a listening socket, all accepted connections for a given peer address share the same auth config.

- **Selection deferral only applies to the restarting speaker.** The helper role does not defer route selection — it retains stale routes and updates them as new UPDATEs arrive, then removes remaining stale routes on EoR. Route selection runs normally throughout the helper's retention period.

- **The existing `SessionDownReason` enum in `fsm.rs` already distinguishes TCP failure from NOTIFICATION.** `TcpConnectionFailed` is the trigger for GR helper behavior. `NotificationReceived` is NOT a GR trigger — the RFC explicitly requires clearing stale routes when a NOTIFICATION is received.

---

## MVP Definition

### v2.0 Launch With

Minimum set to have a correct GR + TCP auth implementation that passes Containerlab integration tests with FRR and BIRD.

- [ ] **GR capability advertisement (code 64) — send F=0, include AFI=1/SAFI=1 tuple** — without advertising this, no peer enters helper mode
- [ ] **GR capability parsing — detect peer's GR capability in their OPEN** — determines whether to enter helper mode when their session drops
- [ ] **Helper role: stale route marking on TCP drop** — core helper behavior; routes marked `stale=true` in Adj-RIB-In instead of deleted
- [ ] **Helper role: stalepath timer** — upper bound on stale retention; default 360s, configurable
- [ ] **Helper role: EoR detection and stale route flush** — receive empty UPDATE, flush remaining stale routes for that peer
- [ ] **Restarting speaker role: R bit in OPEN after restart** — signals to helpers that we just restarted
- [ ] **Restarting speaker role: Selection_Deferral_Timer** — defer decision process until EoR from all GR-capable peers or timer fires
- [ ] **TCP-MD5 (RFC 2385)** — `PeerConfig.md5_password` field + `setsockopt(TCP_MD5SIG_EXT)` in session setup

### Add After Validation (v2.0 stretch / v2.1)

- [ ] **TCP-AO (RFC 5925)** — stronger crypto, key rotation; depends on Linux >= 6.7; more API complexity than TCP-MD5
- [ ] **GR operational state in gRPC** — stale route counts, timer state, gr_capable flag per peer
- [ ] **Configurable stalepath-time and selection-deferral-time in PeerConfig/RouterConfig** — enables lab tuning

### Future Consideration (v2.1+)

- [ ] **Long-Lived Graceful Restart (RFC 9494)** — depends on full GR being solid first
- [ ] **BFD integration with GR** — PROJECT.md defers to v2.2; critical for GR correctness on link failures
- [ ] **Forwarding state preservation (F=1 GR flag)** — requires daemon-reload without FIB teardown; separate infrastructure project
- [ ] **Per-AFI GR for IPv6/MP-BGP** — v2.1 when MP-BGP lands

---

## Feature Prioritization Matrix

| Feature | Protocol Value | Implementation Cost | v2.0 Priority |
|---------|---------------|---------------------|---------------|
| GR capability advertisement + parsing | HIGH (prerequisite for all GR) | LOW | P1 |
| Helper: stale route marking | HIGH (core RFC 4724 §4.2) | MEDIUM | P1 |
| Helper: stalepath timer | HIGH (bounds stale retention) | MEDIUM | P1 |
| Helper: EoR detection | HIGH (defines end of stale period) | MEDIUM | P1 |
| Restarting: R bit in OPEN | HIGH (peer helper activation) | LOW | P1 |
| Restarting: Selection_Deferral_Timer | HIGH (prevents premature convergence) | HIGH | P1 |
| TCP-MD5 (RFC 2385) | HIGH (production ISP requirement) | MEDIUM | P1 |
| Configurable stalepath-time | MEDIUM (tuning) | LOW | P2 |
| TCP-AO (RFC 5925) | MEDIUM (stronger crypto, newer) | HIGH | P2 |
| GR state in gRPC | LOW (visibility only) | LOW | P2 |
| LLGR (RFC 9494) | LOW (GR extension) | HIGH | P3 |
| BFD integration | HIGH for GR correctness | HIGH (separate protocol) | P3 (v2.2) |

---

## Graceful Restart Behavioral Reference

### Timer Summary

| Timer | Owner | Default | Purpose |
|-------|-------|---------|---------|
| restart_time (in GR capability) | Restarting speaker advertises it | Recommend <= HOLDTIME | Tells helpers how long to retain stale routes |
| stalepath-time | Helper configures it | 360s (FRR default) | Upper bound on stale retention regardless of restart_time |
| Selection_Deferral_Timer | Restarting speaker | 120s (suggested) | Max time to wait for EoRs before running decision process |

The effective stale retention duration is `MIN(peer's advertised restart_time, local stalepath-time)`.

### EoR Detection (IPv4 Unicast)

An UPDATE message is an EoR marker for IPv4 unicast when:
- Withdrawn Routes Length = 0 (2 bytes of zeros)
- Total Path Attribute Length = 0 (2 bytes of zeros)
- No NLRI bytes follow

This is the minimum-length UPDATE (23 bytes total: 19-byte header + 4 bytes of length fields). Any UPDATE with more content is NOT an EoR.

### Correct Helper State Machine

```
[Peer TCP drops, peer had GR capability]
    --> Mark all peer routes stale in Adj-RIB-In
    --> Start stalepath timer
    --> Retain stale routes in Loc-RIB and FIB
    --> Wait for peer to reconnect

[Peer reconnects, sends new OPEN with GR capability]
    --> Accept session
    --> New UPDATEs replace stale routes one-by-one

[EoR received from peer]
    --> Delete all REMAINING stale routes for that peer
    --> Run decision process
    --> Cancel stalepath timer

[Stalepath timer fires before EoR]
    --> Delete all stale routes
    --> Run decision process

[Peer reconnects but sends OPEN WITHOUT GR capability]
    --> Immediately delete all stale routes
    --> Run decision process
```

### TCP-MD5 API (Linux)

```c
struct tcp_md5sig {
    struct sockaddr_storage tcpm_addr;  // peer address
    u8  tcpm_flags;                     // TCP_MD5SIG_FLAG_PREFIX for prefix matching
    u8  tcpm_prefixlen;                 // for prefix match (TCP_MD5SIG_EXT only)
    u16 tcpm_keylen;                    // key length (max TCP_MD5SIG_MAXKEYLEN = 80)
    u32 __tcpm_pad;
    u8  tcpm_key[TCP_MD5SIG_MAXKEYLEN]; // key bytes
};
setsockopt(fd, IPPROTO_TCP, TCP_MD5SIG_EXT, &sig, sizeof(sig));
```

Must be called: before `connect()` for outgoing sessions; before first `accept()` for incoming sessions (set on the listener socket with the peer address). Requires `CONFIG_TCP_MD5SIG=y` in kernel config (default on Ubuntu/Debian/Fedora).

### TCP-AO Key API (Linux >= 6.7)

Three setsockopt operations:
- `TCP_AO_ADD_KEY` — add a Master Key Tuple (algorithm, key bytes, SendID, RecvID)
- `TCP_AO_DEL_KEY` — remove a key (cannot remove the last key from an active TCP-AO connection)
- `TCP_AO_INFO` — rotate current key (update RNextKeyID to signal preferred receive key)
- `TCP_AO_GET_KEYS` — enumerate keys on a socket

Key algorithms: HMAC-SHA1 (mandatory), AES-CMAC-128 (optional per RFC 5926). Linux defaults: HMAC-SHA1.

---

## Competitor Feature Analysis

| Feature | FRRouting (FRR) | BIRD 2.x | v2.0 Plan |
|---------|-----------------|----------|-----------|
| GR helper role (RFC 4724 §4.2) | Full; stalepath-time configurable (default 360s); EoR detection per AFI/SAFI | Full; configurable restart time | P1 — full implementation |
| GR restarting speaker role (RFC 4724 §4.1) | Full; Selection_Deferral_Timer configurable | Full | P1 — full implementation |
| GR + Enhanced Route Refresh coordination | FRR skips BoRR/EoRR send when no GR capability; bug #16126 | Full | Already handled via v1.1 decision to not advertise ERR cap 70 without GR |
| TCP-MD5 (RFC 2385) | Per-peer password; applied to both listener and outgoing sockets | Per-peer password; applied to listener | P1 — TCP_MD5SIG_EXT setsockopt |
| TCP-AO (RFC 5925) | Supported since FRR 9.0 (released 2023); HMAC-SHA1 default | Supported in BIRD 2.14+ | P2 — higher API complexity; kernel 6.7+ required |
| LLGR (RFC 9494) | Supported; enabled with `neighbor X graceful-restart-helper activate llgr` | Supported | Anti-feature for v2.0; v2.1+ |
| BFD + GR coordination | Full; recommended; `neighbor X bfd` enables sub-second GR trigger | Full | Anti-feature for v2.0; v2.2 |

---

## Sources

- [RFC 4724 — Graceful Restart Mechanism for BGP](https://www.rfc-editor.org/rfc/rfc4724) — complete behavioral spec; helper and restarting speaker procedures; timer values; EoR detection format
- [RFC 2385 — Protection of BGP Sessions via TCP MD5 Signature](https://www.rfc-editor.org/rfc/rfc2385) — MD5 signing mechanism; what is signed; key management constraints
- [RFC 5925 — TCP Authentication Option](https://www.rfc-editor.org/rfc/rfc5925) — MKT framework; SNE replay protection; algorithm agility; migration from TCP-MD5
- [Linux kernel TCP-AO documentation](https://docs.kernel.org/networking/tcp_ao.html) — setsockopt API (TCP_AO_ADD_KEY, TCP_AO_DEL_KEY, TCP_AO_INFO, TCP_AO_GET_KEYS); race conditions; per-socket limitations
- [Linux kernel 6.7 changelog — TCP-AO merged](https://kernelnewbies.org/Linux_6.7) — confirms TCP-AO landed in 6.7 (January 2024)
- [BGP Graceful Restart Considered Harmful — ipSpace.net (2024)](https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/) — operational case: GR + BGP-only timer detection causes 5-minute outages; BFD dependency analysis
- [TCP MD5 blog post — habets.se (2019)](https://blog.habets.se/2019/11/TCP-MD5.html) — TCP_MD5SIG_EXT struct fields; Linux listener socket caveat; C code reference
- [FRR BGP documentation](https://docs.frrouting.org/en/latest/bgp.html) — FRR GR configuration; stalepath-time default 360s; TCP-MD5 per-peer password config
- [RFC 9494 — Long-Lived Graceful Restart for BGP](https://www.rfc-editor.org/rfc/rfc9494) — LLGR mechanism; why it extends GR complexity significantly

---
*Feature research for: BGP Graceful Restart (RFC 4724) + TCP peer authentication (RFC 2385 / RFC 5925) — OpenRouter v2.0*
*Researched: 2026-03-20*
