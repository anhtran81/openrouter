# Pitfalls Research

**Domain:** Rust-based BGP/software router implementation
**Researched:** 2026-03-19
**Confidence:** HIGH (critical pitfalls verified against RFCs, FRR bug tracker, CVE databases, and production BGP implementation postmortems)

---

## Critical Pitfalls

### Pitfall 1: Ignoring RFC 7606 — Session Reset on Any Malformed UPDATE

**What goes wrong:**
The naive implementation of RFC 4271 section 6.3 resets the entire BGP session on any attribute error in an UPDATE message. When a peer sends a route with a malformed optional-transitive attribute, your router sends NOTIFICATION and tears down the session. The malformed route is still in the peer's RIB, so when the session re-establishes, the peer immediately re-advertises the same route and the session tears down again — a permanent flapping loop.

This is a real-world attack vector: in 2023, researchers demonstrated that a single malformed optional-transitive attribute injected into the BGP stream caused widespread session cascades across multiple vendor implementations.

**Why it happens:**
RFC 4271 originally specified session reset as the response to UPDATE errors. This is what developers implement first. RFC 7606 (2015) revised this to "treat-as-withdraw" or "attribute-discard" depending on the attribute type, but it is easy to overlook because it is a separate RFC rather than an update to the core spec.

**Consequences:**
Permanent session-flap loop with any peer that advertises routes with malformed optional-transitive attributes. Session flap withdraws all routes from the peer, causing traffic disruption.

**Prevention:**
Implement RFC 7606 error handling from the start, not as an afterthought. Per attribute type:
- Well-known mandatory attributes with errors: session reset (correct)
- Optional non-transitive attributes: attribute-discard (discard the attribute, keep the route)
- Optional transitive attributes: treat-as-withdraw (drop only the affected NLRI, keep session)
- NEXT_HOP errors: treat-as-withdraw

Never session-reset for optional attribute errors. The four responses are: session reset, AFI/SAFI disable, treat-as-withdraw, attribute discard — choose per the RFC 7606 attribute-type table, not a blanket rule.

**Detection:**
- BGP session flaps immediately after re-establishment with a specific peer
- Session up/down cycle that repeats on a fixed interval matching the reconnect timer
- Peer is FRR/BIRD and the session is stable elsewhere but flaps with your implementation

**Phase to address:**
Phase implementing UPDATE message parsing — build RFC 7606 handling into the UPDATE parser before any integration testing with FRR peers.

---

### Pitfall 2: Treating Wire Data as Trusted — Panicking on Malformed Input

**What goes wrong:**
BGP receives data over TCP from peers. In Rust, out-of-bounds array indexing causes a panic rather than a buffer overflow, but a panic crashes the bgpd process entirely. A malformed BGP OPEN or UPDATE message (intentional or accidental) from a peer can kill your daemon.

CVE-2022-40302, CVE-2022-40318, CVE-2022-43681 in FRRouting 8.4 all involved out-of-bounds reads on malformed BGP OPEN messages. CVE-2023-38406 was a buffer overflow from a zero-length NLRI in FlowSpec UPDATEs. These are bugs in production-quality software — a from-scratch implementation will have them unless explicitly tested.

**Why it happens:**
Unit tests use well-formed packets. The developer never tests with truncated messages, zero-length fields, or attribute length fields that exceed the message boundary. Rust's bounds checks make the code "memory safe" but panics are still daemon crashes.

**Consequences:**
Any peer (or an attacker on the network) can crash the daemon by sending a single malformed message. Since BGP runs as a background process, the crash may not be immediately noticed.

**Prevention:**
- Parse all wire data with explicit length validation before any indexing — check that the claimed attribute length does not exceed remaining bytes before reading
- Use `checked_add`, `get()` (which returns `Option`), and `?` error propagation throughout the parser
- Return `Err(ParseError)` on any malformed input; never `unwrap()` or `expect()` on externally-sourced data
- Write a fuzz corpus: use `cargo-fuzz` or `AFL` against the message parser from day one
- Test with truncated messages at every byte boundary

**Detection:**
- Any `unwrap()` or `expect()` call in message parsing code paths
- Parser functions that take a raw `&[u8]` and index without bounds checking
- No fuzz tests in the test suite

**Phase to address:**
Phase implementing message parsing (OPEN, UPDATE, KEEPALIVE). Add fuzz harness in the same phase, not later.

---

### Pitfall 3: Incomplete FSM — Missing State Transitions Cause Silent Failures

**What goes wrong:**
RFC 4271 section 8 specifies 28 distinct events across 6 states (Idle, Connect, Active, OpenSent, OpenConfirm, Established). Most developers implement the happy path: Idle → Connect → OpenSent → OpenConfirm → Established → receive routes. The error states — particularly what happens when you receive an unexpected message type in a non-Established state — are skipped. The result is silent state machine corruption: the peer sends a KEEPALIVE in OpenSent state; your FSM ignores it instead of sending a NOTIFICATION with FSM Error; your router drifts out of sync with the peer.

