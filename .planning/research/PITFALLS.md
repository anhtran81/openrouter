# Pitfalls Research

**Domain:** Adding RPKI/ROV, Add-Path, BGP Roles/OTC, GTSM, and Shutdown Communication to existing Rust BGP router (v2.3)
**Researched:** 2026-03-23
**Confidence:** HIGH (RFC text verified for all five features, FRR/BIRD interop issues reviewed, codebase inspected directly for integration points)

---

## Critical Pitfalls

### Pitfall 1: RPKI "Fail Open" Not Implemented — Invalid Routes Accepted When RTR Disconnects

**What goes wrong:**
When the RTR connection to the RPKI validator drops (validator restart, network partition, crash), the VRP table becomes stale. If the implementation treats a disconnected RTR session as "no data" and falls through to accepting all routes unchecked, it silently disables ROV. If it treats disconnected RTR as "block all unknown routes", it incorrectly drops routes whose ROAs haven't expired yet. RFC 8210 §7 specifies explicit behavior: the router should retain the last-received VRP table and continue validating against it until the cache reconnects or the cache's configured expiry is exceeded.

The RPKI standard is designed to "fail open": if no valid VRPs are available for a prefix, the validation state is `NotFound` (not `Invalid`), and `NotFound` routes should still be accepted per RFC 7115. Dropping all routes on RTR disconnection would black-hole traffic for the ~35% of prefixes that currently have ROAs.

**Why it happens:**
Clearing the VRP table on RTR disconnection is the simplest state management: "if we have no fresh data, empty the cache." This feels conservative (safe default) but is actually the wrong behavior — it degrades ROV to a binary on/off rather than a graceful staleness handler.

**How to avoid:**
The RTR client actor must maintain two states independently:
1. `VrpTable`: the last successfully received set of VRPs, retained indefinitely until replaced by a fresh full refresh or the configurable expiry (default: 3600s per RFC 8210).
2. `RtrConnectionState`: `Connected`, `Reconnecting(backoff)`, or `Stale(since)`.

On RTR disconnection: keep `VrpTable` intact, change `RtrConnectionState` to `Reconnecting`. Only downgrade to `NotFound` for all prefixes if the staleness timer exceeds the configured expiry. Log a warning with the staleness duration so operators can monitor it.

```rust
// Correct: separate connection state from VRP data lifetime
struct RpkiState {
    vrps: VrpTable,                       // retained on disconnect
    connection: RtrConnectionState,        // tracks reconnect backoff
    last_refresh: Instant,
    expiry_secs: u64,                     // configurable, default 3600
}
```

**Warning signs:**
- All routes show `NotFound` immediately after RTR disconnects, even for prefixes with known ROAs
- ROV resumes instantly on RTR reconnect without a full reset handshake (implies old data was kept but state was wrong)
- No `staleness_since` timestamp in operational state output

**Phase to address:**
RPKI RTR client phase — the VRP store and connection state machine must separate data lifetime from connection health before any route-validation code is written.

---

### Pitfall 2: RTR Session ID Mismatch Not Handled — Stale VRPs After Cache Restart

**What goes wrong:**
RFC 8210 §5.1 assigns each cache instance a `Session ID` (16-bit value that changes when the cache restarts or resets). If the router reconnects to a cache that has restarted, the cache's `Session ID` will differ from what the router stored. If the router ignores this mismatch and attempts an incremental update (`Serial Query`) using the old serial number, the cache cannot serve a valid delta and must respond with a `Cache Reset` PDU. If the router treats `Cache Reset` as an error rather than a signal to flush and request a fresh table, the VRP store diverges from reality.

RFC 8210 §7: "If the router receives a Cache Reset, it MUST flush all data learned from that cache, then initiate a Reset Query." If the implementation instead logs a warning and retains stale VRPs without triggering a reset, invalid-origin routes will be incorrectly accepted as `Valid`.

**Why it happens:**
RTR state transitions involve four PDU types in the reset path (`Cache Reset → Reset Query → Cache Response → End of Data`). Implementations often handle the happy path (`Serial Query → Cache Response → incremental updates → End of Data`) correctly but skip the `Cache Reset` branch or mishandle it as a fatal error that tears down the session entirely.

**How to avoid:**
Implement the full RTR FSM per RFC 8210 §7:
- On `Session ID` mismatch at reconnect: send `Reset Query`, flush current VRP table.
- On `Cache Reset` PDU received: flush VRP table, send `Reset Query`.
- On `End of Data` PDU: mark VRP table as current, update serial number.
- Test with a validator that has been deliberately restarted between two RTR sessions (Routinator and StayRTR both support this).

```rust
// State machine entry for RTR reconnect
match (stored_session_id, received_session_id) {
    (Some(stored), received) if stored != received => {
        vrp_table.flush();
        send_pdu(ResetQuery)?;
    }
    _ => {
        send_pdu(SerialQuery { serial: last_serial })?;
    }
}
```

**Warning signs:**
- VRP table never resets after a validator restart in the integration test
- Logs show "unexpected Cache Reset PDU" treated as a fatal error rather than handled gracefully
- `Session ID` is stored but never compared on reconnect

**Phase to address:**
RPKI RTR client phase — RTR FSM must handle `Cache Reset` before integration testing with a real validator.

---

### Pitfall 3: RPKI Validation State Not Wired Into the BGP Decision Process

