# Pitfalls Research

**Domain:** BGP Graceful Restart (RFC 4724) and TCP session authentication (RFC 2385 / RFC 5925) — adding to an existing Rust BGP implementation that already has full attribute pipeline, per-session capability tracking, Route Refresh (RFC 2918 + RFC 7313 BoRR/EoRR), MRAI timers, and FRR + BIRD interop validated
**Researched:** 2026-03-20
**Confidence:** HIGH (critical pitfalls verified against RFCs, FRR issue tracker, Linux kernel documentation, and direct inspection of v1.1 source)

---

## Critical Pitfalls

### Pitfall 1: Advertising GR Capability Without Full EoR Generation

**What goes wrong:**
When the Graceful Restart capability (code 64) is advertised in the OPEN message, helper peers (FRR, BIRD, Junos) hold stale routes from the restarting speaker until either an End-of-RIB marker is received or the restart timer expires (up to 4095 seconds; FRR default 120 seconds). If the restarting speaker re-establishes the session but does not send EoR after completing its initial UPDATE burst, helper peers retain stale routes indefinitely — effectively for the full restart timer duration. Users see convergence delays of 2+ minutes on every session restart, which is worse than no GR at all.

This is not hypothetical. The ipSpace blog (January 2024) documented that GR can cause 5+ minute convergence delays in production networks precisely because implementations advertise the capability without ensuring correct EoR delivery. The existing v1.1 codebase explicitly avoided advertising GR capability for this reason (PROJECT.md decision log).

**Why it happens:**
Developers add the capability code to `encode_capabilities` as a first step ("turn on GR"), then implement EoR generation as a separate later step that is sometimes deprioritized or missed. The FSM transitions to Established and route advertisements begin, but no code path triggers the EoR UPDATE at the end of the Adj-RIB-Out burst.

**How to avoid:**
Implement EoR generation and GR capability advertisement in the same phase, never separated. The EoR for IPv4 unicast is an UPDATE message with empty WITHDRAWN ROUTES (2 bytes of length = 0) and empty PATH ATTRIBUTES (2 bytes of length = 0), and empty NLRI. This must be sent after the full Adj-RIB-Out has been sent to the peer on session establishment. Gate the capability advertisement on a feature flag; only enable it once EoR is tested end-to-end.

In the v1.1 session.rs, the `ReportSessionEstablished` action triggers route re-advertisement. The EoR send must be the final action after the advertisement burst completes — not after the OPEN exchange.

**Warning signs:**
- FRR `show bgp neighbors X.X.X.X` shows "Graceful restart information: End-of-RIB NOT received" minutes after the session re-establishes
- Session reconnects but FRR takes 120+ seconds to install updated routes
- BIRD logs "graceful restart timer running" well after the new session is established

**Phase to address:**
GR Phase 1 (capability advertisement + EoR generation). Must be a single atomic deliverable. Do not split across phases.

---

### Pitfall 2: FSM Does Not Model the GR Helper State — Stale Routes Deleted on Session Drop

**What goes wrong:**
The v1.1 FSM handles session drops by emitting `ReportSessionDown`, which causes `AdjRibIn::remove_peer()` to be called, immediately deleting all routes from that peer. This is correct behavior without GR. With GR, when a peer restarts and its TCP connection drops, the helper MUST NOT delete the peer's routes — it must mark them as stale and retain them for the restart timer duration. The current `Route` struct has no `stale` flag, and `AdjRibIn` has no timer-based retention mechanism.

If GR capability is advertised without adding helper-mode route retention, the implementation incorrectly deletes routes on TCP disconnect exactly as it did before GR — making the advertised GR capability a lie that confuses peers into waiting for a restart that never completes correctly.

**Why it happens:**
The FSM state machine correctly models the six RFC 4271 states (Idle, Connect, Active, OpenSent, OpenConfirm, Established). GR helper mode requires a new implicit state that lives alongside the FSM: "retaining stale routes for peer X." Developers add the capability advertisement without redesigning the route retention model to accommodate this parallel state.