A documented FRR bug (issue #5588) was exactly this: FRR failed to send NOTIFICATION with FSM Error when receiving NOTIFICATION in OpenSent state, as required by RFC 4271 section 8.2.2.

**Why it happens:**
The happy path is tested first. Error transitions require deliberately sending malformed state machine sequences, which is hard to test manually. Developers move on before the full FSM is complete.

**Consequences:**
Session hangs in non-Established state indefinitely. Peers using strict implementations (OpenBGPD is stricter than FRR) will not establish sessions. Intermittent session failures under simultaneous restart conditions.

**Prevention:**
Implement the FSM as an exhaustive match on `(current_state, event)` tuples — every combination must have an explicit arm, even if the arm is "send NOTIFICATION, transition to Idle." Use Rust's exhaustive enum matching: if you add a new state or event without handling all combinations, the compiler errors.

RFC 6608 added subcodes for FSM errors. Implement the correct subcode for each unexpected-message-in-state error (OpenSent, OpenConfirm, Established), not just a generic FSM error code.

**Detection:**
- FSM implemented as `if/else` chains rather than exhaustive `match`
- No test cases for "receive wrong message type in state X"
- Peers that use strict error checking (OpenBGPD is stricter than FRR) fail to establish sessions

**Phase to address:**
Phase 1 (BGP session establishment). Make the FSM exhaustive before moving to UPDATE processing.

---

### Pitfall 4: iBGP Next-Hop Not Resolved — Routes Installed but Unreachable

**What goes wrong:**
iBGP does not modify the NEXT_HOP attribute. A route received from an iBGP peer carries the NEXT_HOP of the originating eBGP router. If there is no IGP route to that next-hop address, the route is installed in the BGP RIB but cannot be installed in the FIB — it is a "BGP RIB failure." Traffic is blackholed silently.

In this project's topology (iBGP peers within the same AS, no OSPF/IS-IS), routes will consistently fail next-hop resolution unless `next-hop-self` is applied on eBGP-to-iBGP redistribution, or the FIB stub-routes the next-hops via static configuration.

**Why it happens:**
eBGP peering works fine because the NEXT_HOP is directly connected. iBGP breaks silently because the routing table lookup fails and the route is simply not installed — no error is surfaced unless you explicitly check RIB failure state.

**Consequences:**
iBGP session shows Established and routes appear in `show bgp`, but no traffic is forwarded. The failure is invisible without explicit next-hop reachability logging.

**Prevention:**
- Implement next-hop-self as a mandatory feature alongside iBGP, not an optional add-on
- When installing a route to FIB, log explicitly when next-hop lookup fails ("route X.X.X.X/Y rejected: next-hop Z.Z.Z.Z not reachable")
- In the test topology, configure static routes to eBGP next-hops on all iBGP peers, or use next-hop-self consistently

**Detection:**
- iBGP session Established but no routes appearing in the routing table
- `show bgp` shows routes as "valid" but they are not in the FIB
- Ping to learned prefixes fails even though BGP shows the route

**Phase to address:**
Phase implementing iBGP and route reflectors. Make next-hop-self a required feature of that phase, not deferred.

---

### Pitfall 5: Route Reflector Cluster-ID Not Set — Double-Reflection Loop

**What goes wrong:**
When deploying redundant route reflectors (two RRs serving the same cluster), both RRs must share the same cluster-id. If cluster-id is not explicitly set, each RR uses its own router-id as the cluster-id. Since the cluster-ids differ, each RR does not recognise the other's reflected routes as coming from its own cluster — it re-reflects them. Routes are double-reflected, creating unnecessary RIB churn and potentially routing loops.

RFC 4456 specifies two loop-prevention attributes: ORIGINATOR_ID (the BGP Identifier of the original route advertiser) and CLUSTER_LIST (the sequence of cluster-ids the route has traversed). Both must be checked.

**Why it happens:**
Route reflector loop prevention via CLUSTER_LIST is only tested when two RRs are deployed. Single-RR labs pass all tests. The second RR is added later and the cluster-id oversight is not caught until production.

**Consequences:**
With two RRs and mismatched cluster-ids, route counts in client RIBs can double. In pathological topologies, persistent routing loops can form. RFC 4456 cluster-id loop prevention is the only mechanism stopping this.

**Prevention:**
- Always configure an explicit cluster-id on route reflectors, even in single-RR setups (makes adding a second RR safe later)
- When implementing RR logic: if a received UPDATE contains your own cluster-id in the CLUSTER_LIST, discard the route — this is the loop prevention check
- Separately, check ORIGINATOR_ID: if the route's ORIGINATOR_ID matches your own BGP Identifier, discard it
- Test with two RRs in the Containerlab topology before declaring RR support complete

**Detection:**
- RIB scale grows unexpectedly when a second RR is added
- Routes from the same prefix appear multiple times with different CLUSTER_LIST entries
- BGP table on RR clients is larger than expected

**Phase to address:**
Phase implementing route reflector support. Cluster-id handling and loop prevention are required features of that phase.

---

### Pitfall 6: Connection Collision Not Handled — Simultaneous TCP Open Creates Duplicate Sessions

**What goes wrong:**
When two BGP speakers both initiate a TCP connection to each other simultaneously (each trying to connect to port 179 of the other), two parallel TCP connections are established. Without collision detection, both sessions complete the OPEN exchange and both reach Established state. Now two BGP sessions exist between the same pair of routers. Behaviour is undefined — routes may be double-counted, withdrawn routes may be missed on one session.

RFC 4271 section 6.8 specifies a deterministic resolution: compare BGP Identifiers; the connection initiated by the higher-valued BGP Identifier is kept, the other is closed with CEASE notification.

**Why it happens:**
In lab testing, one side is always the initiator. Collision only manifests when both routers restart simultaneously or when NAT/firewall causes the local TCP connection to appear to the remote side before the remote's outbound connection. Easy to miss in unit tests.

**Consequences:**
Duplicate sessions cause route counts to double, split-brain route selection, and spurious route withdrawals when one session drops.

**Prevention:**
Track all in-progress TCP connections per peer address. On receipt of an OPEN message in OpenConfirm state, check for existing connections in OpenConfirm or Established state. If a collision is detected, apply the BGP Identifier comparison and send CEASE on the losing connection.

**Detection:**
- Two sessions listed for the same peer address in diagnostics
- Sporadic route oscillation after simultaneous restarts of both peers
- `netstat` showing two TCP connections to the same remote port 179

**Phase to address:**
Phase 1 (BGP session establishment). Implement collision detection when implementing the TCP listener alongside the TCP connector.

---

### Pitfall 7: tokio::select! Cancel Safety — Lost BGP Messages on Peer Task Shutdown

**What goes wrong:**
Rust async with Tokio is the natural choice for a multi-peer BGP daemon (one task per peer). The BGP peer task loop typically uses `tokio::select!` to race between: reading from the TCP socket, processing timer events (hold timer, keepalive timer), and receiving administrative commands from the main task. If `TcpStream::read_buf()` is in a `select!` branch and another branch fires first, the read future is dropped. On the next iteration, a new read future is created — but partially-consumed bytes in a local buffer may be discarded, causing a partial BGP message to be silently dropped.

The Tokio documentation explicitly warns: "`AsyncReadExt::read` is cancel-safe but `AsyncBufReadExt::read_line` and `read_until` are not." Custom framing logic holding intermediate state in a local variable inside the `select!` arm inherits cancel-unsafety from the application code, not the underlying I/O primitive.

**Why it happens:**
`TcpStream::read()` is cancel-safe according to Tokio docs, but reading a full BGP message requires multiple reads and framing. If the framing logic holds intermediate state in a local variable inside the `select!` arm rather than in a persistent buffer, that intermediate state is lost when the future is cancelled.

**Consequences:**
Sporadic session corruption under load: a BGP UPDATE is partially received, the partial message is discarded, and the next message is parsed starting at the wrong byte boundary, triggering a parse error that resets the session. Intermittent, hard to reproduce, not caught in unit tests.

**Prevention:**
- Use a persistent read buffer (`BytesMut`) owned by the peer task, not ephemeral buffers inside `select!` arms
- Use `tokio_util::codec::Framed` with a custom `BGPMessageCodec` implementing `Decoder` — this handles framing and buffering correctly across cancellations
- Never hold partial-parse state in variables inside a `select!` arm; always store it in the task's persistent state

**Detection:**
- Sporadic "message too short" or "unexpected message type" parse errors
- Sessions drop randomly under load but work perfectly in isolation
- No `BytesMut` or codec in peer task code — framing done ad hoc

**Phase to address:**
Phase 1 (session establishment). Choose the framing architecture before writing any message parsing code. Switching from ad-hoc reads to a codec later requires rewriting the peer I/O layer.

---

### Pitfall 8: BGP Decision Process Applied Incorrectly — Wrong Best-Path Selected

**What goes wrong:**
The BGP best-path selection algorithm in RFC 4271 section 9.1.2 has a specific ordering of 13 steps. Developers often implement a partial ordering, skip tiebreaker steps, or apply steps in the wrong sequence. The result: a different route is selected than what FRR would select for the same RIB.

The three subtlest mistakes:
1. **MED comparison across different ASes**: MED is only compared when routes are from the same neighbouring AS (same first AS in AS_SEQUENCE). Comparing MED across all routes is wrong and can cause routing loops (documented in MikroTik's BGP implementation).
2. **LOCAL_PREF applied to eBGP routes**: LOCAL_PREF is an iBGP-only attribute. eBGP routes without LOCAL_PREF must be treated as having the default value (100) — not zero, not undefined.
3. **WEIGHT is Cisco-proprietary**: RFC 4271 does not define WEIGHT. It is a local Cisco preference. FRR supports it, but it is not exchanged between peers. If you model it as a BGP attribute in your data structures, you will try to encode it into UPDATE messages, which will confuse peers.

**Why it happens:**
The decision process looks like a simple sort, but the edge cases are numerous. Each step only applies to routes surviving all previous steps. MED's conditional comparison is non-obvious. WEIGHT's non-standard status is only documented in vendor-specific literature.

**Consequences:**
Your router selects a different best-path than FRR for identical route sets. Traffic takes the wrong path. The discrepancy is invisible until you compare `show bgp` output side by side.

**Prevention:**
- Implement the decision process as a multi-stage comparator function with explicit unit tests for each step
- Write tests specifically for MED behaviour with same-AS vs different-AS routes
- Cross-validate results against FRR: inject the same routes into both, compare selected best-path
- Track which attributes are local-only (never wire-encoded) vs wire attributes

**Detection:**
- FRR selects a different best-path than your router for the same set of routes
- MED values are compared even when routes are from different ASes
- No unit tests for path selection tiebreakers

**Phase to address:**
Phase implementing BGP path selection and RIB. Before integration testing, unit-test every step of the decision process.

---

### Pitfall 9: Missing SendHoldTimer — Stale Sessions on Dead TCP Peers

**What goes wrong:**
A BGP peer's TCP receive window fills to zero (due to the peer being overwhelmed, a kernel bug, or network issues). Your router can no longer send KEEPALIVE messages. The remote peer's hold timer eventually expires and it closes the session. Your router, however, has not received a hold timer expiry event from its own perspective (since it received nothing saying the peer is gone), and continues using stale routing information.

RFC 9687 (2024) introduced the SendHoldTimer to solve this. Without it, implementations have no way to detect that they are stuck sending into a full TCP window.

**Why it happens:**
RFC 4271 only specifies a hold timer for received messages. There is no RFC requirement to monitor whether your own sends are completing. RFC 9687 is new (2024) and not in the original BGP specification developers typically read.

**Consequences:**
Your router holds stale routes for an indefinitely long time after a peer effectively becomes unreachable. Traffic continues to be forwarded to a dead next-hop.

**Prevention:**
Implement SendHoldTimer: start it when entering Established state, restart it on every successful BGP message send. If the timer expires (default: 2x negotiated HoldTime or 8 minutes, whichever is larger), close the TCP connection and transition to Idle. Log "Send Hold Timer Expired" with the appropriate NOTIFICATION code.

**Detection:**
- Sessions that do not converge to Idle after a peer becomes unreachable at the TCP level
- `ss -t` or `netstat` shows a TCP connection in `CLOSE_WAIT` with data pending in the send buffer
- BGP table retains routes from a peer that has clearly become unreachable

**Phase to address:**
Phase 1 (session establishment) — add SendHoldTimer alongside the receive hold timer.

---

### Pitfall 10: 4-Byte ASN Interoperability — AS_TRANS and AS4_PATH Confusion

**What goes wrong:**
RFC 6793 adds 4-byte AS number support via capability negotiation. When peering with a 2-byte-only peer (or a peer that does not advertise the 4-byte-ASN capability), AS numbers above 65535 cannot be represented in AS_PATH. The 4-byte-capable speaker must use the placeholder AS_TRANS (23456) in AS_PATH and carry the real path in the separate AS4_PATH attribute.

Common mistakes:
1. Not advertising the 4-byte-ASN capability in the OPEN message, so AS4_PATH is never exchanged
2. Advertising 4-byte capability but not handling the AS4_PATH reconstruction when receiving from a 2-byte peer
3. Using an AS number > 65535 in a topology where some peers only support 2-byte ASNs, without AS_TRANS substitution — the path becomes corrupted

FRR defaults to 4-byte ASNs and always advertises the capability. If your implementation does not advertise this capability, FRR will still peer (it falls back gracefully) but AS paths with high ASNs will be truncated.

**Why it happens:**
Most tutorial topologies use 2-byte AS numbers (65000, 65001) that fit in both formats, so the issue never manifests in simple labs. The difference only surfaces when using ASNs in the 4-byte range or when peering with old equipment.

**Consequences:**
AS_PATH corruption for any AS number > 65535. Loop detection fails because the corrupted path does not contain the real AS numbers. BGP routing tables diverge between old and new speakers in mixed environments.

**Prevention:**
- Always advertise the 4-byte-ASN capability (RFC 6793) in your OPEN message
- Implement AS4_PATH and AS4_AGGREGATOR attribute handling
- Use only 2-byte-range AS numbers in the initial test topology to avoid triggering this path until explicitly tested

**Detection:**
- FRR logs "cannot encode 4-byte ASN in 2-byte AS_PATH field"
- AS_PATH in received routes shows 23456 (AS_TRANS) instead of expected AS numbers
- Loop detection fails to prevent a route from being accepted when it should be rejected

**Phase to address:**
Phase implementing UPDATE message encoding. Advertise 4-byte-ASN capability in OPEN from day one even if initial test topology uses 2-byte ASNs.

---

## Moderate Pitfalls

### Pitfall 11: eBGP Multihop Not Configured — Loopback Peering Fails in Containerlab

**What goes wrong:**
When BGP peers are configured to use loopback addresses (a common production practice for stability), eBGP sessions fail silently. eBGP uses TTL=1 by default, which means packets are discarded at the first router hop. A loopback address is not directly connected — it requires at least one forwarding step — so the TTL expires before reaching the peer.

In Containerlab with FRR, if you configure `neighbor <loopback-ip> remote-as X` without `neighbor <loopback-ip> ebgp-multihop 2`, the session will never establish. FRR logs this as a TCP connection timeout rather than a BGP-level error, making it hard to diagnose.

**Why it happens:**
Physical peering in labs always uses directly-connected interface IPs, where TTL=1 works. Loopback peering is only attempted when replicating production topologies, and the multihop requirement is a commonly overlooked operational detail.

**Prevention:**
- When using loopback-based peering in any topology, always configure `ebgp-multihop 2` on both sides
- On your router implementation, support configuring per-peer TTL for outbound TCP connections (set IP_TTL socket option)
- In Containerlab topologies, prefer interface IP peering for simplicity in the initial phases

**Detection:**
- Session stays in Active/Connect state indefinitely with no NOTIFICATION received
- `tcpdump` on the peer shows TCP SYN arriving but TTL=0 on the outer hop
- FRR logs show TCP connection refused or timeout, not a BGP error

---

### Pitfall 12: FRR Capabilities Mismatch — Unsupported Capability Causes Reject Instead of Negotiation

**What goes wrong:**
FRR advertises several capabilities in its OPEN message by default: Route Refresh (RFC 2918), 4-byte ASNs (RFC 6793), Graceful Restart (RFC 4724), and Add-Path (RFC 7911) among others. A strict implementation that sends NOTIFICATION on receipt of any unrecognised capability will reject FRR's OPEN, failing session establishment.

RFC 5492 specifies the correct behaviour: unrecognised capabilities MUST be silently ignored, not rejected. Only if a required capability is absent should the session be rejected (using "Unsupported Capability" NOTIFICATION with the list of unsupported required capabilities).

A related FRR issue (GitHub #6915): FRR failed to establish with Cisco IOS 16.03 due to a capability negotiation mismatch — this pattern repeats across any pair of implementations with differing capability assumptions.

**Why it happens:**
A developer implementing capabilities for the first time only knows about the capabilities they are implementing. They code "if I receive a capability I don't understand, reject it" instead of "ignore it."

**Prevention:**
- Implement the OPEN message parser to silently skip unrecognised capabilities
- Only reject if a capability you require is absent
- Log unknown capabilities at DEBUG level for diagnostic purposes

**Detection:**
- NOTIFICATION with error code 2 (OPEN Message Error), subcode 7 (Unsupported Capability) immediately after OPEN exchange
- FRR establishes sessions with other implementations but not yours

---

### Pitfall 13: Hold Timer Negotiation — Using Configured Value Instead of Negotiated Minimum

**What goes wrong:**
RFC 4271 section 4.2 specifies that the hold timer used for a session is the minimum of the hold times advertised by both peers. A common mistake is to use your locally-configured hold time rather than `min(your_holdtime, peer_holdtime)`. If your peer advertises a smaller hold time, you will be sending keepalives at the correct interval but your hold timer is set to a longer value — your router tolerates gaps in keepalives that the peer considers a session failure.

Related: the keepalive interval must be one-third of the negotiated hold time, not one-third of the configured hold time.

**Why it happens:**
In a homogeneous lab where both sides use the same configured hold time, the negotiated minimum equals both configured values and the bug is invisible.

**Prevention:**
After OPEN exchange, always compute: `negotiated_holdtime = min(my_holdtime, peer_holdtime)`. Set the hold timer and keepalive timer from this negotiated value, not from the local configuration.

**Detection:**
- Session drops when one peer uses a lower hold time than the other
- Keepalive messages sent less frequently than one-third of the peer's configured hold time

---

### Pitfall 14: RIB / FIB Coupling — Installing Unresolvable Routes into Kernel

**What goes wrong:**
BGP routes cannot be installed in the FIB (kernel routing table) if the next-hop is not reachable. Naively attempting to install every BGP route directly to the kernel FIB via netlink results in RTNETLINK errors ("RTNETLINK answers: Network is unreachable") for any route whose next-hop is not locally reachable. These errors must be handled gracefully, not panicked on.

The deeper mistake is conflating the BGP RIB (all received routes) with the FIB (what's actually forwarding traffic). They are separate data structures. The BGP RIB holds routes that fail next-hop resolution; the FIB holds only routes that can be used for forwarding. A route in BGP RIB with "next-hop unresolvable" is valid BGP state.

**Why it happens:**
The minimal implementation installs routes to the kernel as they arrive. This works when all next-hops are directly connected. It breaks silently when a route's next-hop requires recursive lookup through another BGP route or when the IGP has not converged.

**Prevention:**
- Maintain a separate in-memory FIB
- Only attempt kernel route installation for routes with a resolvable next-hop
- Implement recursive next-hop resolution: BGP next-hop → IGP route → directly connected
- Log RIB failure state explicitly (FRR calls this "RIB failure")

**Detection:**
- `ip route show` shows no entries despite routes being present in the BGP table
- Netlink errors logged when routes are installed
- Routes show "valid" in BGP RIB but "not best" due to next-hop unreachable

---

### Pitfall 15: TCP MD5 Authentication — Kernel Socket Option Requires Platform-Specific Code

**What goes wrong:**
BGP TCP MD5 authentication (RFC 2385) is commonly enabled on production FRR deployments. MD5 is not implemented in the BGP layer — it is a kernel-level TCP socket option (`TCP_MD5SIG`) set before the connection is accepted or established. Rust's `std::net::TcpStream` does not expose this option. Setting it requires:
1. Using a platform-specific crate (e.g., the `socket2` crate with `TcpKeepalive` or direct `setsockopt` via libc)
2. Configuring the option before the TCP handshake completes (for inbound: before `accept()`, for outbound: before `connect()`)
3. The kernel must have `CONFIG_TCP_MD5SIG=y` compiled in — container environments sometimes do not have this

An implementation that does not support TCP MD5 cannot peer with FRR nodes that have `password` configured on the neighbor.

**Why it happens:**
TCP MD5 is rarely needed in lab environments. Developers skip it entirely since it is not an RFC 4271 feature. The requirement surfaces only when testing against an FRR that has MD5 configured.

**Prevention:**
- Do not configure MD5 passwords on FRR peers in the lab unless explicitly testing MD5 support
- If implementing MD5, use the `socket2` crate for `setsockopt(TCP_MD5SIG)` before the TCP handshake
- Verify `CONFIG_TCP_MD5SIG` is enabled in the host kernel before relying on it

**Detection:**
- TCP connection established but BGP session immediately fails (FRR sends RST to connections without expected MD5)
- FRR logs "MD5 authentication failed" for incoming connections

---

## Minor Pitfalls

### Pitfall 16: NOTIFICATION Message Sent After TCP Close

**What goes wrong:**
RFC 4271 requires sending a NOTIFICATION before closing the TCP connection. Some implementations close the TCP socket and then try to send the NOTIFICATION, which fails because the socket is already closed. The peer never receives the NOTIFICATION and has to wait for its hold timer to expire before detecting the session close.

**Prevention:**
Always send the NOTIFICATION on the socket, then call `shutdown(Write)` to half-close, then close the socket. Do not close the socket before sending the NOTIFICATION.

---

### Pitfall 17: UPDATE Packing — One Route Per UPDATE Message

**What goes wrong:**
RFC 4271 and RFC 4277 both emphasise that multiple NLRI (routes) sharing the same set of path attributes SHOULD be packed into a single UPDATE message. Sending one UPDATE per route wastes bandwidth and TCP buffer space, and triggers UPDATE rate limiting in peers. A large initial table dump (hundreds of routes) sent as individual UPDATEs can cause the peer to close the session due to UPDATE flood or hold timer expiry during processing.

**Prevention:**
Batch routes with identical path attributes into single UPDATE messages. When advertising the Adj-RIB-Out to a new peer (initial table dump), sort routes by attribute set and pack all routes with the same attributes into a single UPDATE message.

---

### Pitfall 18: Route Withdrawal Does Not Clear Path Attributes

**What goes wrong:**
A WITHDRAW UPDATE in BGP carries only the NLRI (prefixes) being withdrawn — no path attributes. Implementations that store path attributes as part of the route in their RIB must ensure that withdrawing a route removes the entire entry, including its stored attributes. If the route is later re-announced, fresh path attributes must be used, not stale cached ones.

**Prevention:**
Treat WITHDRAW as "delete this NLRI from Adj-RIB-In" with no attribute retention. Never re-use cached path attributes from a previous announcement for a re-announced route.

---

### Pitfall 19: AS_PATH Prepending Miscounted

**What goes wrong:**
AS_PATH prepending (advertising a route with your own AS repeated multiple times to make it appear longer) is a common traffic engineering technique. The AS_PATH length comparison in best-path selection counts the number of AS numbers in the AS_SEQUENCE segments only — AS_SET segments count as one regardless of size, and AS_CONFED_SEQUENCE is not counted at all.

A naive implementation that counts all elements in all segments will miscount AS_PATH length, breaking path selection when prepending is in use.

**Prevention:**
Count AS_PATH length as: sum of lengths of all AS_SEQUENCE segments. AS_SET counts as 1. AS_CONFED_SEQUENCE and AS_CONFED_SET count as 0.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Skip RFC 7606, implement simple session-reset on all errors | Simpler error handling code | Permanent session-flap loops with peers that send transitive attributes; interop failures | Never — implement RFC 7606 from the start |
| Use `unwrap()` in message parsing | Less boilerplate | Daemon crashes on any malformed packet from any peer | Never in parsing code paths |
| Single-threaded event loop for all peers | Simpler synchronisation | Session processing blocks all peers; one slow peer impacts all others | Acceptable for MVP if clearly documented; refactor before multi-peer testing |
| Hardcode IPv4 AFI/SAFI only | Avoids multiprotocol complexity | Requires rewrite of UPDATE parsing when IPv6/MP-BGP added later | Acceptable given project scope (IPv4 BGP v1) |
| In-memory FIB only (no kernel route injection) | No raw socket / netlink complexity | Cannot test actual packet forwarding, only control-plane correctness | Acceptable for Phase 1–2; must address before end-to-end forwarding test |
| Skip hold-timer jitter | Simpler timer implementation | In multi-peer restarts, all hold timers fire simultaneously causing thundering herd reconnect | Low risk for lab use, but add jitter before multi-peer testing |
| Skip SendHoldTimer | One fewer timer to manage | Stale sessions on dead TCP peers go undetected indefinitely | Do not skip — implement alongside hold timer |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| FRR peering | Assume FRR accepts any NEXT_HOP in iBGP routes | FRR validates next-hop reachability strictly; use next-hop-self or ensure static routes to iBGP next-hops exist |
| FRR capabilities | Reject OPEN with unrecognised capabilities | Silently ignore unknown capabilities per RFC 5492; only FRR requires are Route Refresh and 4-byte ASNs |
| BIRD peering | Skip next-hop-self when replaying routes with arbitrary AS numbers | BIRD requires both correct AS numbers AND next-hop-self rewriting to accept routes; FRR is more lenient |
| Containerlab FRR nodes | Use FRR container's hostname as BGP peer address | Use the assigned container interface IP; FRR BGP peer address must match exactly what the TCP connection arrives from |
| Containerlab loopback peering | Forget ebgp-multihop | eBGP TTL defaults to 1; loopback peering requires `ebgp-multihop 2` on both sides AND the peer implementation must support setting IP_TTL on the outbound TCP socket |
| FRR optional attribute handling | Send routes with unknown optional-transitive attributes | FRR may forward these to BIRD which then closes the session (RFC 7606 cascade failure) |
| Containerlab networking | Assume Linux bridge behaviour matches router behaviour | Containerlab uses veth pairs; broadcast/multicast forwarding behaves differently; always use point-to-point links for BGP peering |
| TCP MD5 authentication | Implement TCP-level MD5 with userspace signing | TCP MD5 (`TCP_MD5SIG`) is a kernel socket option — requires setting via platform-specific socket options before accepting connections; Rust's std TcpStream does not expose this |
| FRR hold timer | Use default hold time 90s on your side, FRR configured at 30s | Negotiated hold time is the minimum — FRR at 30s overrides your 90s; keepalive interval must be computed from the negotiated 30s |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| Cloning the full RIB on every best-path recalculation | High memory usage, slow convergence on large route tables | Use an indexed RIB with change notifications; only recompute affected prefixes | At ~10k prefixes with frequent updates |
| Sending full Adj-RIB-Out to all peers on any route change | CPU spikes on every UPDATE received | Incremental UPDATE generation — track per-peer sent state, send only deltas | At ~5 peers with ~1k prefixes |
| Parsing BGP messages synchronously in the main event loop | All peers stall while one peer's large UPDATE is parsed | Parse in per-peer tasks; the actor model prevents one slow peer from blocking others | At ~3 peers sending simultaneous large UPDATEs |
| Storing routes as Vec<Attribute> requiring linear scan for attribute lookup | Slow path selection with many path attributes | Store attributes in a HashMap or fixed-offset struct for O(1) lookup | At ~100k routes |
| Allocating a new BytesMut per message read | Excessive allocator pressure under high UPDATE rate | Reuse a single per-connection read buffer; use `BytesMut::reserve()` | At high-frequency UPDATE bursts |
| One UPDATE per NLRI instead of packing | UPDATE flood, peer hold timer expiry during initial table dump | Pack all NLRIs with identical attributes into one UPDATE; batch Adj-RIB-Out announcements | During initial session establishment with > 100 routes |

---

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Accepting BGP sessions from any IP on port 179 | Any host on the network can peer with your router and inject arbitrary routes | Whitelist peer addresses; reject TCP connections from unconfigured sources before the BGP OPEN exchange |
| Not validating AS number in OPEN message against configured peer AS | An impostor peer passes the TCP connection but is accepted as a legitimate eBGP peer | Validate that the AS in the received OPEN matches the configured remote-as; send NOTIFICATION (Bad Peer AS) if not |
| Implementing TCP MD5 via userspace | MD5 signatures are not applied to SYN packets, defeating the protection | Use Linux `TCP_MD5SIG` socket option (kernel-level); accept that this requires unsafe platform-specific code or a crate that exposes it |
| Trusting NEXT_HOP attribute without validation | A peer could advertise routes with next-hop pointing to a third party, redirecting traffic | Validate NEXT_HOP is reachable and within expected address space; for eBGP, reject next-hops that are not the peer's IP |
| No hold timer — accepting idle TCP connections indefinitely | An attacker opens a TCP connection to port 179 and holds it without sending OPEN, consuming file descriptors | Enforce a connect timer; close TCP connections that do not complete OPEN exchange within a configurable timeout |

---

## "Looks Done But Isn't" Checklist

- [ ] **BGP session establishment:** Session reaches Established in happy path — verify it also correctly handles NOTIFICATION in OpenSent, duplicate OPEN in OpenConfirm, and hold timer expiry during handshake
- [ ] **UPDATE processing:** Routes appear in the RIB — verify RFC 7606 error handling: malformed optional attributes must not reset the session
- [ ] **iBGP peering:** iBGP session Established — verify routes are actually installed in FIB with reachable next-hops, not just present in BGP RIB with next-hop unresolved
- [ ] **Route reflector:** Routes reflected to clients — verify ORIGINATOR_ID loop prevention (routes must not be reflected back to their originator) and CLUSTER_LIST loop prevention (routes must not re-enter a cluster they passed through)
- [ ] **Path selection:** Best path selected — verify MED comparison only applies to routes from the same neighbouring AS; verify LOCAL_PREF comparison only applies to iBGP routes; verify WEIGHT is local-only and not wire-encoded
- [ ] **Multi-peer:** All peers functioning — verify that a hold timer expiry on peer A does not disrupt peers B and C (peer isolation in task model)
- [ ] **FRR interoperability:** Passes local unit tests — verify against live FRR session in Containerlab with actual route exchange, not just session establishment
- [ ] **KEEPALIVE timing:** Keepalives sent — verify keepalive interval is one-third of negotiated hold time (not the configured hold time — the negotiated minimum)
- [ ] **SendHoldTimer:** Timer started on Established, restarted on each send — verify session closes if TCP send blocks indefinitely
- [ ] **4-byte ASNs:** 4-byte-ASN capability advertised in OPEN — verify AS paths are correctly encoded/decoded when peering with FRR (which always uses 4-byte ASNs)

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| RFC 7606 not implemented, session flap loops with FRR | MEDIUM | Add RFC 7606 error handling to UPDATE parser; identify all error paths that incorrectly reset the session; targeted fix without full rewrite |
| `unwrap()` panics in parser on malformed input | LOW | Replace `unwrap()`/`expect()` with `?` propagation; add fuzz corpus to catch regressions; no architectural change needed |
| Incomplete FSM causing state desync | HIGH | Audit every FSM state/event combination against RFC 4271 table; likely requires rewriting FSM as exhaustive match; significant regression testing needed |
| iBGP routes not resolving next-hop | LOW | Add next-hop-self configuration to iBGP sessions in test topology; or add static routes for next-hops; no code change needed in most cases |
| Wrong best-path selection discovered in interop test | MEDIUM | Audit decision process step order against RFC 4271; add unit tests for each step; fix comparator function; may require re-announcing routes to converge |
| Codec/framing not cancel-safe, partial message loss | HIGH | Migrate from ad-hoc read buffers to `tokio_util::codec::Framed`; requires rewriting peer I/O layer; all message parsing tests must be re-run |
| Missing SendHoldTimer discovered after stale routes observed | LOW | Add timer as a new field in peer state; start/restart on established/send; close connection on expiry; no architectural change needed |
| 4-byte ASN capability not advertised | LOW | Add capability to OPEN message builder; add AS4_PATH attribute to UPDATE encoder/decoder; test with FRR topology |

---

## Phase-Specific Warnings

| Phase Topic | Likely Pitfall | Mitigation |
|-------------|---------------|------------|
| Session establishment (Phase 1) | Incomplete FSM — missing error transitions | Implement FSM as exhaustive match; test all state/event combinations before moving on |
| Session establishment (Phase 1) | Cancel-unsafe framing with tokio::select! | Use tokio_util::codec::Framed from the first commit; never switch architecture mid-project |
| Session establishment (Phase 1) | Missing SendHoldTimer | Implement alongside HoldTimer in the same phase |
| Message parsing (Phase 1) | Panics on malformed input | Add cargo-fuzz harness in Phase 1; run it before any integration testing |
| UPDATE processing (Phase 2) | RFC 7606 missing — session flap loops | Build RFC 7606 into UPDATE parser before first FRR integration test |
| UPDATE processing (Phase 2) | One UPDATE per NLRI | Implement UPDATE packing from the start; avoid architectural debt |
| iBGP + route reflector (Phase 3) | Next-hop not resolved | next-hop-self is a required feature of iBGP phase, not optional |
| iBGP + route reflector (Phase 3) | Missing cluster-id loop prevention | Test with two RRs before declaring RR complete |
| Path selection (Phase 2–3) | MED comparison across different ASes | Unit test MED same-AS vs different-AS before any cross-validation with FRR |
| FIB installation (Phase 4) | RIB/FIB conflation | Maintain separate in-memory FIB; install to kernel only for routes with resolved next-hops |
| Containerlab integration testing (Phase 5) | eBGP multihop for loopback peers | Configure ebgp-multihop 2 on loopback-based peers; support IP_TTL socket option |
| Containerlab integration testing (Phase 5) | FRR capabilities rejected | Test OPEN capability handling before end-to-end topology; send FRR an OPEN with all its default capabilities and verify acceptance |

---

## Sources

- [RFC 4271 — A Border Gateway Protocol 4 (BGP-4)](https://www.rfc-editor.org/rfc/rfc4271.html) — FSM specification, decision process, connection collision detection
- [RFC 7606 — Revised Error Handling for BGP UPDATE Messages](https://www.rfc-editor.org/rfc/rfc7606) — Attribute error handling that prevents session-reset loops
- [RFC 9687 — BGP-4 Send Hold Timer](https://www.rfc-editor.org/rfc/rfc9687.html) — SendHoldTimer for detecting stale sessions on blocked TCP sends (2024)
- [RFC 6793 — BGP Support for Four-Octet AS Number Space](https://www.rfc-editor.org/rfc/rfc6793.html) — 4-byte ASN encoding, AS_TRANS, AS4_PATH
- [RFC 6608 — Subcodes for BGP Finite State Machine Error](https://www.rfc-editor.org/rfc/rfc6608.html) — FSM error subcodes required when unexpected messages received
- [RFC 4277 — Experience with the BGP-4 Protocol](https://datatracker.ietf.org/doc/html/rfc4277) — Operational experience: UPDATE packing, MED pitfalls, buffer management
- [RFC 5492 — Capabilities Advertisement with BGP-4](https://datatracker.ietf.org/doc/html/rfc5492) — Unknown capabilities must be silently ignored
- [RFC 4456 — BGP Route Reflection](https://www.rfc-editor.org/rfc/rfc4456.html) — ORIGINATOR_ID and CLUSTER_LIST loop prevention
- [Grave flaws in BGP Error handling — Hacker News discussion](https://news.ycombinator.com/item?id=37305800) — Real-world cascading session failure from transitive attribute propagation; half a dozen vendors unpatched
- [FRR BGP documentation](https://docs.frrouting.org/en/latest/bgp.html) — FRR capability defaults, neighbour configuration, next-hop handling
- [FRR issue #6915 — BGP session fail with Cisco IOS due to capability mismatch](https://github.com/FRRouting/frr/issues/6915) — Capability negotiation interop failure
- [FRR issue #16877 — iBGP loopback not considered valid route](https://github.com/FRRouting/frr/issues/16877) — iBGP next-hop reachability change after FRR 7.5
- [BGP Route Reflector Cluster ID myths — ipSpace.net](https://blog.ipspace.net/2022/02/bgp-rr-cluster-myths/) — Double-reflection pitfall with mismatched cluster-ids
- [BGP Connection Collision Detection — Brian Larson](https://brianrlarson.blogspot.com/2014/07/bgp-connection-collision-detection.html) — Collision resolution walkthrough
- [Cancel safety in tokio::select! — Rust Forum](https://users.rust-lang.org/t/cancel-safety-in-async-and-tokio-select/92381) — Cancel safety semantics for Tokio futures
- [Dealing with cancel safety in async Rust — Oxide RFD 400](https://rfd.shared.oxide.computer/rfd/400) — Production-level analysis of cancellation safety patterns
- [MikroTik BGP best path selection algorithm routing loop bug](https://forum.mikrotik.com/viewtopic.php?t=186823) — Documented MED comparison mistake causing routing loops
- [CONFIG_TCP_MD5SIG missing in FRR — OpenWRT issue #16702](https://github.com/openwrt/packages/issues/16702) — Kernel TCP MD5 support requirement
- [Containerlab BGP with FRR — martimy/clab-bgp-frr](https://github.com/martimy/clab-bgp-frr) — Reference topology showing FRR peering configuration patterns

---

*Pitfalls research for: Rust-based BGP/software router (OpenRouter)*
*Researched: 2026-03-19*