**What goes wrong:**
The ROV feature is implemented in two parts: (1) the RTR client that populates a VRP table, and (2) the validation check in the decision process that uses that table to filter or prefer routes. Implementing the RTR client without wiring it into the decision process means the feature compiles and passes unit tests but has no effect on routing. BGP will still select `Invalid` origin routes when they have higher local preference.

A second failure mode: the validation check is wired in but placed at the wrong step. RFC 6811 §5 / RFC 7115 specifies that ROV should be consulted *before* local-preference comparison, so that a `Valid` route wins over an `Invalid` route regardless of local-pref. Placing the validation check after local-pref means an operator-configured `LOCAL_PREF = 500` on an invalid route overrides the ROV decision.

The existing decision process in `src/decision/select.rs` uses a `step_*` chain — `step_local_pref → step_as_path_length → …`. Adding ROV at the wrong step (e.g., at the end) produces a silent correctness bug.

**Why it happens:**
RTR client and decision process integration are in different modules. The RTR client is a straightforward network client; integrating it into the decision process requires passing the VRP table handle into the RibManager and threading it through the `compare_routes` function. This integration step is easy to defer ("we'll wire it up in the next phase") and then forget.

**How to avoid:**
Before writing the RTR client, define the integration interface:
```rust
// ValidationState must be computed for each route before decision process
pub enum ValidationState { Valid, NotFound, Invalid }
pub fn validate_origin(prefix: &Ipv4Net, origin_asn: u32, vrps: &VrpTable) -> ValidationState;
```

Add `validation_state: ValidationState` to `Route` and `RouteV6`. Add `step_rpki_validation(a, b)` as the first step in `compare_routes`, *before* `step_local_pref`. Invalidated routes should be filtered from Adj-RIB-Out (not just deprioritized) per operator policy, which means the filter belongs in the best-path selection, not just in the announcement path.

Write an integration test before the RTR client is functional: inject a VRP table directly and verify `Invalid` routes lose to `NotFound` routes, which lose to `Valid` routes.

**Warning signs:**
- `ValidationState` type exists but no `Route` field stores it
- `compare_routes` has no step referencing RPKI
- RTR client tests pass but no test verifies routing decisions change based on validity

**Phase to address:**
RPKI decision integration phase — must follow RTR client but must be designed before RTR client to define the interface.

---

### Pitfall 4: Add-Path Path ID Space Not Per-Session — Duplicate IDs Across Peers

**What goes wrong:**
RFC 7911 §3 defines Path Identifier as a 4-octet field that is "local to the BGP speaker" and scoped to a specific (AFI, SAFI, peer) tuple. The same `path_id` value can (and should) be reused across different peers — it is a per-session label, not a globally unique route identifier.

If the Path ID allocator is global (a single `AtomicU32` counter for all peers), two issues arise:
1. IDs grow indefinitely even as old paths are withdrawn. IDs should be recycled when paths are withdrawn from a session.
2. If paths are stored in the RIB with a global `(prefix, path_id)` key rather than `(prefix, peer_addr, path_id)`, a path from peer A with `path_id=1` and a path from peer B with `path_id=1` for the same prefix collide and one silently overwrites the other.

**Why it happens:**
A monotonically increasing counter is the easiest way to ensure uniqueness. It is correct for correctness (no duplicates) but wrong for scoping (same prefix from two peers gets different IDs when they should be independent) and for recycling (IDs accumulate without bound).

**How to avoid:**
Maintain a per-session `PathIdAllocator` (a small bitset or counter) inside each session's `AdjRibIn`. The RIB key for Add-Path routes must include the peer identifier:

```rust
// Adj-RIB-In key must include peer address for Add-Path
struct AdjRibInKey {
    prefix: Ipv4Net,
    path_id: u32,       // local to this session only
}
// Loc-RIB key when redistributing from Adj-RIB-In
struct LocRibKey {
    prefix: Ipv4Net,
    peer_addr: IpAddr,  // disambiguates same path_id from different peers
    path_id: u32,
}
```

Write a test with two peers advertising the same prefix — both with `path_id=1` (which is valid per RFC 7911) — and verify the Loc-RIB holds two independent entries.

**Warning signs:**
- Path ID is allocated from a global counter rather than a per-session allocator
- Loc-RIB key is `(prefix, path_id)` without a peer identifier
- Adding a second peer advertising the same prefix causes a route to disappear from the RIB

**Phase to address:**
Add-Path RIB phase — RIB key design must be correct before any path ID allocation code is written.

---

### Pitfall 5: Add-Path Capability Negotiation Direction Asymmetry Breaks UPDATE Encoding

**What goes wrong:**
RFC 7911 §4 defines the Add-Path capability as a list of `(AFI, SAFI, Send/Receive)` tuples. A session can be configured as:
- `Send` only: this speaker sends multiple paths, peer sends one path per prefix
- `Receive` only: peer sends multiple paths, this speaker sends one path per prefix
- `Send+Receive`: both sides send multiple paths

The critical encoding rule from RFC 7911 §3: "A BGP speaker MUST prepend a Path Identifier to UPDATE NLRI **only if** it has negotiated the Add-Path capability for the corresponding (AFI, SAFI) with Send capability." This means the encoding of `UPDATE` messages for a given peer depends on what was negotiated, not on a global flag.

If the codec uses a single global `add_path_enabled: bool` flag rather than a per-session per-direction capability table, it will encode Path ID fields for peers that did not negotiate `Send`, causing those peers to misparse the NLRI (they expect the standard 1-byte length prefix, not a 4-byte path ID prefix).

