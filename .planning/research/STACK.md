# Stack Research

**Domain:** BGP v2.0 — Graceful Restart (RFC 4724) + TCP-MD5/TCP-AO Authentication
**Researched:** 2026-03-20
**Confidence:** HIGH (GR: HIGH, TCP-MD5: HIGH, TCP-AO: MEDIUM — kernel version dependency)

---

## Context

This document covers ONLY new stack needs for v2.0. The existing stack (Rust, tokio 1.x, bytes,
tokio-util, nom, bitflags, ipnetwork, iptrie, rtnetlink, netlink-packet-route, tonic, mockall,
anyhow, thiserror, tracing) is validated and unchanged.

The existing codebase already uses `tokio::net::TcpSocket` with `as_raw_fd()` (in `peer_manager.rs`)
for local address binding before connect. This is the same pattern needed for setting TCP auth socket
options — the infrastructure is already present.

---

## Verdict: One New Crate Required (libc)

For v2.0, **one new crate is required: `libc`**. Both TCP-MD5 and TCP-AO are set via raw `setsockopt`
calls with kernel structs that neither `socket2` nor `nix` expose at a high level. The `libc` crate
provides the FFI bindings and constant values (`TCP_MD5SIG = 14`, `TCP_AO_ADD_KEY = 38`) needed to
call these kernel interfaces directly.

Graceful Restart requires zero new crates — it is pure protocol state machine work using tokio timers
and RIB annotation already in place.

---

## Recommended Stack Delta

### New Crate

| Crate | Version | Purpose | Why |
|-------|---------|---------|-----|
| `libc` | `0.2` | Raw setsockopt for TCP_MD5SIG and TCP_AO_ADD_KEY | Only crate that exposes `TCP_MD5SIG` constant and `libc::setsockopt` FFI for Linux. socket2 v0.6.3 and nix v0.30.1 do not expose these options. |

### No Changes Required For

| Area | Reason |
|------|--------|
| Graceful Restart timers | `tokio::time::Sleep::reset()` (already present via tokio full features) handles stale-route timer |
| GR state in RIB | Add `stale: bool` field to existing route entry struct — no new crate |
| GR capability codec | RFC 4724 capability is a simple TLV — `bytes` (already present) handles encoding |
| GR End-of-RIB marker | Empty UPDATE message with AFI/SAFI — existing `BgpMessage` encoding handles this |
| TCP socket access | `tokio::net::TcpSocket::as_raw_fd()` already used in `peer_manager.rs` |

---

## Feature-by-Feature Stack Analysis

### 1. Graceful Restart (RFC 4724)

**What needs to change:**

**Capability codec** (`src/bgp/capabilities.rs`): Add capability code 64. The wire format is:
2-byte field (Restart State R-bit + Restart Time in seconds) + per-AFI entries (AFI 2 bytes,
SAFI 1 byte, flags 1 byte). All parsing uses existing `bytes::Buf` / `bytes::BufMut` — no new crate.

**RIB route entry**: Add a `stale: bool` flag (or wrap entries in a `StaleRoute` enum variant)
to routes received from a peer. When the peer session drops and the peer advertised GR, mark all
its routes stale instead of withdrawing them. When End-of-RIB arrives, sweep and remove any
remaining stale entries. This is a struct field addition — no new crate.

**Stale-route timer**: RFC 4724 mandates an upper-bound timer on stale retention (default 120s,
configurable). Use `tokio::time::sleep()` already available from `tokio = { features = ["full"] }`.
Pin the future and call `Sleep::reset(new_deadline)` if the peer reconnects to cancel the stale
sweep early. This is the same pattern already used in the FSM for connect-retry and hold timers.

**Selection deferral timer (Restarting Speaker role)**: When our router itself restarts with GR,
defer route selection until End-of-RIB is received from all GR-capable peers or the
`Selection_Deferral_Timer` fires. Again, `tokio::time::sleep()` — no new crate.

