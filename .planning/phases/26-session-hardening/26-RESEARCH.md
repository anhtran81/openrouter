# Phase 26: Session Hardening - Research

**Researched:** 2026-03-24
**Domain:** Linux TCP socket options (GTSM/RFC 5082) + BGP NOTIFICATION encoding (RFC 9003)
**Confidence:** HIGH

## Summary

Phase 26 adds two independent hardening mechanisms to eBGP sessions. GTSM (RFC 5082) uses kernel socket options to enforce TTL=255 on outgoing TCP segments and to drop inbound TCP connections with TTL < 255 — making off-path TCP injection attacks impossible without on-link access. Shutdown Communication (RFC 9003) adds an optional UTF-8 string to Cease NOTIFICATION messages so operators can communicate human-readable reasons when tearing down sessions.

The codebase already has a directly analogous pattern in `tcp_md5.rs`: raw `libc::setsockopt` calls via `socket2::Socket` before `connect()` or `listen()`. GTSM follows the same flow. For IPv4 GTSM, set `IP_TTL=255` (outbound) and `IP_MINTTL=255` (inbound drop filter) on the socket2 socket before converting to tokio. For IPv6, set `IPV6_MINHOPCOUNT=255` on the socket2 socket before the v6 listener is created. The kernel system headers on this machine confirm: `IP_TTL=2`, `IP_MINTTL=21`, `IPV6_MINHOPCOUNT=73` (all verified against `/usr/include/linux/in.h` and `/usr/include/linux/in6.h`).

Shutdown Communication is purely a wire-encoding change to `NotificationMessage`. RFC 9003 appends a 1-byte length prefix followed by UTF-8 bytes to the data field of Cease NOTIFICATION subcodes 2 (Administrative Shutdown) and 4 (Administrative Reset). The existing `NotificationMessage` struct stores `data: Vec<u8>` and encodes it verbatim — so encoding the shutdown reason is just a constructor variant that fills `data` correctly. Decoding is a `TryFrom`-style helper that checks for a non-empty `data` field when error_code==6 and subcode==2 or 4.

**Primary recommendation:** Two clean, orthogonal tasks — Plan 26-01 adds GTSM socket options in a new `src/gtsm.rs` module mirroring `tcp_md5.rs`; Plan 26-02 adds Shutdown Communication encoder/decoder in `NotificationMessage` plus a new `clear bgp peer X shutdown reason "..."` CLI command backed by a new `ManagementCommand::ShutdownWithReason` variant.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — pure infrastructure phase.

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase with RFC-defined behavior. Use ROADMAP phase goal, success criteria, and codebase conventions to guide decisions.

### Deferred Ideas (OUT OF SCOPE)
None — infrastructure phase.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| GTSM-01 | Router sets IP_TTL=255 on outbound TCP for GTSM-enabled eBGP peers | `IP_TTL=2` constant confirmed in kernel headers; socket2 `set_ttl_v4(255)` OR raw setsockopt before connect() |
| GTSM-02 | Router sets IP_MINTTL=255 on listener socket for GTSM-enabled peers, dropping sub-255 TTL packets | `IP_MINTTL=21` confirmed; must be set on socket2 listener before `listen()` |
| GTSM-03 | Router supports IPv6 GTSM via IPV6_MINHOPCOUNT socket option | `IPV6_MINHOPCOUNT=73` confirmed; set on the IPv6 socket2 socket in `build_v6_listener` |
| GTSM-04 | GTSM is configurable per-peer via `ttl_security` config flag (default off) | Add `ttl_security: bool` field to `PeerConfig`; parallels `bfd: bool` and `password: Option<String>` |
| SHUT-01 | Router encodes shutdown reason (0-255 octets UTF-8) in Cease NOTIFICATION subcodes 2 and 4 | NotificationMessage.data field already holds raw bytes; add `administrative_shutdown_with_reason(reason: &str)` constructor |
| SHUT-02 | Router decodes and logs shutdown reason from received Cease NOTIFICATION subcodes 2 and 4 | Add `shutdown_reason(&self) -> Option<String>` method that decodes RFC 9003 wire format from `.data` |
| SHUT-03 | Operator can specify shutdown reason via CLI and gRPC when administratively shutting down a peer | New CLI command `clear bgp peer X shutdown reason "..."` + new `ManagementCommand::ShutdownPeerWithReason` variant |
</phase_requirements>

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| libc | 0.2 (already in Cargo.toml) | Raw setsockopt for IP_MINTTL and IPV6_MINHOPCOUNT | socket2 does not expose IP_MINTTL or IPV6_MINHOPCOUNT as typed methods — must use raw setsockopt, same pattern as tcp_md5.rs |
| socket2 | 0.6 (already in Cargo.toml) | Socket creation before convert to tokio | Same pattern used in tcp_md5.rs and build_v6_listener |