The existing `capabilities.rs` and `session.rs` track negotiated capabilities per session. The Add-Path capability adds two directional sub-capabilities that must both be tracked.

**Why it happens:**
"Add-Path is enabled or disabled per peer" is a natural simplification. The send/receive asymmetry is a detail in §4 that is easy to miss when reading RFC 7911 for the first time.

**How to avoid:**
Add explicit direction tracking to the Add-Path capability:
```rust
pub enum AddPathDirection { SendOnly, ReceiveOnly, SendReceive }
// In the per-session negotiated capabilities:
pub struct NegotiatedCapabilities {
    // ... existing fields ...
    pub add_path: Option<HashMap<(Afi, Safi), AddPathDirection>>,
}
```

Before encoding any UPDATE NLRI, check: "does this session have Add-Path Send negotiated for (AFI=1, SAFI=1)?" If not, use standard NLRI encoding. The codec must accept the per-session capability as a parameter rather than reading a global flag.

**Warning signs:**
- A single `bool` or `AtomicBool` controls Add-Path encoding globally rather than per-session
- FRR or BIRD peer reports malformed UPDATE (NLRI parse error) after Add-Path capability is advertised
- Sessions without Add-Path negotiated receive UPDATEs with 4-byte path ID prefix in NLRI

**Phase to address:**
Add-Path capability negotiation phase — encoding must be direction-aware before any UPDATE is sent to a peer.

---

### Pitfall 6: Add-Path Requires Session Reset — Not a Dynamic Capability

**What goes wrong:**
BGP dynamic capability negotiation (RFC 5492 §4) allows some capabilities to be renegotiated without session teardown via a `CAPABILITY` message. Add-Path is **not** a dynamic capability. It must be negotiated in the initial `OPEN` message. Enabling Add-Path on an existing established session without tearing down and reestablishing the session means the peer is operating under old capability assumptions while we have changed ours.

FRR explicitly tears down BGP sessions when Add-Path is configured or changed. If OpenRouter enables Add-Path without triggering a session reset, FRR will receive UPDATEs with unexpected Path ID fields (if we start sending them) or will continue sending multiple paths that we do not have the `Receive` capability for (if FRR enables Add-Path on its side).

**Why it happens:**
The project already has a capability negotiation framework (v1.1). Adding a new capability looks like it should "just work" the next time the OPEN is sent — but the OPEN is only sent at session establishment, not mid-session. The capability change does not take effect until the session is torn down and reestablished.

**How to avoid:**
When the operator configures Add-Path for a peer via gRPC/CLI:
1. Mark the peer session's capability set as dirty.
2. Send a `NOTIFICATION` Cease/Administrative Reset (subcode 4) to the peer.
3. The session transitions to `Idle` then reconnects with the updated OPEN that includes the Add-Path capability.

This is the same pattern used by FRR when `neighbor X addpath-tx-all-paths` is configured. The gRPC `EditConfig` handler for Add-Path configuration must include the session reset step, not just the config update.

**Warning signs:**
- `show bgp neighbor` shows Add-Path capability in the running config but negotiated capabilities (from the current OPEN) do not include it
- FRR peer log shows "unexpected NLRI format" because we started sending Path IDs without renegotiating
- Capability change takes effect immediately in unit tests (because tests create new sessions) but not in integration tests with live FRR peers

**Phase to address:**
Add-Path capability negotiation phase — config change handler must trigger session reset as part of the same transaction.

---

### Pitfall 7: BGP Roles Strict Mode Mismatch Sends Wrong NOTIFICATION Subcode

**What goes wrong:**
RFC 9234 §4.2 defines a new OPEN Message Error subcode: `Role Mismatch` (subcode 11). When a BGP speaker sends the `BGP Role` capability and the received role does not form a valid pair with the local role (e.g., both sides advertise `Provider`), the session must be rejected with `OPEN Message Error / Role Mismatch` — not with the generic `Unsupported Capability` (subcode 7) or `Unspecified` (subcode 0).

Sending the wrong NOTIFICATION subcode causes logging confusion in the remote peer (FRR, BIRD, Junos all log the NOTIFICATION subcode as the session teardown reason). If the subcode is wrong, operators cannot diagnose role configuration mismatches from logs alone.

Additionally, RFC 9234 §4.2 defines "strict mode" as requiring the remote also advertises a `BGP Role` capability. If strict mode is configured and the remote sends no capability, the session must also be rejected with `Role Mismatch` (not simply accepted without role enforcement). Implementing strict mode as "log a warning and continue" rather than "send Role Mismatch NOTIFICATION" violates the RFC and defeats the route leak prevention purpose.

**Why it happens:**
The `NotificationMessage` struct (in `src/bgp/messages.rs`) has constructors for existing CEASE subcodes. Adding subcode 11 to `error_code = 2 (OPEN Message Error)` requires a new constructor and a new enum variant. If the Role Mismatch logic reuses the closest existing subcode without adding a proper constructor, the wrong code is sent.

**How to avoid:**
Add a `NotificationMessage::role_mismatch()` constructor before implementing any role negotiation logic:
```rust
impl NotificationMessage {
    /// RFC 9234 §4.2 — OPEN Message Error, subcode 11: Role Mismatch.
    pub fn role_mismatch() -> Self {
        Self { error_code: 2, error_subcode: 11, data: vec![] }
    }
}
```