**End-of-RIB generation**: Send an empty UPDATE (no withdrawn routes, no NLRI, no path attributes
other than MP_REACH_NLRI for non-IPv4) after advertising all routes post-restart. For IPv4
unicast (v2.0 scope), this is an UPDATE with empty WITHDRAWN and empty NLRI fields — existing
`bytes::BytesMut` encoding handles it.

**No new crate needed.** All GR logic is state machine + timer coordination + RIB annotation.

**Confidence: HIGH** — RFC 4724 is well-specified. tokio timers are proven in the existing FSM.

---

### 2. TCP-MD5 (RFC 2385)

**How it works at the kernel level:**
Set `TCP_MD5SIG` (= 14) socket option on the TCP socket before `connect()` (outgoing) or on the
listening socket before `accept()` (incoming). The option takes a `tcp_md5sig` struct:

```c
struct tcp_md5sig {
    struct sockaddr_storage  tcpm_addr;       // peer address
    __u8    tcpm_flags;
    __u8    tcpm_prefixlen;
    __u16   tcpm_keylen;                      // key length (max 80)
    __u32   tcpm_ifindex;
    __u8    tcpm_key[TCP_MD5SIG_MAXKEYLEN];  // the password (80 bytes max)
};
```

The kernel signs every TCP segment with HMAC-MD5 over (source IP, dest IP, source port, dest port,
TCP header, payload). The peer must have the same key configured. If signatures don't match, the
segment is silently dropped — the TCP connection never establishes.

**Rust implementation pattern:**

`tokio::net::TcpSocket` implements `AsRawFd`. Call `as_raw_fd()` before `connect()` (for outgoing)
to get the file descriptor, then call `libc::setsockopt` with the struct. For incoming connections,
set the option on the `TcpListener` socket before `bind()`.

```rust
// Conceptual — actual implementation in peer_manager.rs
use std::os::unix::io::AsRawFd;

let socket = tokio::net::TcpSocket::new_v4()?;
// Build tcp_md5sig struct via libc types
let md5sig = libc::tcp_md5sig {
    tcpm_addr: /* sockaddr_storage for peer */,
    tcpm_flags: 0,
    tcpm_prefixlen: 32,
    tcpm_keylen: key.len() as u16,
    tcpm_ifindex: 0,
    tcpm_key: /* key bytes padded to 80 */,
};
unsafe {
    libc::setsockopt(
        socket.as_raw_fd(),
        libc::IPPROTO_TCP,
        libc::TCP_MD5SIG,
        &md5sig as *const _ as *const libc::c_void,
        std::mem::size_of::<libc::tcp_md5sig>() as libc::socklen_t,
    );
}
socket.connect(peer_addr).await?;
```

**Why libc, not socket2 or nix:**
- `socket2` v0.6.3 — does NOT expose `TCP_MD5SIG` or any authentication socket options. Confirmed
  by reviewing the full method list at docs.rs/socket2. Would need raw fd access anyway.
- `nix` v0.30.1 — `sockopt.rs` does NOT include `TcpMd5Sig` in its `sockopt_impl!` macro
  definitions. The macro framework makes adding it feasible but it is not currently exposed.
- `libc` v0.2 — defines `TCP_MD5SIG = 14`, `libc::tcp_md5sig` struct, and `libc::setsockopt`
  on Linux targets. This is the authoritative path to kernel socket options.

**Kernel requirement:** `CONFIG_TCP_MD5SIG=y` must be enabled (standard on Ubuntu/Debian server
kernels). The containerlab VM running on Linux 6.8.0-100-generic (confirmed in env) will have it.
FRR and BIRD both use TCP-MD5 in production — the Containerlab FRR/BIRD images have tested kernels.

**Confidence: HIGH** — libc `TCP_MD5SIG` constant confirmed at value 14 in `unix/linux_like/mod.rs`
in libc 0.2.183. The pattern of `TcpSocket::as_raw_fd()` + `libc::setsockopt` is documented in
tokio's own `TcpSocket` docs as the recommended path for options not directly exposed.