**How to avoid:**
Add a `stale: bool` field to the `Route` struct (or a separate stale-flag overlay in `AdjRibIn`). Add a per-peer GR timer stored in the session or peer manager. On TCP disconnect from a GR-capable peer: mark all routes for that peer as stale and start the restart timer instead of calling `remove_peer()`. On restart timer expiration: purge stale routes. On EoR receipt: purge remaining stale routes for that peer and cancel the timer.

The helper timer must be driven by a Tokio timer in the peer task, not by the FSM (which is pure and produces no I/O). Add a new `PeerEvent::GrRestartTimerExpired` to the event channel.

**Warning signs:**
- Routes from a restarted peer vanish from the RIB immediately when its TCP session drops, despite GR being negotiated
- `show bgp neighbors` on FRR helper shows "Routes are not retained" while you expect retention
- Decision process selects alternate paths immediately on peer TCP down rather than waiting

**Phase to address:**
GR Phase 1 (helper mode). Must be implemented alongside the stale-flag Route change. Verify: kill the peer's BGP process, confirm routes remain stale in RIB for configured restart timer duration.

---

### Pitfall 3: EoR and BoRR/EoRR Ordering Violation — Premature Stale Route Cleanup

**What goes wrong:**
RFC 7313 §3 mandates a strict ordering between Enhanced Route Refresh markers and GR EoR markers: a speaker that supports GR MUST NOT send a BoRR for an AFI/SAFI before it sends the EoR for that AFI/SAFI. Symmetrically, a GR-capable receiver MUST ignore any BoRRs received before the EoR for a given AFI/SAFI.

The v1.1 implementation already sends BoRR/EoRR for Route Refresh without advertising GR capability — this was safe under v1.1. In v2.0, when GR capability is added, the sequencing constraint activates. If a route refresh is triggered (either by the peer sending ROUTE-REFRESH or by `SoftReconfigIn`) while GR is active and the EoR has not yet been sent in the current session, the BoRR emission violates RFC 7313 ordering. The receiving peer (FRR) may interpret the BoRR as an EoR substitute and prematurely clean up stale routes, causing a brief routing hole.

**Why it happens:**
The v1.1 Route Refresh code and the new GR code live in different modules. The route refresh handler knows whether a route refresh is in progress but has no awareness of whether a GR EoR has been sent for the current session. The interaction is subtle and unlikely to be caught in tests that do not exercise both features simultaneously.

**How to avoid:**
Track per-session EoR sent status (a `bool eor_sent` field in negotiated session state, set to true after EoR is emitted). Gate BoRR emission on `eor_sent == true`. If a route refresh is requested before EoR has been sent, either defer the BoRR or send the full refresh without the BoRR/EoRR framing (RFC 2918-style, which is always safe). Add an explicit test that triggers a route refresh immediately after session establishment, before EoR, and verifies that no BoRR precedes the EoR.

**Warning signs:**
- FRR logs "End-of-RIB received before BoRR" or similar sequencing warnings
- Stale routes from a restarting peer are cleared before the full GR hold period elapses
- Route refresh during session startup causes a brief RIB inconsistency

**Phase to address:**
GR Phase 1 (EoR generation) + GR Phase 2 (restarting speaker). Test as an interaction between route refresh and GR, not in isolation.

---

### Pitfall 4: Restarting Speaker Does Not Defer Route Selection

**What goes wrong:**
RFC 4724 §4.1 requires that the restarting speaker defer route selection for each AFI/SAFI until: (a) it receives EoR from a GR-capable peer, or (b) the Selection_Deferral_Timer expires (RFC 4724 recommends 360 seconds as an upper bound). If route selection is not deferred, the restarting speaker selects best paths based on a partial view of the network immediately after session establishment, potentially installing suboptimal or temporarily incorrect routes in the FIB and advertising them to other peers.