### No New Dependencies Required
All required functionality (socket2, libc, tokio) is already in Cargo.toml. GTSM and Shutdown Communication require zero new crate dependencies.

## Architecture Patterns

### Recommended Project Structure
```
src/
├── gtsm.rs              # NEW: GTSM socket helpers (mirrors tcp_md5.rs structure)
├── tcp_md5.rs           # Existing TCP-MD5 (reference pattern)
├── bgp/
│   └── messages.rs      # Add shutdown_with_reason() constructor + shutdown_reason() decoder
├── config/
│   └── types.rs         # Add ttl_security: bool to PeerConfig
├── peer_manager.rs      # Wire GTSM: pass ttl_security to connect/listen builders
├── management/
│   └── commands.rs      # Add ShutdownPeerWithReason ManagementCommand variant
├── router.rs            # Handle ShutdownPeerWithReason command
├── session.rs           # Add ShutdownWithReason(String) to PeerCommand
├── bin/cli/
│   └── commands.rs      # Add "clear bgp peer X shutdown reason Y" command
└── proto/openrouter.proto # Add ShutdownPeer RPC
```

### Pattern 1: GTSM socket option helpers (mirrors tcp_md5.rs exactly)

**What:** A module `gtsm.rs` with two public functions — one for outgoing connections (sets IP_TTL=255 and IP_MINTTL=255 on socket2 socket before connect), one for the IPv4 listener (sets IP_MINTTL=255 on the listener socket before listen), and IPv6 variant (sets IPV6_MINHOPCOUNT=255).

**When to use:** Called from `peer_manager.rs` whenever `config.ttl_security == true`.

```rust
// Source: Kernel headers confirmed, tcp_md5.rs pattern
use std::os::unix::io::AsRawFd;
use socket2::Socket;

// IP_TTL=2, IP_MINTTL=21 (linux/in.h)
const IP_TTL: libc::c_int = 2;
const IP_MINTTL: libc::c_int = 21;
// IPV6_MINHOPCOUNT=73 (linux/in6.h)
const IPV6_MINHOPCOUNT: libc::c_int = 73;

pub(crate) fn set_gtsm_options_v4(socket: &Socket) -> std::io::Result<()> {
    let fd = socket.as_raw_fd();
    let val255: libc::c_int = 255;
    // Set outbound TTL=255
    let r1 = unsafe {
        libc::setsockopt(fd, libc::IPPROTO_IP, IP_TTL,
            &val255 as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t)
    };
    if r1 != 0 { return Err(std::io::Error::last_os_error()); }
    // Set inbound minimum TTL=255 (kernel drops packets with TTL < 255)
    let r2 = unsafe {
        libc::setsockopt(fd, libc::IPPROTO_IP, IP_MINTTL,
            &val255 as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t)
    };
    if r2 != 0 { return Err(std::io::Error::last_os_error()); }
    Ok(())
}

pub(crate) fn set_gtsm_options_v6(socket: &Socket) -> std::io::Result<()> {
    let fd = socket.as_raw_fd();
    let val255: libc::c_int = 255;
    let ret = unsafe {
        libc::setsockopt(fd, libc::IPPROTO_IPV6, IPV6_MINHOPCOUNT,
            &val255 as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t)
    };
    if ret != 0 { return Err(std::io::Error::last_os_error()); }
    Ok(())
}
```