---

### 3. TCP-AO (RFC 5925)

**Why TCP-AO matters:** TCP-AO supersedes TCP-MD5. It supports multiple simultaneous keys
(enabling hitless key rotation), stronger algorithms (HMAC-SHA1, AES-128-CMAC), and per-connection
replay protection. RFC 5925 is the recommended standard for new BGP deployments.

**Linux kernel support:** TCP-AO merged into Linux mainline in **kernel 6.7** (January 2024).
The implementation adds approximately 5,000 lines of networking code. The running kernel in this
environment is 6.8.0-100-generic, which includes TCP-AO support.

**Socket API:** Set `TCP_AO_ADD_KEY` (= 38) via `setsockopt` with `struct tcp_ao_add`:

```c
struct tcp_ao_add {
    struct sockaddr_storage addr;        // peer address
    char    alg_name[64];               // e.g. "hmac(sha1)", "cmac(aes128)"
    __s32   ifindex;
    __u32   set_current  :1,
            set_rnext    :1,
            reserved     :30;
    __u8    prefix;
    __u8    sndid;                       // SendID for outgoing
    __u8    rcvid;                       // RecvID to match incoming
    __u8    maclen;                      // MAC length in bytes
    __u8    keyflags;
    __u8    keylen;
    __u8    key[TCP_AO_MAXKEYLEN];      // 80 bytes max
} __attribute__((aligned(8)));
```

**Rust implementation:** Same pattern as TCP-MD5 — `TcpSocket::as_raw_fd()` + `libc::setsockopt`.
The `libc` crate does NOT yet define `tcp_ao_add` or `TCP_AO_ADD_KEY` as of v0.2.183. This means
the struct must be defined inline in the codebase as a `#[repr(C)]` type:

```rust
const TCP_AO_ADD_KEY: libc::c_int = 38;
const TCP_AO_MAXKEYLEN: usize = 80;

#[repr(C, align(8))]
struct TcpAoAdd {
    addr: libc::sockaddr_storage,
    alg_name: [libc::c_char; 64],
    ifindex: i32,
    flags: u32,           // set_current:1 + set_rnext:1 + reserved:30
    prefix: u8,
    sndid: u8,
    rcvid: u8,
    maclen: u8,
    keyflags: u8,
    keylen: u8,
    key: [u8; TCP_AO_MAXKEYLEN],
}
```

**Phasing recommendation:** Implement TCP-MD5 first (simpler, broader kernel compatibility, FRR/BIRD
already support it for integration testing). Implement TCP-AO second, gated on a config flag.
Both use the same `libc::setsockopt` pattern — TCP-AO adds the inline struct definition.

**Kernel version gate:** TCP-AO requires kernel >= 6.7. The current environment (6.8.0) satisfies
this. The Containerlab FRR image must also run a kernel or use host networking — verify during
implementation. FRR's TCP-AO support (issue #7240) was tracked but not yet merged as of 2024.
BIRD's TCP-AO support status needs verification during the phase.