The v1.1 decision process in `decision/select.rs` runs immediately on route receipt with no deferral mechanism. Adding the restarting speaker role without deferral produces a router that advertises GR capability and sends EoR correctly but internally makes premature path selections — violating RFC 4724 restarting speaker requirements.

**Why it happens:**
The restarting speaker role is harder to implement than the helper role. Many implementations add helper mode first (hold stale routes for peers) and deprioritize the restarting speaker's own deferral requirement. The deferral only matters during the restart window, so it is invisible in normal steady-state testing.

**How to avoid:**
Implement a per-peer `eor_received: bool` flag in the RIB manager or decision process. After session establishment (and clearing of GR stale routes from the previous session), hold route selection for each peer until either its EoR arrives or the Selection_Deferral_Timer fires. Selection_Deferral_Timer should be configurable; default 360 seconds per RFC 4724. The timer is global (fires if any peer's EoR is delayed too long), not per-peer. In the Tokio actor model, the RIB manager task can hold a `SelectionDeferralTimer` that gates the decision run.

**Warning signs:**
- Immediately after restart, the router advertises a route that will be superseded once a slower peer finishes sending its RIB
- Routing loops or suboptimal paths persist briefly after restart and then self-correct (sign of premature selection)
- Selection_Deferral_Timer never fires in tests (selection deferred forever if EoR from a peer is never received due to a bug)

**Phase to address:**
GR Phase 2 (restarting speaker role). Separate from helper mode (Phase 1). Test by simulating a slow peer that sends EoR late.

---

### Pitfall 5: TCP-AO Requires Linux 6.7+ — No Graceful Fallback to TCP-MD5

**What goes wrong:**
TCP-AO (RFC 5925) support was merged into Linux kernel 6.7 (released January 2024). The `TCP_AO_ADD_KEY` setsockopt constant and the associated kernel subsystem do not exist on kernels before 6.7. A Containerlab lab running on a host with kernel 6.6 or earlier will fail at the setsockopt call with `ENOPROTOOPT` — "Protocol not available." The error is easily confused with a Rust FFI binding error or a missing kernel module.

Additionally, TCP-AO and TCP-MD5 cannot coexist on the same socket. RFC 5925 explicitly prohibits it, and the Linux kernel enforces this: once TCP-AO keys are added, TCP-MD5 keys are rejected with `EINVAL`, and vice versa. A per-peer configuration that allows mixing auth types on the same listening socket is architecturally impossible on Linux.

**Why it happens:**
The lab environment (Containerlab on Ubuntu 22.04) ships kernel 5.15 LTS or 6.2, both of which predate TCP-AO support. Developers assume that implementing the setsockopt calls is sufficient, not checking whether the host kernel version supports the feature.

The OS running Containerlab is Ubuntu 22.04 with kernel 6.8.0-100 (confirmed from env). This is above 6.7, so TCP-AO IS available in the current lab environment. However, any deployment target running < 6.7 will fail silently at startup.

**How to avoid:**
At startup, attempt `setsockopt(TCP_AO_ADD_KEY)` on a test socket and check for `ENOPROTOOPT`. If it fails, log a clear error and fall back to TCP-MD5 if configured, or refuse to start the peer with a diagnostic message. Do not silently proceed with an unauthenticated session when authentication was requested.

Implement TCP-AO and TCP-MD5 as separate, non-composable strategies on a per-peer basis. The peer configuration must specify exactly one: `auth: None`, `auth: Md5(password)`, or `auth: TcpAo { key, algo }`. The listener socket must set auth keys before `listen()`, not after `accept()`.

Verify the kernel version at build time or startup: `uname -r` check or probe via the setsockopt probe pattern above.

**Warning signs:**
- `setsockopt(TCP_AO_ADD_KEY)` returns `ENOPROTOOPT` at peer initialization
- FRR or BIRD rejects TCP connections silently (auth mismatch when you expect AO but the kernel falls back to no auth)
- Session establishes but drops immediately with NOTIFICATION when the remote uses TCP-AO and the local side is running on kernel < 6.7

**Phase to address:**
TCP Auth Phase 1 (TCP-MD5 first, validate kernel probing). TCP-AO Phase 2 with explicit kernel version check at startup.

---

### Pitfall 6: TCP-MD5 Must Be Set on the Listen Socket Before Accept, Not After

**What goes wrong:**
The Linux `TCP_MD5SIG` setsockopt requires that the key be set on the socket that will receive the connection — either the listening socket (before `accept()`) or the connected socket (before the peer sends the first SYN). For a passive BGP speaker (listening for inbound connections), the MD5 key must be set on the `TcpListener` socket BEFORE calling `accept()`. Setting it on the `TcpStream` returned by `accept()` fails: the TCP handshake already happened without authentication, and the kernel rejects the attempt to add MD5 to an established connection.

In Rust with Tokio, `TcpListener::accept()` returns a `TcpStream`. The MD5 key must be set on the `TcpListener` via raw file descriptor with `setsockopt(TCP_MD5SIG)` before the first `accept()` call. The `nix` crate does not have a typed `TCP_MD5SIG` wrapper as of early 2026; this requires `libc::setsockopt` via `std::os::unix::io::AsRawFd`.

**Why it happens:**
Tokio's async API abstracts away the socket lifecycle. Developers think of `accept()` as the connection point and try to add authentication after receiving the new stream, which is too late. The setsockopt call on the returned `TcpStream` either succeeds silently (no effect) or returns an error, depending on kernel version.

**How to avoid:**
Before calling `TcpListener::bind()` (or immediately after), use `socket2` crate to create the socket with full control, set `TCP_MD5SIG` via setsockopt with the peer address and key, then call `listen()` and hand the socket to Tokio with `TcpListener::from_std()`. The `socket2` crate provides `SockRef::from(&listener)` for setting options on a bound but not yet listening socket.

For the active side (outgoing connection), set `TCP_MD5SIG` on the socket before `connect()`.

**Warning signs:**
- Inbound BGP sessions from MD5-authenticated peers fail TCP handshake silently (peer sees MD5 signature, local side has no key → connection reset at TCP layer, never reaches BGP OPEN)
- `setsockopt(TCP_MD5SIG)` returns `EBUSY` or `EINVAL` when called on an accepted `TcpStream`
- FRR shows "MD5 authentication failed" in neighbor debug output

**Phase to address:**
TCP Auth Phase 1 (TCP-MD5). Socket lifecycle test: verify MD5 session establishment with FRR in Containerlab before implementing TCP-AO.

---

### Pitfall 7: FRR Helper Mode Bug — Routes Removed Immediately on First Session Drop

**What goes wrong:**
FRR issue #20995 (reported against FRR 10.x) documents a FRR bug: when BGP goes down on a GR-capable peer for the first time, FRR removes routes immediately without honoring the GR restart timer. On subsequent down/up cycles, FRR correctly applies the restart timer. This means the first test of "does GR work?" will produce a false negative — routes disappear immediately, leading developers to conclude their GR implementation is broken when the bug is actually in FRR's helper behavior on first failure.

A related FRR issue (#8425): FRR incorrectly withdraws routes on graceful restart capable routers when the NOTIFICATION is received (rather than TCP disconnect). RFC 4724 only activates helper mode on TCP disconnect, not on NOTIFICATION — but RFC 8538 extends GR to cover NOTIFICATIONs. The interaction between these two behaviors is inconsistent in FRR.

**Why it happens:**
FRR's GR helper initialization path has a condition that fails to set the restart timer on the first BGP down event. This is a FRR bug unrelated to your implementation. However, it will look like your GR implementation is failing.

**How to avoid:**
For GR interop testing against FRR:
1. Do the first session drop and ignore the result (FRR bug).
2. Do the second session drop and verify routes are retained with stale flag for the restart timer duration.
3. Test against BIRD as a helper as well — BIRD's GR helper behavior is more RFC-compliant on first failure.

Document this FRR quirk in test plans so the "first failure looks wrong" behavior does not cause incorrect debugging of your implementation.

Additionally: do not send a NOTIFICATION before dropping the TCP session during restart simulation. Drop the TCP connection directly (without NOTIFICATION) to trigger GR helper mode. If NOTIFICATION is sent, RFC 8538 applies and FRR may not honor GR for that case without RFC 8538 negotiation.

**Warning signs:**
- First GR test: routes removed immediately from FRR RIB despite GR being negotiated
- Second GR test (without restarting FRR): routes retained correctly for restart timer
- BIRD helper correctly retains routes on first failure while FRR does not

**Phase to address:**
GR Phase 1 (helper mode validation). Document explicitly in integration test plan.

---

### Pitfall 8: Enhanced Route Refresh (Code 70) Now Unlockable — But Still Requires GR Capability per FRR #16126

**What goes wrong:**
In v1.1, Enhanced Route Refresh (RFC 7313, capability code 70) was skipped because FRR issue #16126 showed that FRR requires GR capability (code 64) to be present before it will honor BoRR/EoRR markers. The workaround was to send BoRR/EoRR without advertising code 70. In v2.0, GR capability will be advertised — this unlocks the ability to also advertise code 70. However, the order of operations matters: code 70 must NOT be advertised in an OPEN until code 64 is also present in the same OPEN. Advertising code 70 without code 64 in the same OPEN triggers the FRR #16126 bug.

If code 70 is added to `encode_capabilities` in a preparatory commit before code 64 is added, and integration tests run against FRR in between, route refresh will silently break — FRR will receive ROUTE-REFRESH requests but not respond, and the v1.1 workaround (send BoRR/EoRR without advertising code 70) will no longer suppress the issue because now code 70 IS advertised.

**Why it happens:**
Incremental capability rollout: add code 70 in one commit, add code 64 in another. FRR #16126 activates the moment code 70 is advertised without code 64.

**How to avoid:**
Add GR capability (code 64) and Enhanced Route Refresh capability (code 70) to `encode_capabilities` in the same commit, atomically. Run integration tests only after both are present in the OPEN. In the capability list, ensure code 64 appears — order within the OPEN does not matter for correctness per RFC 5492, but adding them together prevents the intermediate broken state.

**Warning signs:**
- Route refresh requests are sent (BoRR emitted) but FRR never responds with updated routes
- FRR `show bgp neighbors X detail` shows "Route refresh capability: advertised and received" but routes are not refreshed
- This is the exact v1.1 symptom of FRR #16126, now re-triggered

**Phase to address:**
GR Phase 1 (capability advertisement). Commit code 64 and code 70 together. Verify route refresh still functions correctly after adding both.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Advertise GR capability without implementing EoR send | "GR is enabled" milestone marker | Helpers hold stale routes forever; convergence delay 2+ minutes every restart | Never — advertise only after EoR is tested |
| Skip restarting speaker deferral timer | Simpler implementation, no deferred selection state | RFC 4724 violation; suboptimal routes advertised immediately after restart | Never for a standards-compliant implementation |
| Store stale-route flag only in AdjRibIn, not propagated to Loc-RIB | Avoids Loc-RIB changes | Stale routes may win best-path selection and be FIB-installed despite being stale | Never — stale routes must not be installed in FIB |
| Set TCP-MD5 key after accept() | Simpler Rust async code | Key set too late; TCP handshake already done without auth; sessions unauthenticated | Never |
| Skip TCP-AO kernel version probe at startup | Simpler initialization | Silent failure: peer configured with AO runs unauthenticated on kernel < 6.7 | Never if AO is configured |
| Share a single TCP listener for both MD5 and AO peers | Single listener simplification | Linux kernel rejects mixing MD5 and AO keys on same socket | Never — one listener per auth type required |
| Implement helper mode without a stale-route expiry timer | Initial prototype simplicity | Stale routes never purged if GR restart never completes; RIB accumulates dead routes | Never |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| FRR GR helper, first failure | Assume first session drop will retain routes; conclude implementation is broken | Expect FRR bug #20995: routes removed on first failure; validate on second failure; also test against BIRD |
| FRR GR helper, NOTIFICATION | Send NOTIFICATION before TCP disconnect expecting GR to activate | Drop TCP without NOTIFICATION for RFC 4724 GR; RFC 8538 required for NOTIFICATION-triggered GR |
| FRR Enhanced Route Refresh (code 70) | Add code 70 before code 64 in OPEN | Always add code 64 (GR) and code 70 (Enhanced RR) in the same commit/OPEN |
| BIRD GR helper | Assume BIRD behaves like FRR for GR interop | BIRD is stricter: it checks Forwarding State bit in GR capability; ensure F bit is set correctly for preserved AFIs |
| BIRD GR administrative shutdown | Test GR by using `birdc disable peer` | BIRD sends NOTIFICATION on administrative disable, which BIRD does NOT treat as GR-triggering; drop TCP directly instead |
| TCP-MD5, Tokio | Set `TCP_MD5SIG` on `TcpStream` after `accept()` | Set `TCP_MD5SIG` on `TcpListener` before `accept()` using `socket2` or raw fd via libc |
| TCP-AO on kernel < 6.7 | Assume AO is available; fail at runtime with cryptic error | Probe at startup with `setsockopt(TCP_AO_ADD_KEY)` on a test socket; log and fall back or abort |
| TCP-AO and TCP-MD5 on same socket | Configure mixed auth on a single listener | Separate listeners or separate peer groups per auth type; Linux kernel prevents mixing on same socket |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| Scanning all RIB routes on GR timer expiry to find stale entries | O(n) scan at timer fire across full RIB | Index stale routes per peer at mark time; use `HashMap<PeerAddr, Vec<Prefix>>` to track stale set | At ~50k routes with 5+ GR peers restarting simultaneously |
| Rerunning full decision process for every stale route purged individually | Decision engine invoked once per prefix on stale cleanup | Batch purge: remove all stale routes for a peer, then run decision once | At ~10k routes on GR timer fire |
| TCP-MD5 key setup cost at accept() time (raw setsockopt per connection) | High setup latency for bursty inbound connections | Pre-set key on listener socket; no per-connection key setup required | Unlikely bottleneck at BGP scale (few peers) |

---

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Accepting BGP sessions from GR-capable peer on TCP disconnect without verifying the peer BGP ID matches the previous session | A spoofed TCP connection from a third party could be treated as a GR restart, causing stale route retention for a peer that is not actually restarting | On new session OPEN during GR hold period, verify BGP ID in the new OPEN matches the BGP ID of the peer whose GR timer is running |
| Using TCP-MD5 key from the previous session after GR (stale key material) | If keys rotate during GR, the new connection uses the old key, which may not authenticate | Store auth configuration in PeerConfig (immutable), not in ephemeral session state; re-read PeerConfig on every reconnect |
| Silently proceeding without authentication when `setsockopt` fails | Session runs unauthenticated despite authentication being configured | Treat any `setsockopt(TCP_MD5SIG/TCP_AO_ADD_KEY)` failure as a fatal peer initialization error; log and refuse to connect |
| Accepting inbound TCP connection without verifying auth is set on the listen socket | First connection before key is set may succeed without authentication | Set auth keys on listener before calling `listen()`, not lazily on first `accept()` |

---

## "Looks Done But Isn't" Checklist

- [ ] **GR capability advertisement:** Code 64 is present in the OPEN message AND EoR is sent after the initial Adj-RIB-Out burst — verify by capturing packets: EoR must appear after all route UPDATE messages, not before
- [ ] **GR helper mode:** On peer TCP disconnect, routes are marked stale (not removed), and the stale-route expiry timer starts — verify by killing the peer process and checking the RIB still contains stale-flagged routes
- [ ] **GR helper expiry:** When the restart timer fires without EoR received, all stale routes for that peer are removed and a decision run is triggered — verify by setting a short restart timer (10s) and not restarting the peer
- [ ] **GR helper on EoR receipt:** When EoR is received from a restarted peer, remaining stale routes for that peer are flushed — verify by restarting the peer quickly and confirming stale routes clear only after EoR, not before
- [ ] **Restarting speaker deferral:** After own restart, route selection is deferred until EoR is received from all GR-capable peers or Selection_Deferral_Timer fires — verify by delaying a peer's EoR artificially and confirming no routes are exported during deferral window
- [ ] **EoR + BoRR ordering:** If route refresh occurs during GR session setup, BoRR is not sent before the EoR has been sent — verify by triggering SoftReconfigIn during session establishment and confirming BoRR follows EoR in the packet capture
- [ ] **Enhanced Route Refresh unlocked:** Capability code 70 is advertised AND route refresh still works correctly against FRR — verify by triggering a route refresh after adding code 70 and confirming FRR responds with routes
- [ ] **TCP-MD5 set before accept:** The MD5 key is set on the TcpListener socket before any accept() call — verify by checking that FRR (with MD5 configured) successfully establishes a BGP session on the first attempt, not just after retry
- [ ] **TCP-AO kernel probe:** Startup logs show either "TCP-AO available" or "TCP-AO not available (kernel < 6.7)" rather than silently proceeding — verify by running on a < 6.7 kernel (or mocking the probe) and confirming the diagnostic
- [ ] **Stale routes not FIB-installed:** Stale routes during GR hold period are NOT installed in the FIB (they retain the previous FIB entry, which comes from the forwarding-state-preserved routes) — verify by checking `ip route` during GR hold period

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| GR capability advertised without EoR (stale routes held indefinitely) | LOW | Remove code 64 from `encode_capabilities`; sessions will converge immediately again; add EoR logic before re-enabling |
| Helper mode not implemented (routes removed on disconnect) | HIGH | Add `stale: bool` to `Route`; add per-peer GR timer in peer task; change `remove_peer` to `mark_stale_and_start_timer`; re-run full GR helper test suite |
| TCP-MD5 set after accept() (no auth on inbound sessions) | MEDIUM | Refactor listener to use `socket2` for socket creation; set key before `listen()`; test all inbound session cases |
| TCP-AO on wrong kernel (ENOPROTOOPT) | LOW | Add kernel probe at startup; log diagnostic; configure fallback to MD5 or no-auth |
| FRR #16126 re-triggered (code 70 without code 64) | LOW | Add code 64 to `encode_capabilities` in same commit as code 70; re-run route refresh tests |
| Stale routes installed in FIB during GR hold | MEDIUM | Add stale-flag check in FIB programming path; only install non-stale routes; retain previous FIB entry for stale prefixes |

---

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| GR capability without EoR generation | GR Phase 1 — capability + EoR together | Packet capture: EoR UPDATE appears after all initial route UPDATEs |
| Helper mode not implemented | GR Phase 1 — helper mode | Kill peer BGP process; routes remain stale for restart timer duration |
| EoR + BoRR ordering violation | GR Phase 1 — EoR generation | Trigger route refresh during session startup; BoRR never precedes EoR |
| Restarting speaker deferral missing | GR Phase 2 — restarting speaker | Delay a peer's EoR; confirm no route selection during deferral window |
| FRR helper bug (first failure) | GR Phase 1 — integration test plan | Document and test on second failure; validate correct behavior against BIRD |
| Enhanced Route Refresh (code 70) re-triggering FRR #16126 | GR Phase 1 — capability advertisement | Add codes 64+70 atomically; verify route refresh works with FRR post-GR |
| TCP-MD5 set after accept() | TCP Auth Phase 1 | Inbound MD5 session from FRR succeeds on first attempt |
| TCP-AO kernel version not probed | TCP Auth Phase 2 | Startup probe logged; graceful error on old kernels |
| TCP-AO and TCP-MD5 coexistence on same socket | TCP Auth Phase 2 | Per-peer auth type is exclusive; mixing is config-rejected |
| Stale routes not flagged in Route struct | GR Phase 1 (data model) | `Route.stale` field exists; stale routes visible in gRPC GetOperationalState |
| Stale routes installed in FIB | GR Phase 1 (data model) | `ip route` shows previous forwarding entries, not stale replacements |

---

## Sources

- [RFC 4724 — Graceful Restart Mechanism for BGP](https://www.rfc-editor.org/rfc/rfc4724.html) — Capability format, EoR definition, helper and restarting speaker procedures, Selection_Deferral_Timer
- [RFC 8538 — Notification Message Support for BGP Graceful Restart](https://www.rfc-editor.org/rfc/rfc8538.html) — N bit, hard reset, NOTIFICATION-triggered GR
- [RFC 7313 — Enhanced Route Refresh Capability for BGP-4](https://www.rfc-editor.org/rfc/rfc7313.html) — BoRR/EoRR ordering relative to EoR (§3 interaction rules)
- [RFC 2385 — Protection of BGP Sessions via the TCP MD5 Signature Option](https://www.rfc-editor.org/rfc/rfc2385.html) — TCP-MD5 setsockopt semantics
- [RFC 5925 — The TCP Authentication Option](https://www.rfc-editor.org/rfc/rfc5925.html) — TCP-AO master key tuple, algorithm negotiation
- [TCP Authentication Option Linux implementation — kernel.org](https://docs.kernel.org/networking/tcp_ao.html) — `TCP_AO_ADD_KEY`, `TCP_AO_DEL_KEY`, `TCP_AO_INFO` setsockopt reference; no port matching limitation; MD5/AO coexistence prohibition; accept() race condition
- [BGP Graceful Restart Considered Harmful — ipSpace.net (Jan 2024)](https://blog.ipspace.net/2024/01/bgp-graceful-restart-harmful/) — GR causes 2-5+ minute convergence delays; do not advertise without full EoR implementation
- [FRR issue #20995 — Routes removed immediately on first BGP down without honoring GR restart timer](https://github.com/frrouting/frr/issues/20995) — FRR helper bug: first failure bypasses restart timer
- [FRR issue #8425 — BGP incorrectly withdraws routes on GR capable routers](https://github.com/FRRouting/frr/issues/8425) — NOTIFICATION path does not activate GR helper without RFC 8538
- [FRR issue #16126 — BGP does not refresh routes without GR capability](https://github.com/FRRouting/frr/issues/16126) — FRR ties BoRR/EoRR handling to GR capability code 64
- [Linux Kernel 6.7 — TCP-AO merged](https://9to5linux.com/linux-kernel-6-7-officially-released-this-is-whats-new) — TCP-AO available from Linux 6.7 (January 2024)
- [TCP-AO BGP Labs — ipSpace.net](https://bgplabs.net/basic/9-ao/) — Practical TCP-AO configuration and BGP authentication setup
- [TCP MD5 — blog.habets.se](https://blog.habets.se/2019/11/TCP-MD5.html) — TCP_MD5SIG setsockopt on listen sockets; IPv4/IPv6 complications
- [GoBGP issue #2524 — Graceful restart causes slow initialization](https://github.com/osrg/gobgp/issues/2524) — Real-world GR deferral timer interaction causing slow startup
- [BIRD BGP Graceful Restart and BFD — bird-users mailing list](https://bird.network.cz/pipermail/bird-users/2016-December/010757.html) — BIRD only activates GR if session does not close cleanly; administrative shutdown defeats GR

---

*Pitfalls research for: OpenRouter v2.0 — Graceful Restart (RFC 4724) and TCP session authentication (RFC 2385 / RFC 5925)*
*Researched: 2026-03-20*