### Pattern 2: Shutdown Communication encoder/decoder (RFC 9003)

**What:** RFC 9003 §3 wire format: the `data` field of a Cease NOTIFICATION (error_code=6) with subcode=2 (Administrative Shutdown) or subcode=4 (Administrative Reset) MAY contain a 1-byte length prefix followed by 0–255 bytes of UTF-8. Empty reason = `data: vec![]`.

**When to use:** Encoding: when operator sends `clear bgp peer X shutdown reason "..."`. Decoding: whenever a received NOTIFICATION has error_code=6 and subcode=2 or 4 and non-empty data.

```rust
// Source: RFC 9003 §3 wire format
impl NotificationMessage {
    /// RFC 9003: Administrative Shutdown with optional UTF-8 reason.
    /// Subcode 2 = Administrative Shutdown.
    /// Wire: error_code=6, error_subcode=2, data = [reason_len (1 byte)] ++ reason_bytes
    /// Max reason_len = 255 bytes (truncated if longer).
    pub fn administrative_shutdown_with_reason(reason: &str) -> Self {
        let bytes = reason.as_bytes();
        let len = bytes.len().min(255) as u8;
        let mut data = Vec::with_capacity(1 + len as usize);
        data.push(len);
        data.extend_from_slice(&bytes[..len as usize]);
        Self { error_code: 6, error_subcode: 2, data }
    }

    /// RFC 9003: Decode shutdown reason from Cease NOTIFICATION data.
    /// Returns Some(reason) if error_code=6, subcode in {2,4}, data non-empty and valid UTF-8.
    /// Returns None for all other cases (including no data = no reason sent).
    pub fn shutdown_reason(&self) -> Option<String> {
        if self.error_code != 6 { return None; }
        if self.error_subcode != 2 && self.error_subcode != 4 { return None; }
        if self.data.is_empty() { return None; }
        let reason_len = self.data[0] as usize;
        if self.data.len() < 1 + reason_len { return None; } // malformed
        std::str::from_utf8(&self.data[1..1 + reason_len])
            .ok()
            .map(|s| s.to_string())
    }
}
```

### Pattern 3: PeerConfig ttl_security field

**What:** Add `ttl_security: bool` to `PeerConfig` with `#[serde(default)]`. Mirror the `bfd: bool` field exactly.

**When to use:** Read in `peer_manager.rs` to decide whether to call GTSM socket setup functions.

### Pattern 4: Shutdown reason through the command chain

The existing "shutdown without reason" flow is:
1. CLI → `neighbor X shutdown` → sets `admin_down=true` → `EditConfig` gRPC → router.rs applies config change
2. PeerManager sees `admin_down` change → sends `PeerCommand::Shutdown` to session task
3. Session task FSM handles `ManualStop` → sends Cease NOTIFICATION (subcode 4) and closes

For "shutdown with reason" (SHUT-03), a direct command (not a config change) is more appropriate because:
- The reason is one-shot — it does not belong in persistent config
- It matches the RFC intent: "operator communicates why they are shutting down now"
- The existing `SoftReconfigIn` command shows the pattern for one-shot peer operations

New flow:
1. CLI: `clear bgp peer X shutdown reason "maintenance window"` → new `ShutdownPeerWithReason` gRPC RPC
2. `ManagementCommand::ShutdownPeerWithReason { peer_addr, reason }` → router.rs
3. Router sends `PeerCommand::ShutdownWithReason(reason)` to the peer's session task
4. Session task sends `NotificationMessage::administrative_shutdown_with_reason(&reason)` and closes
5. Log and return OK

### Pattern 5: Received shutdown reason logging (SHUT-02)

RFC 9003 requires that received shutdown reasons are logged and visible in operational state. The existing decode path in `session.rs` already captures `NotificationMessage` in `session_state.last_notification`. Adding `.shutdown_reason()` extraction at the point where `BgpMessage::Notification` is received (session.rs line ~506-508) gives us the log line. For `show bgp peer` output, store the last received shutdown reason string in `NeighborState` and surface it in `format_neighbor_detail`.