**Confidence: MEDIUM** — TCP-AO kernel API confirmed from Linux docs and kernel source (`linux/tcp.h`).
Libc struct definition requires manual FFI (libc doesn't expose it yet). FRR interop status needs
phase-specific research since FRR's TCP-AO support may not be production-ready.

---

## Cargo.toml Delta

```toml
[dependencies]
# --- existing entries unchanged ---
tokio      = { version = "1", features = ["full"] }
tokio-util = { version = "0.7", features = ["codec"] }
bytes      = "1"
nom        = "7"
# ... all other existing deps ...

# NEW for v2.0
libc       = "0.2"   # TCP_MD5SIG / TCP_AO setsockopt FFI (Linux only)
```

The `libc` crate is already an indirect dependency (pulled in by `rtnetlink` and other crates).
Adding it as a direct dependency simply makes the version explicit and the usage intentional.

---

## Integration Points With Existing Stack

### peer_manager.rs — Primary Integration Site

The existing outgoing connection code in `peer_manager.rs` already uses `tokio::net::TcpSocket::new_v4()`
with `bind()` before `connect()`. The TCP auth socket option must be set on this same socket
object, after creation and before `connect()`. The call site is:

```
// current (line ~227 in peer_manager.rs):
match tokio::net::TcpSocket::new_v4() {
    Ok(socket) => match socket.bind(bind_addr) {
        Ok(()) => socket.connect(addr).await,
```

For auth-enabled peers, set the socket option between `new_v4()` and `connect()`:

```
socket created → [set TCP_MD5SIG or TCP_AO_ADD_KEY here] → bind → connect
```

For the listener (incoming connections), the `TcpListener` in `peer_manager.rs` is created via
`TcpListener::bind(...)`. To authenticate incoming connections, the MD5/AO option must be set
on a `socket2::Socket` before converting to `TcpListener`, since `TcpListener` doesn't expose
raw fd setting before bind. The pattern is:

```rust
// socket2 for listener path only (already an indirect dep via rtnetlink)
let listener_sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)?;
listener_sock.set_reuse_address(true)?;
// set TCP_MD5SIG on listener_sock.as_raw_fd() via libc::setsockopt
listener_sock.bind(&addr.into())?;
listener_sock.listen(128)?;
let std_listener: std::net::TcpListener = listener_sock.into();
let tokio_listener = tokio::net::TcpListener::from_std(std_listener)?;
```

Note: `socket2` is likely already an indirect dependency. Adding it as a direct dep for the
listener path is optional — `libc::setsockopt` can also be called directly on the raw fd of
the `TcpListener` using `std::os::unix::io::AsRawFd`.

### session.rs — GR State Machine Integration

The `session.rs` FSM handles the ESTABLISHED state. GR adds:
- On session drop for a GR-capable peer: transition to a new `StaleRetention` state instead of
  immediately triggering route withdrawal. Fire a `tokio::time::sleep(restart_time)` future.
- On reconnect before timer fires: cancel stale sweep, proceed to normal OPEN exchange.
- On timer expiry: sweep stale routes and notify RIB pipeline.

The existing `select!` loop in `session.rs` already handles multiple concurrent futures. Adding
the stale-route timer as another arm in the select is the natural integration point.

### bgp/capabilities.rs — GR Capability

Add `GracefulRestart` variant to the capabilities enum with fields: `restart_state_bit: bool`,
`restart_time: u16`, `per_afi_flags: Vec<(Afi, Safi, ForwardingState)>`. Encoding/decoding follows
the existing `CapabilityCode` pattern using `bytes::Buf` / `bytes::BufMut`.

---

## Alternatives Considered

| Recommended | Alternative | Why Not |
|-------------|-------------|---------|
| `libc` direct setsockopt | `nix` crate sockopt | nix does not expose TCP_MD5SIG or TCP_AO_ADD_KEY — would need to upstream first or use private fork |
| `libc` direct setsockopt | `socket2` custom option | socket2 `set_sockopt_raw()` exists but requires the same unsafe block and constant definition — no benefit over libc |
| Inline `TcpAoAdd` repr(C) struct | `bindgen` on tcp.h | bindgen adds a build-time C dependency; the struct has 5 fields and fits in 20 lines of Rust |
| `tokio::time::sleep` for GR timer | `tokio_util::time::DelayQueue` | DelayQueue is for many simultaneous expiries (O(N) peers). One timer per peer session — plain Sleep is simpler |
| Implement TCP-MD5 before TCP-AO | Implement both simultaneously | MD5 has simpler kernel struct, FRR/BIRD support it today. AO has FRR interop uncertainty. Phase MD5 first, validate in lab, then add AO. |

---

## What NOT to Add

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| `openssl` | Heavyweight TLS library; MD5/AO are kernel-computed, not userspace crypto | `libc` setsockopt — kernel does the crypto |
| `hmac` / `md-5` crates | TCP-MD5 signature is computed by the kernel, not application | `libc::setsockopt(TCP_MD5SIG)` with the key — kernel handles HMAC-MD5 |
| `ring` / `rustls` | Same as openssl — session-layer crypto, wrong abstraction for TCP options | `libc` setsockopt |
| `nix` | Does not expose TCP_MD5SIG or TCP_AO — would need feature addition | `libc` directly |
| `bindgen` | Overkill for 2 structs from tcp.h | Inline `#[repr(C)]` struct definitions |

---

## Kernel Version Requirements

| Feature | Minimum Kernel | Current Env | Status |
|---------|---------------|-------------|--------|
| TCP-MD5 (CONFIG_TCP_MD5SIG) | 2.6.20+ (2007) | 6.8.0 | Available |
| TCP-MD5 prefix support | 4.14 | 6.8.0 | Available |
| TCP-AO (CONFIG_TCP_AO) | 6.7 (Jan 2024) | 6.8.0 | Available |

The Containerlab lab VMs inherit the host kernel (6.8.0) when using network namespaces, which is the
standard Containerlab mode. Both features are available without any kernel patching.

---

## Version Compatibility

| Package | Version | Notes |
|---------|---------|-------|
| `libc` | 0.2 (latest 0.2.180+) | `TCP_MD5SIG` constant available since early 0.2.x; `tcp_md5sig` struct defined in `unix/linux_like/mod.rs` |
| tokio | 1.x (latest 1.50.0) | `TcpSocket::as_raw_fd()` and `TcpStream::as_raw_fd()` stable since tokio 1.0 |
| socket2 | N/A (not adding) | Current 0.6.3; does not expose TCP auth options |
| nix | N/A (not adding) | Current 0.30.1; does not expose TCP auth options |

---

## Sources

- `docs.rs/libc/latest/libc/constant.TCP_MD5SIG.html` — TCP_MD5SIG = 14, available in libc 0.2.183 on Linux; HIGH confidence
- `docs.rs/socket2/latest/socket2/struct.Socket.html` — socket2 v0.6.3 full method list inspected, no TCP auth methods; HIGH confidence
- `github.com/nix-rust/nix/blob/master/src/sys/socket/sockopt.rs` — nix sockopt_impl! macros inspected, no TcpMd5Sig defined; HIGH confidence
- `docs.kernel.org/networking/tcp_ao.html` — Linux kernel TCP-AO documentation, socket options TCP_AO_ADD_KEY etc.; HIGH confidence
- `github.com/torvalds/linux/blob/master/include/uapi/linux/tcp.h` — tcp_md5sig struct (TCP_MD5SIG_MAXKEYLEN=80), tcp_ao_add struct, constant values; HIGH confidence
- `docs.rs/tokio/latest/tokio/net/struct.TcpSocket.html` — as_raw_fd() confirmed, from_raw_fd() confirmed, tokio 1.50.0; HIGH confidence
- `kernelnewbies.org/Linux_6.7` — TCP-AO merged in Linux 6.7; MEDIUM confidence (cross-check with LWN.net below)
- `lwn.net/Articles/940178/` — "net/tcp: Add TCP-AO support" patch merged; HIGH confidence kernel 6.7
- `blog.habets.se/2019/11/TCP-MD5.html` — TCP-MD5 practical implementation notes; MEDIUM confidence (older but technically accurate)
- Codebase inspection `src/peer_manager.rs` lines 221-246 — confirmed TcpSocket::new_v4() + as_raw_fd() pattern already in use; HIGH confidence

---

*Stack research for: BGP v2.0 Graceful Restart + TCP-MD5/AO Authentication*
*Researched: 2026-03-20*