Write a unit test that verifies the FSM sends `role_mismatch()` (not `cease()` or any other code) when role negotiation fails. Test both mismatch cases:
1. Both sides advertise the same role (e.g., both `Provider`)
2. Strict mode: local has role configured, remote sends no capability

**Warning signs:**
- No `role_mismatch()` constructor exists in `NotificationMessage`
- Role mismatch sends `error_code=6` (Cease) rather than `error_code=2` (OPEN Message Error)
- Strict mode configuration exists in config but no NOTIFICATION is sent when remote lacks role capability

**Phase to address:**
BGP Roles capability negotiation phase — NOTIFICATION constructors must exist before FSM role-check logic is written.

---

### Pitfall 8: OTC Attribute Forwarded Transitively When It Must Not Be

**What goes wrong:**
The OTC attribute (RFC 9234 §4.3) is defined as `Optional Transitive` in the BGP attribute flags. However, RFC 9234 §4.3 explicitly states: "A BGP speaker MUST NOT propagate the OTC attribute to peers that are Providers or Peers (only to Customers)." The attribute flag (`Transitive = 1`) means it survives unknown attribute forwarding through routers that do not understand RFC 9234 — it does not mean it should be unconditionally forwarded.

The existing attribute pipeline (v1.1) correctly forwards unknown optional-transitive attributes with the `PARTIAL` bit per RFC 4271 §5.1.8. If OTC is implemented by storing it as an ordinary attribute and letting the existing forwarding logic handle propagation, it will be forwarded to Providers and Peers — exactly the route leak scenario RFC 9234 is designed to prevent.

**Why it happens:**
The `PARTIAL` bit forwarding behavior is correct for unknown attributes (RFC 4271 §5.1.8). OTC is *known* to an RFC 9234-aware implementation. Known attributes must have their propagation logic explicitly implemented, not inherited from the unknown-attribute fallback.

**How to avoid:**
Add OTC to the known-attribute dispatch in the UPDATE encoder. Before including OTC in an outgoing UPDATE:
```rust
match peer_role {
    PeerRole::Customer => include_otc,   // OTC propagates to customers
    PeerRole::Provider | PeerRole::Peer | PeerRole::RS | PeerRole::RSClient => strip_otc,
}
```

Also: on *ingress*, if a Customer sends us a route with OTC already set, RFC 9234 §4.3 requires us to reject the UPDATE (potential route leak). This ingress check must also exist, not just the egress strip.

Write a test: receive a route from a Provider peer, add OTC, re-advertise to another Provider peer — verify OTC is stripped from the outgoing UPDATE.

**Warning signs:**
- OTC attribute is stored in `PathAttribute` but the UPDATE encoder has no special case for it
- Routes to Provider peers include OTC (visible in Wireshark or FRR `show bgp neighbor X advertised-routes`)
- No ingress OTC-on-customer-ingress rejection logic exists

**Phase to address:**
BGP Roles/OTC attribute phase — attribute propagation rules must be implemented alongside the attribute parsing, not deferred.

---

### Pitfall 9: GTSM Requires IP_MINTTL on Both Outbound and Accept Sockets

**What goes wrong:**
RFC 5082 §3 requires two things: (1) outgoing packets sent with TTL=255, and (2) incoming packets rejected if TTL < 255 (for single-hop, the accepted range is `[255 - max_hops, 255]`, defaulting to TTL must equal 255 for single-hop eBGP).

The common single-sided mistake: set TTL=255 on the outbound connect socket but forget to set `IP_MINTTL` on the accept/listen socket. Linux provides `IP_MINTTL` (since kernel 2.6.34) for exactly this: the kernel drops incoming TCP segments with TTL below the minimum at the IP layer, before they reach the TCP state machine. Without `IP_MINTTL` on the listener, a spoofed BGP SYN with TTL=64 will still complete the TCP handshake and reach the BGP FSM — GTSM provides no protection.

The existing `peer_manager.rs` uses `socket2` for the listener and `build_listener_with_md5`. The TCP-MD5 path already uses `setsockopt` calls — adding `IP_MINTTL` to the same listener build path is straightforward. The outbound `connect_with_md5` path also needs `IP_TTL = 255` set before `connect()`.