### Anti-Patterns to Avoid

- **Setting GTSM options after connect/listen:** IP_MINTTL must be set before `listen()` on the listener socket and before `connect()` on outgoing sockets — the kernel needs the option at connection setup time, not after.
- **Applying GTSM to iBGP peers:** RFC 5082 §3 specifies GTSM is for single-hop eBGP peers where TTL=255 is meaningful. The config flag is per-peer, which naturally handles this — only configure `ttl_security = true` on eBGP peers.
- **Storing shutdown reason in persistent config:** The reason is transient. It goes in the NOTIFICATION data field only. Don't add it to `PeerConfig` or serialize it.
- **Truncating UTF-8 at arbitrary byte boundary:** When truncating a reason to 255 bytes, truncate at a valid UTF-8 character boundary using `floor_char_boundary` (nightly) or manual scan. Safe approach: take `reason.chars()` until byte count reaches 255.
- **Treating IP_MINTTL as TTL filter threshold:** IP_MINTTL=255 means the kernel drops packets with TTL *strictly less than* 255. TTL=255 packets pass. This is correct for single-hop GTSM.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| TTL enforcement | Custom TTL validation in Rust | `IP_MINTTL` setsockopt | Kernel drops sub-255 packets before they reach the application; no userspace race condition |
| IPv6 hop limit enforcement | Userspace hop count check | `IPV6_MINHOPCOUNT` setsockopt | Same kernel-level enforcement as IPv4 IP_MINTTL |
| UTF-8 truncation | Custom string truncation | `str::char_indices` scan | Byte-boundary truncation corrupts multi-byte codepoints |

## Common Pitfalls

### Pitfall 1: IP_MINTTL constant not in libc crate
**What goes wrong:** `libc::IP_MINTTL` does not exist as a typed constant in the Rust libc crate for all targets.
**Why it happens:** libc crate covers the most common constants but not all platform-specific ones.
**How to avoid:** Define locally: `const IP_MINTTL: libc::c_int = 21;` (verified: `/usr/include/linux/in.h` line 124). Same for `IPV6_MINHOPCOUNT = 73`.
**Warning signs:** Compile error "unresolved name `libc::IP_MINTTL`" — define the constant locally, identical to tcp_md5.rs pattern for `libc::TCP_MD5SIG`.

### Pitfall 2: IPv6 listener GTSM vs IPv4 GTSM have different socket options
**What goes wrong:** Applying `IP_MINTTL` (IPPROTO_IP level) to an IPv6 socket or `IPV6_MINHOPCOUNT` (IPPROTO_IPV6 level) to an IPv4 socket fails or is silently ignored.
**Why it happens:** IPv4 and IPv6 use different protocol levels in setsockopt.
**How to avoid:** IPv4 GTSM uses `libc::IPPROTO_IP` + `IP_MINTTL=21`. IPv6 GTSM uses `libc::IPPROTO_IPV6` + `IPV6_MINHOPCOUNT=73`.