**Why it happens:**
TTL-setting on the outbound socket is visible (you set it on the socket you're connecting with). TTL-enforcement on the incoming listener is a separate `setsockopt` call on a different socket that is easy to omit. The BFD implementation in this codebase already has TTL validation experience (`bfd/manager.rs`) — that pattern should be applied here.

**How to avoid:**
Extend `build_listener_with_md5` (and the plain listener path) to accept a `gtsm_enabled: bool` parameter. When enabled:
```rust
// On listener socket (IP_MINTTL = minimum acceptable incoming TTL)
libc::setsockopt(
    fd, libc::IPPROTO_IP, libc::IP_MINTTL,
    &255i32 as *const _ as *const _,
    std::mem::size_of::<i32>() as _,
)?;
// On connect socket (IP_TTL = outgoing TTL)
socket.set_ttl(255)?;
```

Note: `IP_MINTTL` is Linux-specific (glibc constant 21 for `IPPROTO_IP`). For IPv6 peers, the equivalent is `IPV6_MINHOPCOUNT` (kernel 3.7+). Test by attempting to connect a non-GTSM peer (TTL=64 on incoming) and verifying the connection is rejected at the kernel level.

**Warning signs:**
- GTSM is enabled but `IP_MINTTL` is not set on the listener socket (check with `strace` on `setsockopt` calls)
- A peer without GTSM (TTL=64) still establishes a BGP session when GTSM should reject it
- TTL is set on outbound connect sockets but not on inbound accept sockets

**Phase to address:**
GTSM phase — listener socket setup. The outbound path (`connect_with_md5` / `connect`) must also set TTL=255.

---

### Pitfall 10: Shutdown Communication Length Prefix Must Exclude the Length Field Itself

**What goes wrong:**
RFC 8203 §2 defines the wire format of the NOTIFICATION `data` field for Administrative Shutdown/Reset as:
```
 0                   1
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|    Length     |     ...       |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  ... Shutdown Communication  |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```
`Length` is 1 byte and specifies the length of the UTF-8 string that follows — it does **not** include the `Length` byte itself.

RFC 9003 (which obsoletes RFC 8203) extends this to 2 bytes for the length field and up to 255 octets for the message. The off-by-one (encoding length as `message.len() + 1` instead of `message.len()`) causes the receiving peer to read one extra garbage byte as part of the message text. FRR and BIRD both validate that the `Length` field matches the actual remaining data in the NOTIFICATION — a mismatch causes them to log a warning and discard the human-readable reason, defeating the purpose of the feature.

**Why it happens:**
Length-prefixed encoding where the length excludes itself is the standard BGP encoding convention (the BGP message header length includes the header). Including the length field in the count is a natural mistake when adapting from header encoding patterns.

**How to avoid:**
When encoding the Shutdown Communication:
```rust
pub fn administrative_shutdown(reason: &str) -> Self {
    let utf8 = reason.as_bytes();
    // Truncate to 128 bytes max (RFC 8203) or 255 bytes (RFC 9003)
    let truncated = &utf8[..utf8.len().min(128)];
    let mut data = Vec::with_capacity(1 + truncated.len());
    data.push(truncated.len() as u8);  // length of message only, NOT including this byte
    data.extend_from_slice(truncated);
    Self { error_code: 6, error_subcode: 2, data }
}
```

Write a unit test that round-trips the encoding: encode a reason string, decode it, verify the decoded string matches the original. Also test the maximum-length truncation case.

**Warning signs:**
- FRR `show log` shows "malformed shutdown communication" or displays one character of garbage at the start/end of the reason
- Encoding length is `message.len() + 1` instead of `message.len()`
- No round-trip unit test for the shutdown communication encoding

**Phase to address:**
Shutdown Communication phase — the encoding function. This is a small feature; get the encoding right in a unit test before any integration testing.

---

### Pitfall 11: RTR Reconnect Without Exponential Backoff Hammers the Validator

**What goes wrong:**
If the RTR connection to the RPKI validator drops and the reconnect loop retries immediately (or with a fixed 1-second delay), a transient validator restart or network hiccup causes the router to send hundreds of TCP connection attempts per minute. Most RPKI validators (Routinator, StayRTR, FORT Validator) have connection rate limiting; excessive reconnects can cause the validator to blacklist the router's IP, permanently preventing ROV updates.

RFC 8210 §7.1 does not mandate a specific backoff strategy, but notes the router should "not reconnect immediately." In practice, all production implementations (FRR, BIRD, Cisco IOS-XR) use exponential backoff with jitter.

**Why it happens:**
The existing codebase has reconnect patterns for BGP peers (the FSM `connect_retry` timer). RTR is a new async TCP client actor — the `connect_retry` pattern must be replicated for it, not assumed to be inherited.

**How to avoid:**
The RTR client task must use exponential backoff on reconnect failure:
```rust
let mut backoff = Duration::from_secs(10);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
loop {
    match connect_and_run_rtr_session().await {
        Ok(_) => { backoff = Duration::from_secs(10); }
        Err(e) => {
            warn!("RTR session failed: {e}, retrying in {backoff:?}");
            tokio::time::sleep(backoff + jitter()).await;
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    }
}
```

Add the `RetryInterval` timer from RFC 8210 §7 to the RTR operational state exposed via gRPC so operators can see when the next reconnect will occur.

**Warning signs:**
- RTR connection failure causes a tight reconnect loop visible in connection logs
- No `retry_interval` or `next_reconnect_at` in RTR operational state
- RTR task uses `loop { connect().await; }` without any backoff between attempts

**Phase to address:**
RPKI RTR client phase — the reconnect loop is the outermost loop; it must have backoff before any inner session logic is written.

---

### Pitfall 12: Add-Path and Graceful Restart — Path IDs Not Preserved Across Restart

**What goes wrong:**
RFC 7911 §5 notes: "the underlying forwarding plane of a receiving speaker is not affected during graceful restart of a BGP session." When a BGP session using Add-Path undergoes Graceful Restart, the receiving speaker retains stale routes by their `(prefix, path_id)` key. If the restarting speaker reassigns Path IDs after restart (using a fresh counter), the same physical path gets a new `path_id`. The receiving speaker now holds two entries for the same route: the stale entry with the old `path_id` and the fresh entry with the new `path_id`. The old stale entry is not withdrawn (no explicit withdraw with the old path_id) and remains in the RIB until the stalepath timer fires.

This means GR + Add-Path can cause temporary RIB bloat: up to 2x routes per prefix per peer during the stalepath window. In the existing GR implementation (v2.0), stale routes are tracked by `(prefix, peer_addr)` — this key must be extended to `(prefix, peer_addr, path_id)` when Add-Path is active.

**Why it happens:**
GR and Add-Path are both complex features. Their interaction is a footnote in RFC 7911 that implementors who are building each feature independently may not notice.

**How to avoid:**
When implementing GR stale-route tracking in the context of Add-Path:
- GR stale route marking must iterate all `(prefix, peer_addr, path_id)` tuples for a peer, not just `(prefix, peer_addr)`.
- The stalepath timer flush must withdraw all `path_id` variants of stale routes, not just one per prefix.
- Add-Path path ID allocation should use a deterministic mapping (e.g., hash of next-hop or AS_PATH) rather than a monotonic counter, so that the same physical path is more likely to receive the same path_id after restart. This is not required by RFC 7911 but reduces the stale-route accumulation problem.

Write a test: establish Add-Path session, receive two paths for prefix P with path_ids 1 and 2, simulate GR restart, verify stalepath timer correctly flushes both path_id=1 and path_id=2 entries.

**Warning signs:**
- GR stale route table key is `(prefix, peer_addr)` without `path_id`
- After GR restart, `show bgp` shows duplicate routes for the same prefix from the same peer
- Stalepath timer only withdraws one path per prefix per peer instead of all path_id variants

**Phase to address:**
Add-Path RIB phase — design the Adj-RIB-In key structure to include path_id from the start, so GR stale-route tracking inherits the correct key.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Clear VRP table on RTR disconnect instead of retaining stale data | Simpler state machine | All routes become NotFound on validator restart; operator loses ROV protection for minutes | Never — retain stale table per RFC 8210 |
| Global Add-Path path ID counter instead of per-session | One line of code | Path IDs collide across peers in Loc-RIB; GR stalepath tracking uses wrong key | Never |
| Single `add_path_enabled: bool` flag instead of per-direction per-session | Simple config | Wrong UPDATE encoding for asymmetric capability; peers reject NLRI | Never |
| GTSM only on outbound socket, not listener | TTL=255 on outgoing | Incoming spoofed connections bypass GTSM entirely | Never |
| Skip OTC ingress check (only implement egress strip) | Half the OTC code | Route leaks from customers are not detected; silent routing policy violation | Only in a feature-flagged "OTC detection only" mode, never in enforcement mode |
| RTR reconnect without backoff | Simpler reconnect loop | Validator rate-limits/blacklists the router; ROV permanently broken | Never |
| Shutdown Communication without length truncation check | Simple implementation | Sending a message > 128 bytes (RFC 8203) or > 255 bytes (RFC 9003) causes peer parse errors | Never — truncate at encoding time |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| Routinator / StayRTR (RTR server) | Serial Query with stale serial after cache restart — cache responds Cache Reset, router treats it as error | Handle Cache Reset as a normal session reset: flush VRP table, send Reset Query |
| FRR Add-Path | Configuring Add-Path on existing session without session reset — FRR reports NLRI parse error | Trigger Administrative Reset NOTIFICATION before re-establishing with Add-Path capability |
| FRR BGP Roles | Configuring mismatched roles (both as Provider) — FRR correctly sends Role Mismatch NOTIFICATION | Implement Role Mismatch NOTIFICATION (error 2, subcode 11); do not remap to a different subcode |
| BIRD BGP Roles | BIRD strict mode requires both sides to advertise role capability | Handle "remote sent no role capability" + "local strict mode" as Role Mismatch, not a silent accept |
| FRR GTSM (`neighbor X ttl-security hops 1`) | Setting TTL=255 on outbound only — FRR drops incoming connections with TTL=64 from our side | Set IP_MINTTL=255 on listener socket AND TTL=255 on connect socket |
| FRR Shutdown Communication | Length field counts itself — FRR decodes one garbage byte at start of message | Length byte = len(utf8_message), not len(utf8_message)+1 |
| BIRD + RPKI ROV | BIRD 2.x does not auto-revalidate routes when VRP table changes — manual `configure soft` needed | Design for explicit revalidation trigger when VRP table updates, not just at route receipt time |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| Revalidating the entire RIB on every VRP table update | CPU spike every 300s (RTR refresh interval) | Only revalidate routes whose origin AS or covering prefix changed in the VRP delta | Beyond ~500K routes with full VRP table (~400K VRPs) |
| Full table Loc-RIB scan for OTC enforcement on every UPDATE | Slow UPDATE processing as RIB grows | OTC check is per-route at import/export time, not a scan | Beyond ~100K routes |
| Add-Path doubling RIB memory usage (2 paths per prefix) | Memory usage 2x with Add-Path enabled | Bound max paths per prefix per session (default: 2–4); expose as config parameter | Full internet table + Add-Path without a bound exceeds 1GB |
| RTR VRP table lookup on every route selection decision | Slow path selection under high BGP churn | Cache `ValidationState` in the `Route` struct; invalidate cache only when VRP table changes | Beyond ~100K BGP updates/minute during a BGP storm |

---

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Not validating OTC on ingress from Customer (only stripping on egress) | Customer-originated route leaks are not detected; leaks propagate silently | Check: if route received from Customer already has OTC set, reject it (RFC 9234 §4.3) |
| GTSM without TTL check on listener — GTSM only on connect socket | Off-link attacker can send BGP SYN with TTL=64, complete TCP handshake, send crafted BGP messages | Set IP_MINTTL=255 on listener socket via setsockopt before any accept() |
| RTR connection without authentication | MITM attacker injects false VRPs, causing valid routes to appear Invalid | RTR over TLS (RFC 8210 §7) for production; at minimum, limit RTR server to loopback or trusted IP |
| Shutdown Communication message containing operator credentials | Human-readable reason logged in peer's syslog — if reason contains passwords or tokens, they are exposed | Validate that Shutdown Communication content policy excludes secrets; document this in operator guide |
| Add-Path path ID without bound — ID space exhaustion from malicious peer | Peer sends large number of paths per prefix, exhausting u32 ID space per session | Enforce per-session max-paths limit (e.g., 32 per prefix); reject paths beyond the limit with a log warning |

---

## "Looks Done But Isn't" Checklist

- [ ] **RPKI RTR client:** VRP table is retained (not cleared) on RTR disconnection. Operational state shows `staleness_since` timestamp when disconnected. Verified by stopping the RTR server and checking that route validation states do not immediately flip to NotFound.
- [ ] **RPKI RTR Session ID:** Cache Reset PDU triggers VRP table flush + Reset Query, not a fatal error. Tested by restarting the RPKI validator mid-session.
- [ ] **RPKI decision integration:** `compare_routes` has a `step_rpki_validation` step *before* `step_local_pref`. A route with `ValidationState::Invalid` loses to a route with `ValidationState::NotFound` regardless of local-pref value. Verified with a unit test injecting a VRP table directly.
- [ ] **RPKI revalidation trigger:** When the VRP table updates (new ROA received), affected routes are re-evaluated in the decision process. Verified by adding a ROA for an existing prefix and confirming the route's validation state updates without a BGP session reset.
- [ ] **Add-Path path IDs:** Path IDs are scoped per-session. Two peers can both advertise `path_id=1` for the same prefix and both entries exist in the Loc-RIB. Verified with a two-peer unit test.
- [ ] **Add-Path encoding direction:** UPDATE NLRI includes 4-byte path ID prefix only for sessions with `Send` capability negotiated. Sessions without Add-Path receive standard NLRI encoding. Verified by inspecting encoded UPDATE bytes per session.
- [ ] **Add-Path session reset:** Enabling Add-Path for a peer triggers an Administrative Reset NOTIFICATION and session reestablishment. The new OPEN includes the Add-Path capability. Verified in integration test with FRR peer.
- [ ] **BGP Roles NOTIFICATION:** Role Mismatch sends `error_code=2, error_subcode=11`, not any other code. Verified with a unit test for the NotificationMessage constructor and an FSM state machine test for mismatched roles.
- [ ] **OTC egress strip:** Routes sent to Provider and Peer peers do not include the OTC attribute. Routes sent to Customer peers retain OTC. Verified by inspecting outgoing UPDATE attributes per peer role.
- [ ] **OTC ingress check:** Routes received from a Customer with OTC already set are rejected (not accepted). Verified with a unit test injecting such an UPDATE.
- [ ] **GTSM listener:** `IP_MINTTL=255` is set on the listener socket (not just the connect socket). Verified by attempting to connect a peer with TTL < 255 and confirming the TCP connection is rejected at the kernel level (no BGP FSM interaction).
- [ ] **GTSM outbound:** BGP connect socket sends packets with TTL=255. Verified by tcpdump showing TTL=255 on outgoing SYN.
- [ ] **Shutdown Communication encoding:** Length byte = `message_bytes.len()` (not `+ 1`). Round-trip encode/decode test passes. Messages longer than 128 bytes are truncated at encoding time.
- [ ] **RTR reconnect backoff:** RTR reconnect uses exponential backoff (max 300s). Operational state exposes `next_reconnect_at`. Verified by stopping RTR server and observing log backoff intervals.
- [ ] **GR + Add-Path:** Stalepath timer flushes all `path_id` variants for a peer's routes, not just one per prefix. Verified with a GR + Add-Path combined integration test.

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| VRP table cleared on RTR disconnect | MEDIUM | Refactor RTR client state: separate `VrpTable` from `RtrConnectionState`; add staleness timer; re-run VRP-dependent route selection tests |
| Session ID mismatch not handled | LOW | Add `Cache Reset` branch to RTR FSM: flush + reset query; add unit test for this path |
| RPKI not wired into decision process | MEDIUM | Add `ValidationState` to `Route` struct; add `step_rpki_validation` before `step_local_pref`; re-run decision process tests |
| Add-Path global path ID counter | MEDIUM | Move path ID allocator into per-session `AdjRibIn`; update `LocRibKey` to include `peer_addr`; fix GR stale-route tracking key |
| Add-Path wrong NOTIFICATION subcode on role mismatch | LOW | Add `NotificationMessage::role_mismatch()` constructor; update FSM role-check to use it; unit test the subcode |
| GTSM only on connect socket, not listener | LOW | Add `IP_MINTTL` setsockopt to `build_listener_with_md5` and plain listener path; retest with non-GTSM peer |
| Shutdown Communication off-by-one length | LOW | Fix length encoding to `message.len()` not `message.len() + 1`; add round-trip unit test |
| RTR hammering validator on reconnect | LOW | Wrap RTR connect loop in exponential backoff; add jitter; expose retry state via gRPC |

---

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| VRP table cleared on RTR disconnect | RPKI RTR client — VRP store design | Stop RTR server; confirm route validation states unchanged for 60+ seconds |
| RTR Session ID / Cache Reset not handled | RPKI RTR client — FSM implementation | Restart validator mid-session; confirm VRP table resets cleanly via Reset Query |
| RPKI not wired into decision process | RPKI ROV decision integration | Unit test: Invalid route loses to NotFound route regardless of local-pref |
| RTR reconnect without backoff | RPKI RTR client — reconnect loop | Stop RTR server; log confirms exponential backoff intervals |
| Add-Path path ID scoping | Add-Path RIB — Loc-RIB key design | Two-peer test with both using path_id=1 for same prefix; both entries in Loc-RIB |
| Add-Path direction asymmetry encoding | Add-Path capability negotiation | Encode UPDATE for Send-only session; confirm no path ID prefix in NLRI for Receive-only session |
| Add-Path requires session reset | Add-Path capability negotiation — config change handler | Configure Add-Path on live FRR session; confirm NOTIFICATION sent and session reestablished |
| GR + Add-Path stale-route key | Add-Path RIB — key design (prerequisite to GR interaction) | GR test with Add-Path: stalepath timer flushes both path_id variants |
| BGP Roles wrong NOTIFICATION subcode | BGP Roles — capability negotiation | Unit test role mismatch → error_code=2, error_subcode=11 |
| OTC forwarded to Provider/Peer | BGP Roles — OTC attribute encoding | Wireshark / UPDATE byte inspection: Provider-peer UPDATE lacks OTC attribute |
| OTC ingress from Customer not rejected | BGP Roles — OTC ingress check | Unit test: UPDATE from Customer with OTC already set → session sends NOTIFICATION UPDATE error |
| GTSM listener missing IP_MINTTL | GTSM — socket setup | Connect with TTL=64 when GTSM enabled → TCP connection rejected, no BGP FSM event |
| Shutdown Communication length off-by-one | Shutdown Communication — encoding | Unit test: encode "test reason" → decode → matches original string exactly |

---

## Sources

- [RFC 8210 — RPKI to Router Protocol v1](https://www.rfc-editor.org/rfc/rfc8210) (HIGH — Session ID, Cache Reset, staleness handling)
- [RFC 6811 — BGP Prefix Origin Validation](https://www.rfc-editor.org/rfc/rfc6811) (HIGH — Valid/NotFound/Invalid states, decision process integration point)
- [RFC 7115 — Origin Validation Operation Based on RPKI](https://www.rfc-editor.org/rfc/rfc7115) (HIGH — prefer Valid over NotFound, fail-open behavior, do not manipulate LOCAL_PREF)
- [RPKI ROV: About Stale RTR Servers and How to Monitor Them — RIPE Labs](https://labs.ripe.net/author/lukas_tribus/rpki-rov-about-stale-rtr-servers-and-how-to-monitor-them/) (HIGH — real-world stale VRP incidents, monitoring requirements)
- [RFC 7911 — Advertisement of Multiple Paths in BGP (Add-Path)](https://www.rfc-editor.org/rfc/rfc7911) (HIGH — path ID scoping, direction encoding, GR interaction footnote)
- [RFC 7911 / MANRS — What happens when routers do not speak the same language](https://manrs.org/2022/04/rfc-7911-what-happens-when-routers-do-not-speak-the-same-language/) (MEDIUM — FRR Add-Path compatibility issues, session teardown requirement)
- [RFC 9234 — Route Leak Prevention Using BGP Roles](https://datatracker.ietf.org/doc/html/rfc9234) (HIGH — Role Mismatch NOTIFICATION subcode 11, OTC attribute propagation rules)
- [BGP Route Leak Prevention with RFC 9234 — APNIC Blog](https://blog.apnic.net/2023/05/10/bgp-route-leak-prevention-and-detection-with-the-help-of-rfc-9234/) (MEDIUM — operational deployment patterns, strict vs loose mode behavior)
- [RFC 9234 possible bug — BIRD users list](https://bird.network.cz/pipermail/bird-users/2023-May/016905.html) (MEDIUM — real-world RFC 9234 implementation edge case in BIRD)
- [RFC 5082 — GTSM](https://www.rfc-editor.org/rfc/rfc5082) (HIGH — TTL=255 requirement, listener enforcement)
- [Linux IP_MINTTL for RFC 5082 GTSM — LWN.net](https://lwn.net/Articles/379070/) (HIGH — Linux kernel IP_MINTTL socket option, applies to listener and connect sockets)
- [BGP TTL Security Shortcomings — ipSpace.net](https://blog.ipspace.net/2023/11/bgp-ttl-security-shortcomings/) (MEDIUM — real-world GTSM implementation gaps across platforms)
- [RFC 8203 — BGP Administrative Shutdown Communication](https://www.rfc-editor.org/rfc/rfc8203) (HIGH — length encoding, UTF-8 requirement, max 128 bytes)
- [RFC 9003 — Extended BGP Administrative Shutdown Communication](https://datatracker.ietf.org/doc/html/rfc9003) (HIGH — extends RFC 8203 to 255 bytes, 2-byte length field)
- Codebase inspection: `src/bgp/capabilities.rs`, `src/bgp/messages.rs`, `src/decision/select.rs`, `src/tcp_md5.rs`, `src/peer_manager.rs`, `src/bfd/manager.rs` (HIGH — direct review of existing capability negotiation, decision process steps, socket infrastructure, TTL patterns from BFD)

---

*Pitfalls research for: OpenRouter v2.3 — RPKI/ROV, Add-Path, BGP Roles/OTC, GTSM, Shutdown Communication*
*Researched: 2026-03-23*