### Pitfall 3: GTSM on the listener socket applies to ALL peers
**What goes wrong:** If the listener has `IP_MINTTL=255` but only some peers have `ttl_security = true`, connections from non-GTSM peers (which arrive with TTL != 255 if they're multi-hop) get silently dropped.
**Why it happens:** A single listener socket cannot have per-peer `IP_MINTTL` values — it's a per-socket option.
**How to avoid:** Only set `IP_MINTTL` on the listener when ALL configured peers have `ttl_security = true`. When there is a mix, GTSM must be enforced at the application level (check TTL via `IP_RECVTTL` ancillary data) or accept that the listener cannot enforce GTSM kernel-side in mixed mode. For v2.3 scope, the simplest correct approach: set `IP_MINTTL` on listener only if all peers that can connect are GTSM-enabled; otherwise enforce per-connection with `IP_RECVTTL` + `IP_TTL` on the accepted socket. See Pitfall 4 below.
**Warning signs:** Non-GTSM peers suddenly cannot connect.

### Pitfall 4: Per-accepted-connection GTSM (mixed-mode)
**What goes wrong:** For incoming connections where some peers are GTSM and some are not, the accepted `TcpStream` must have `IP_MINTTL` set post-accept for GTSM peers. Tokio's `TcpStream` does not expose this directly.
**How to avoid:** After `listener.accept()`, check if the peer_ip is a GTSM peer. If yes, call `setsockopt(IP_MINTTL=255)` on the raw fd using `AsRawFd`. The TTL of the SYN has already been processed by this point — but for eBGP in a controlled topology, the SYN and all subsequent segments should have TTL=255. The more robust approach: use `IP_MINTTL` on the listener for incoming GTSM enforcement (preventing the SYN itself from being accepted). For v2.3, the simplest strategy is: if any GTSM peers exist, build a separate GTSM-only listener. However, BGP uses a single port 179 — we cannot bind two listeners. **Recommended resolution:** Set IP_MINTTL on the listener socket if all peers have `ttl_security=true`. If peers are mixed, set IP_MINTTL on the per-connection socket after accept for GTSM peers (this still enforces TTL on DATA segments but not SYN). Document this limitation. For a typical v2.3 test topology, all eBGP peers will have GTSM enabled together, so the all-or-nothing listener approach works.

### Pitfall 5: RFC 9003 §4 — malformed shutdown reason handling
**What goes wrong:** A peer sends a Cease NOTIFICATION with subcode=2 and malformed data (e.g. length byte says 10 but only 5 bytes follow). A strict parse would crash or panic.
**Why it happens:** RFC 9003 §4 says receivers MUST NOT send errors for malformed data fields but SHOULD log.
**How to avoid:** The `shutdown_reason()` decoder returns `None` if the data is malformed (length prefix exceeds available bytes or invalid UTF-8). Never panic — log at `warn!` level and continue with `None`.

### Pitfall 6: clear bgp peer — target peer must exist and be active
**What goes wrong:** `clear bgp peer X shutdown reason "..."` is issued but X has no active session.
**How to avoid:** The `ManagementCommand::ShutdownPeerWithReason` handler in router.rs should return an error if the peer is not found in the config or has no active session. Return a clear error string like "peer not found" or "peer not in Established state".

## Code Examples

### GTSM outbound connect (Plan 26-01)
```rust
// In peer_manager.rs connect path, after deciding on TCP-MD5 or plain:
// (None, None) case with GTSM:
if config.ttl_security {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    if let Some(bind_addr) = local_address {
        socket.bind(&SocketAddr::new(bind_addr, 0).into())?;
    }
    crate::gtsm::set_gtsm_options_v4(&socket)?;
    socket.set_nonblocking(true)?;
    let std_stream: std::net::TcpStream = socket.into();
    tokio::net::TcpSocket::from_std_stream(std_stream).connect(addr).await
} else {
    tokio::net::TcpStream::connect(addr).await
}
```

### GTSM listener (Plan 26-01)
```rust
// In peer_manager.rs listener setup, analogous to build_listener_with_md5:
pub(crate) fn build_listener_with_gtsm(bind_addr: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&bind_addr.into())?;
    crate::gtsm::set_gtsm_options_v4(&socket)?;
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    tokio::net::TcpListener::from_std(std_listener)
}
```

### IPv6 GTSM listener (Plan 26-01)
```rust
// Replace build_v6_listener in peer_manager.rs (or add gtsm parameter):
fn build_v6_listener_with_gtsm(bind_addr: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.set_only_v6(true)?;
    socket.bind(&bind_addr.into())?;
    crate::gtsm::set_gtsm_options_v6(&socket)?;  // IPV6_MINHOPCOUNT=255
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    TcpListener::from_std(std_listener)
}
```

### RFC 9003 received reason logging (Plan 26-02)
```rust
// In session.rs, where BgpMessage::Notification is captured (~line 506):
if let BgpMessage::Notification(ref notif) = msg {
    session_state.last_notification = Some(notif.clone());
    if let Some(reason) = notif.shutdown_reason() {
        tracing::info!(
            peer = %peer_addr,
            reason = %reason,
            "received Cease NOTIFICATION with shutdown reason (RFC 9003)"
        );
    }
}
```

### New PeerCommand variant (Plan 26-02)
```rust
// In session.rs:
pub enum PeerCommand {
    Shutdown,
    ShutdownWithReason(String),  // RFC 9003: sends Cease subcode 2 with UTF-8 reason
    BfdShutdown,
    SendUpdate(BgpMessage),
}

// In execute_actions / cmd_rx handling in session.rs:
Some(PeerCommand::ShutdownWithReason(reason)) => {
    let notif = NotificationMessage::administrative_shutdown_with_reason(&reason);
    let _ = framed.send(BgpMessage::Notification(notif)).await;
    use tokio::io::AsyncWriteExt;
    framed.get_mut().shutdown().await.ok();
    let sock_addr = std::net::SocketAddr::new(config.address, 179);
    peer_tx.send(PeerEvent::SessionDown {
        peer_addr: sock_addr,
        reason: crate::bgp::fsm::SessionDownReason::ManualStop,
    }).await.ok();
    break;
}
```

### New CLI command (Plan 26-02)
```
// Exec mode: "clear bgp peer X shutdown reason Y"
// tokens: ["clear", "bgp", "peer", addr, "shutdown", "reason", reason...]
// reason may be quoted with spaces — join remaining tokens
["clear", "bgp", "peer", addr, "shutdown", "reason", rest @ ..] => {
    let reason = rest.join(" ").trim_matches('"').to_string();
    // Send ShutdownPeer gRPC request with reason
}
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Manual TTL validation in userspace | `IP_MINTTL` kernel enforcement | Linux 2.6.34 (2010) | Off-path attackers cannot inject TCP segments even if they guess the sequence number |
| No shutdown reason in BGP | RFC 9003 Shutdown Communication | RFC published 2021 | Operators see human-readable reason in logs rather than hunting SNMP traps |
| GTSM as RFC 3682 (experimental) | RFC 5082 (standards track) | 2007 | Same mechanism, wider deployment; all major vendors implement it |

**Deprecated/outdated:**
- RFC 3682 (GTSM): Superseded by RFC 5082. Same socket option mechanism, RFC 5082 is the implementation target.

## Open Questions

1. **Mixed GTSM/non-GTSM peer on same listener**
   - What we know: A single `IP_MINTTL` on the listener applies to ALL accepted connections.
   - What's unclear: Should v2.3 support a topology where one peer has `ttl_security=true` and another does not?
   - Recommendation: For v2.3, require all GTSM peers or no GTSM peers on a given listener. If the router has both GTSM and non-GTSM peers, set IP_MINTTL on the per-accepted-socket (after `listener.accept()`) for GTSM peers only. This enforces TTL on data segments but not SYN. For the success criteria ("A peer without ttl_security behaves identically to v2.2"), non-GTSM peers must still connect normally — so the listener itself must NOT have IP_MINTTL set in the mixed case.

2. **Proto changes for ShutdownPeerWithReason**
   - What we know: The existing gRPC API has no peer-shutdown-with-reason RPC. `EditConfig` with `admin_down=true` triggers shutdown but without a reason.
   - What's unclear: Add a new RPC `ShutdownPeer(ShutdownPeerRequest)` or reuse EditConfig with a new `shutdown_reason` field on PeerConfigProto?
   - Recommendation: Add a new `ClearPeer` RPC with `peer_address` and `shutdown_reason` fields. This is a one-shot operational command (not config), consistent with `SoftReconfigIn` pattern.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`cargo test`) |
| Config file | Cargo.toml `[dev-dependencies]` |
| Quick run command | `cargo test -p openrouter 2>&1 \| tail -5` |
| Full suite command | `cargo test -p openrouter 2>&1` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| GTSM-01 | `set_gtsm_options_v4` sets IP_TTL=255 on socket | unit (setsockopt smoke) | `cargo test -p openrouter gtsm -- --include-ignored` | ❌ Wave 0 |
| GTSM-02 | `set_gtsm_options_v4` sets IP_MINTTL=255 on socket | unit (setsockopt smoke, needs root) | `cargo test -p openrouter gtsm -- --include-ignored` | ❌ Wave 0 |
| GTSM-03 | `set_gtsm_options_v6` sets IPV6_MINHOPCOUNT=255 | unit (setsockopt smoke, needs root) | `cargo test -p openrouter gtsm -- --include-ignored` | ❌ Wave 0 |
| GTSM-04 | `ttl_security: bool` field deserializes from TOML, defaults to false | unit (config roundtrip) | `cargo test -p openrouter ttl_security` | ❌ Wave 0 |
| SHUT-01 | `administrative_shutdown_with_reason` encodes RFC 9003 wire format | unit (encode roundtrip) | `cargo test -p openrouter shutdown_communication` | ❌ Wave 0 |
| SHUT-02 | `shutdown_reason()` decodes UTF-8 reason from Cease data field | unit (decode roundtrip) | `cargo test -p openrouter shutdown_communication` | ❌ Wave 0 |
| SHUT-03 | `clear bgp peer X shutdown reason Y` dispatches ShutdownWithReason command | unit (CLI token parse) | `cargo test -p openrouter clear_bgp_peer` | ❌ Wave 0 |

Unit tests for GTSM setsockopt calls that require CAP_NET_ADMIN (root) should be `#[ignore]` and documented with `-- --include-ignored` instruction, identical to tcp_md5.rs test pattern.

Unit tests for Shutdown Communication encoding/decoding require no special capabilities — pure byte manipulation, always enabled.

### Sampling Rate
- **Per task commit:** `cargo test -p openrouter 2>&1 | tail -5`
- **Per wave merge:** `cargo test -p openrouter 2>&1`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/gtsm.rs` — GTSM socket helpers + unit tests (mirrors tcp_md5.rs structure)
- [ ] Tests in `src/bgp/messages.rs` for `administrative_shutdown_with_reason` and `shutdown_reason()`
- [ ] Tests in `src/config/types.rs` for `ttl_security` field TOML round-trip
- [ ] Tests in `src/bin/cli/commands.rs` for `clear bgp peer X shutdown reason Y` parse

## Sources

### Primary (HIGH confidence)
- `/usr/include/linux/in.h` — `IP_TTL=2`, `IP_MINTTL=21` constants verified on this machine (Linux 6.8.0-100)
- `/usr/include/linux/in6.h` — `IPV6_MINHOPCOUNT=73` constant verified on this machine
- `/home/anh/projects/openrouter/src/tcp_md5.rs` — direct reference pattern for setsockopt via socket2 + libc
- `/home/anh/projects/openrouter/src/bfd/manager.rs` — reference pattern for `libc::IPPROTO_IP` + `IP_RECVTTL` setsockopt
- RFC 9003 §3 — Shutdown Communication wire format: 1-byte length prefix + UTF-8 bytes in NOTIFICATION data field
- RFC 5082 §3 — GTSM: IP_TTL=255 outbound, IP_MINTTL=255 inbound on TCP sockets

### Secondary (MEDIUM confidence)
- RFC 5082 §3.2 — per-peer GTSM enable/disable is standard; not applied to iBGP or multi-hop eBGP
- Linux `ip(7)` man page — documents `IP_MINTTL` socket option behavior

### Tertiary (LOW confidence)
- None

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies; libc constants verified in kernel headers
- Architecture: HIGH — mirrors existing tcp_md5.rs and BFD manager patterns exactly
- Pitfalls: HIGH — derived from kernel documentation and existing codebase constraints (single listener port, per-socket options)

**Research date:** 2026-03-24
**Valid until:** 2026-04-24 (stable kernel ABI; socket options unchanged since Linux 2.6.34)
