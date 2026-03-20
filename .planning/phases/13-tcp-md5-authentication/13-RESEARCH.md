# Phase 13: TCP-MD5 Authentication - Research

**Researched:** 2026-03-20
**Domain:** Linux TCP_MD5SIG socket option, Rust socket2/libc unsafe FFI, BGP session authentication
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions

**Socket Implementation Strategy**
- Use `socket2` crate for raw socket options (`setsockopt(TCP_MD5SIG)`) on Linux
- Single `socket2` listener with per-peer MD5 keys set via `setsockopt` before `accept()`
- Outgoing connections: build `socket2::Socket`, set `TCP_MD5SIG`, convert to `tokio::TcpStream`
- Peers without password use existing `tokio::TcpStream::connect` path unchanged — `socket2` only when password configured

**Configuration Design**
- TOML field name: `password` — matches FRR (`neighbor X password Y`) and BIRD (`password "Y"`) convention
- Storage: `Option<String>` on `PeerConfig` — plaintext, consistent with FRR/BIRD
- Mixed auth topology supported — some peers with password, some without, on the same listener
- Validate at config load: non-empty string, max 80 bytes (Linux `TCP_MD5SIG` key length limit)

**Testing and Interop**
- Unit tests for config parsing and socket option setting in isolation; integration tests for actual sessions
- FRR interop: Containerlab topology with `neighbor X password Y` on FRR side
- BIRD interop: Containerlab topology with `password "Y"` on BIRD side
- Negative test: verify TCP handshake fails (connection refused/timeout) when passwords don't match

### Claude's Discretion
No items deferred to Claude's discretion — all questions answered directly.

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| AUTH-01 | Per-peer TCP-MD5 password configurable in TOML config | Config section: `password: Option<String>` on `PeerConfig`, serde `#[serde(default)]` pattern established in codebase |
| AUTH-02 | Outgoing BGP sessions apply TCP-MD5 signature option before connect() | socket2 `Socket::new` + libc `setsockopt(TCP_MD5SIG)` + convert to tokio; outgoing path in `peer_manager.rs` spawn loop |
| AUTH-03 | Incoming BGP sessions validate TCP-MD5 on listener socket before accept() | socket2 `Socket` listener with `setsockopt` per configured peer IP before `accept()`; `TcpListener::from_std` conversion pattern |
| AUTH-04 | TCP-MD5 authentication verified with FRR and BIRD peers in Containerlab | FRR: `neighbor X password Y`; BIRD: `password "Y"`; separate Containerlab topology with auth-specific configs |
</phase_requirements>

## Summary

TCP-MD5 authentication (RFC 2385) is implemented entirely at the Linux kernel level via the `TCP_MD5SIG` socket option. The kernel signs and validates every TCP segment — no BGP-layer changes are needed. The implementation requires calling `setsockopt(IPPROTO_TCP, TCP_MD5SIG, &tcp_md5sig, sizeof(tcp_md5sig))` on a socket before `connect()` (outgoing) or before `accept()` (listener), where `tcp_md5sig` is a C struct containing the peer IP address and the password bytes.

The `socket2` crate (version 0.6.3, already in the cargo registry) provides the `Socket` type needed to access the raw file descriptor. However, `socket2` does NOT expose `TCP_MD5SIG` as a named method — the call must be made through `libc::setsockopt` with a manually-defined `tcp_md5sig` struct. The `libc` crate (0.2.183) provides the `TCP_MD5SIG = 14` and `TCP_MD5SIG_MAXKEYLEN = 80` constants for Linux but does NOT define the `tcp_md5sig` struct binding. The struct must be defined inline in OpenRouter's code as a Rust repr-C type matching the kernel ABI.

The conversion chain is fully verified: `socket2::Socket` → `std::net::TcpStream` (via `From<Socket>`) → `tokio::net::TcpStream` (via `TcpStream::from_std`) for outgoing; and `socket2::Socket` → `std::net::TcpListener` (via `From<Socket>`) → `tokio::net::TcpListener` (via `TcpListener::from_std`) for the listener. Both paths require setting `set_nonblocking(true)` on the socket2 Socket before conversion.

**Primary recommendation:** Define a local `TcpMd5Sig` repr-C struct, call `libc::setsockopt` through `socket2::Socket::as_raw_fd()`, and convert to tokio primitives. The existing peer_manager connection and listener code needs conditional branching: if `peer_config.password.is_some()`, take the socket2 path; otherwise, use the existing tokio path unchanged.

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `socket2` | 0.6.3 (verified in registry) | Socket creation, `set_nonblocking`, raw fd access for setsockopt | Only Rust crate that exposes socket2::Socket convertible to std::net types; official rust-lang org crate |
| `libc` | 0.2.183 (verified in registry) | `TCP_MD5SIG`, `TCP_MD5SIG_MAXKEYLEN` constants, `setsockopt` unsafe function, `IPPROTO_TCP` | Already transitive dep; provides the exact constants needed |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| `tokio::net::TcpListener::from_std` | tokio 1.x | Convert std listener to async tokio listener | After socket2 listener setup |
| `tokio::net::TcpStream::from_std` | tokio 1.x | Convert std stream to async tokio stream | After socket2 connect setup |
| `std::os::unix::io::AsRawFd` | std | Get raw fd from socket2::Socket | Needed to call libc::setsockopt |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| `libc::setsockopt` raw call | `nix` crate sockopt | nix has no TCP_MD5SIG wrapper either; adds an extra dep for no benefit |
| Manual `tcp_md5sig` struct | `linux-raw-sys` bindings | linux-raw-sys not in current deps; libc constants are sufficient |

**Installation:**
```bash
# socket2 is not yet in Cargo.toml — must be added
cargo add socket2
```

**Version verification:** socket2 0.6.3 confirmed present in local cargo registry. libc 0.2.183 confirmed present. Both are transitive or direct deps already resolvable.

## Architecture Patterns

### Key Insight: Where setsockopt Must Be Called

TCP_MD5SIG must be set on a socket BEFORE the TCP handshake. The kernel uses the key table at SYN time:

- **Outgoing**: `setsockopt` before `connect()` — the SYN sent by connect() will carry MD5
- **Listener**: `setsockopt` once per configured peer IP before any `accept()` — the kernel checks incoming SYNs against its key table

A single listener socket can hold multiple per-peer keys simultaneously. The listener itself does NOT need to be recreated when adding keys — keys are indexed by remote IP.

### Recommended Code Structure

```
src/
├── peer_manager.rs     # Add: socket2 listener, per-peer key setup, outgoing socket2 connect
├── config/
│   └── types.rs        # Add: password: Option<String> to PeerConfig
└── tcp_md5.rs          # NEW: tcp_md5sig struct definition + set_tcp_md5sig() helper
```

### Pattern 1: TcpMd5Sig Struct Definition
**What:** Rust repr-C struct matching Linux's `struct tcp_md5sig` ABI
**When to use:** Passed by pointer to libc::setsockopt

```rust
// Source: /usr/include/linux/tcp.h (verified on build host)
// __kernel_sockaddr_storage = 128 bytes; total struct = 216 bytes (no padding needed)
#[repr(C)]
struct TcpMd5Sig {
    tcpm_addr: [u8; 128],       // __kernel_sockaddr_storage
    tcpm_flags: u8,
    tcpm_prefixlen: u8,
    tcpm_keylen: u16,
    tcpm_ifindex: i32,
    tcpm_key: [u8; 80],         // TCP_MD5SIG_MAXKEYLEN
}

impl TcpMd5Sig {
    fn zeroed() -> Self {
        // SAFETY: all-zeros is valid for this C struct
        unsafe { std::mem::zeroed() }
    }
}
```

### Pattern 2: set_tcp_md5sig() Helper
**What:** Sets TCP_MD5SIG socket option on a raw fd for a specific peer IPv4 address
**When to use:** Called for both outgoing sockets and the shared listener

```rust
// Source: verified from libc 0.2.183 constants + linux kernel tcp.h struct
use std::os::unix::io::AsRawFd;
use std::net::Ipv4Addr;

fn set_tcp_md5sig(socket: &socket2::Socket, peer_ip: Ipv4Addr, password: &str) -> std::io::Result<()> {
    let mut sig = TcpMd5Sig::zeroed();

    // Fill tcpm_addr as sockaddr_in (AF_INET = 2, port = 0)
    // Layout: sa_family (u16 LE) at offset 0, then padding/port at 2, then addr at 4
    sig.tcpm_addr[0] = 2u16.to_ne_bytes()[0]; // AF_INET low byte
    sig.tcpm_addr[1] = 2u16.to_ne_bytes()[1]; // AF_INET high byte
    // bytes [2..3] = port (0 = match any port), [4..8] = IPv4 addr
    let addr_bytes = peer_ip.octets();
    sig.tcpm_addr[4] = addr_bytes[0];
    sig.tcpm_addr[5] = addr_bytes[1];
    sig.tcpm_addr[6] = addr_bytes[2];
    sig.tcpm_addr[7] = addr_bytes[3];

    let key = password.as_bytes();
    let keylen = key.len().min(80);
    sig.tcpm_keylen = keylen as u16;
    sig.tcpm_key[..keylen].copy_from_slice(&key[..keylen]);

    let ret = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_TCP,
            libc::TCP_MD5SIG,       // = 14 on Linux
            &sig as *const TcpMd5Sig as *const libc::c_void,
            std::mem::size_of::<TcpMd5Sig>() as libc::socklen_t,
        )
    };
    if ret == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}
```

### Pattern 3: Outgoing Connection with TCP-MD5
**What:** Create socket2::Socket, set MD5, convert to tokio TcpStream
**When to use:** In the outgoing retry loop in peer_manager.rs when `config.password.is_some()`

```rust
// Source: socket2 0.6.3 API (verified From<Socket> for std::net::TcpStream)
use socket2::{Domain, Protocol, Socket, Type};

async fn connect_with_md5(peer_addr: SocketAddr, local_addr: Option<SocketAddr>, password: &str)
    -> std::io::Result<tokio::net::TcpStream>
{
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    if let Some(bind_addr) = local_addr {
        socket.bind(&bind_addr.into())?;
    }
    // Set MD5 BEFORE connect() — kernel needs key at SYN time
    set_tcp_md5sig(&socket, peer_addr.ip().as_ipv4_unwrap(), password)?;
    socket.set_nonblocking(true)?;
    // Convert to std then tokio
    let std_stream: std::net::TcpStream = socket.into();
    // connect via tokio (non-blocking connect)
    let tokio_socket = tokio::net::TcpSocket::from_std_stream(std_stream);
    tokio_socket.connect(peer_addr).await
}
```

### Pattern 4: Listener with Per-Peer TCP-MD5
**What:** Build a socket2 listener, set per-peer keys, convert to tokio TcpListener
**When to use:** In PeerManager::run() when any peer has a password configured

```rust
// Source: tokio::net::TcpListener::from_std docs + socket2 0.6.3
use socket2::{Domain, Protocol, Socket, Type};

fn build_listener_with_md5(
    bind_addr: SocketAddr,
    peers_with_passwords: &[(Ipv4Addr, String)],
) -> std::io::Result<tokio::net::TcpListener> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&bind_addr.into())?;
    // Set MD5 key for each authenticated peer BEFORE listen()
    for (peer_ip, password) in peers_with_passwords {
        set_tcp_md5sig(&socket, *peer_ip, password)?;
    }
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    tokio::net::TcpListener::from_std(std_listener)
}
```

### Pattern 5: Conditional Dispatch in PeerManager
**What:** Only use socket2 path when password is present
**When to use:** Both outgoing loop and listener construction

```rust
// Outgoing connection (in the retry loop)
let connect_result = match (&config.password, local_address) {
    (Some(pw), _) => {
        connect_with_md5(addr, local_address.map(|ip| SocketAddr::new(ip.into(), 0)), pw).await
    }
    (None, Some(local_ip)) => {
        // existing tokio socket bind + connect path
    }
    (None, None) => {
        tokio::net::TcpStream::connect(addr).await
    }
};

// Listener construction
let listener = {
    let auth_peers: Vec<(Ipv4Addr, String)> = router_config.peers.iter()
        .filter_map(|p| p.password.as_ref().map(|pw| (p.address, pw.clone())))
        .collect();
    if auth_peers.is_empty() {
        // existing path
        tokio::net::TcpListener::bind(("0.0.0.0", 179u16)).await?
    } else {
        build_listener_with_md5("0.0.0.0:179".parse().unwrap(), &auth_peers)?
    }
};
```

### Anti-Patterns to Avoid
- **Setting MD5 after connect():** The kernel MUST have the key at SYN time. Setting after connect always fails to authenticate.
- **Using tokio::TcpSocket for MD5:** `tokio::net::TcpSocket` has no `setsockopt` API — must use socket2 Socket before converting.
- **Recreating the listener per new peer:** One listener can hold multiple per-peer keys simultaneously. Listener recreation causes brief accept() gaps.
- **Calling setsockopt on an accepted stream:** TCP_MD5SIG is set on the listening socket, not the accepted stream. Keys are inherited by accepted connections automatically.
- **Setting port != 0 in tcpm_addr:** The port field in tcpm_addr must be 0 (match any port). BGP source ports are ephemeral.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| MD5 computation | Custom HMAC-MD5 per packet | Kernel TCP_MD5SIG | Kernel handles signing/verification at TCP layer; RFC 2385 covers edge cases (SYN, FIN, RST) that manual impl would miss |
| Socket option setting | Direct ioctl or /proc | `libc::setsockopt` via socket2 fd | Correct ABI, error handling, no platform assumptions |
| Struct ABI layout | Guessing offsets | `#[repr(C)]` matching kernel header | tcp_md5sig is 216 bytes (verified); wrong layout corrupts adjacent socket state |

**Key insight:** The entire MD5 signing and verification is a kernel feature. OpenRouter only needs to configure the key table via setsockopt — zero crypto code needed.

## Common Pitfalls

### Pitfall 1: tcp_md5sig Struct Not in libc
**What goes wrong:** Developer assumes `libc::tcp_md5sig` exists (like `libc::sockaddr_in`), gets a compile error.
**Why it happens:** libc 0.2.183 defines the `TCP_MD5SIG` constant but NOT the corresponding C struct binding.
**How to avoid:** Define a local `#[repr(C)] struct TcpMd5Sig` in `src/tcp_md5.rs` matching the kernel ABI exactly (verified: 216 bytes on x86_64, layout: 128 + 1 + 1 + 2 + 4 + 80).
**Warning signs:** `error[E0412]: cannot find type 'tcp_md5sig' in crate 'libc'`

### Pitfall 2: Non-Blocking Not Set Before tokio Conversion
**What goes wrong:** `TcpListener::from_std` or `TcpStream::from_std` returns `Ok(...)` but all I/O blocks the async thread.
**Why it happens:** tokio requires the underlying socket to already be in non-blocking mode.
**How to avoid:** Always call `socket.set_nonblocking(true)?` on the socket2 Socket BEFORE `let std_x: std::net::Tcp... = socket.into()`.
**Warning signs:** tokio reactor hangs; no compile error, manifests as deadlock in test.

### Pitfall 3: Key Set After connect() / listen()
**What goes wrong:** Outgoing TCP handshake succeeds without MD5 (kernel sent no-auth SYN), peer sends RST or ignores.
**Why it happens:** kernel builds the MD5 signature option only if the key is registered at SYN send time.
**How to avoid:** Always call `set_tcp_md5sig(...)` before `socket.connect()` or `socket.listen()`.
**Warning signs:** FRR logs `"Connection closed, resetting"` or `"MD5 hash found but did not expected"` immediately after TCP handshake.

### Pitfall 4: Mixed-Auth Listener Accepts Unauthenticated Peers
**What goes wrong:** A peer WITHOUT a password can still connect to the listener even when other peers have MD5 set.
**Why it happens:** TCP_MD5SIG is per-peer-IP. The kernel only requires MD5 for IPs that have a key registered. Peers without a registered key pass through unvalidated.
**How to avoid:** This is actually CORRECT behavior and matches the requirement (mixed auth topology). No action needed — document in tests.
**Warning signs:** Confusion when unauthenticated sessions succeed; this is expected and tested.

### Pitfall 5: CONFIG_TCP_MD5SIG Not Enabled in Kernel
**What goes wrong:** `setsockopt` returns ENOPROTOOPT (-92), session never establishes.
**Why it happens:** Some stripped-down kernels (embedded, RPi) omit CONFIG_TCP_MD5SIG.
**How to avoid:** Ubuntu 22.04 (the Containerlab base image) and the Containerlab VM host both have CONFIG_TCP_MD5SIG=y. Verify with `grep CONFIG_TCP_MD5SIG /boot/config-$(uname -r)`.
**Warning signs:** `set_tcp_md5sig failed: Protocol not available (os error 92)`.

### Pitfall 6: net.core.optmem_max Too Low at Scale
**What goes wrong:** setsockopt returns ENOMEM for the Nth peer key.
**Why it happens:** Linux kernel allocates option memory from `net.core.optmem_max` (default 20KB); each TCP_MD5SIG key uses ~300 bytes.
**How to avoid:** For OpenRouter's topology (2-10 peers), default is fine. FRR docs warn about this at scale only.
**Warning signs:** `setsockopt failed: Cannot allocate memory` for high peer counts.

### Pitfall 7: Password Validation Placement
**What goes wrong:** An 81-byte password passes TOML deserialization but setsockopt silently truncates it to 80 bytes.
**Why it happens:** `TCP_MD5SIG_MAXKEYLEN = 80` is a kernel limit; `password.as_bytes().len()` may exceed it.
**How to avoid:** Validate at config load time (in `main.rs` after `toml::from_str`) — reject passwords > 80 bytes or empty string with a clear error message.
**Warning signs:** Silent truncation; passwords that look identical at 80 chars still authenticate even if they differ at char 81.

## Code Examples

Verified patterns from official sources:

### Struct Size Verification (for unit test)
```rust
// Source: /usr/include/linux/tcp.h field layout, verified via Python ctypes
#[test]
fn tcp_md5sig_struct_size() {
    // 128 (sockaddr_storage) + 1 + 1 + 2 + 4 (padding-free) + 80 = 216
    assert_eq!(std::mem::size_of::<TcpMd5Sig>(), 216);
}
```

### Config Parsing Test Pattern
```rust
// Source: established project pattern in src/config/types.rs
#[test]
fn peer_password_field_deserializes() {
    let toml = r#"
router_id = "10.0.0.1"
local_as = 65000

[[peers]]
address = "10.0.0.2"
remote_as = 65001
password = "secret"
"#;
    let config: RouterConfig = toml::from_str(toml).unwrap();
    assert_eq!(config.peers[0].password, Some("secret".to_string()));
}

#[test]
fn peer_password_absent_is_none() {
    let toml = "router_id=\"10.0.0.1\"\nlocal_as=65000\n[[peers]]\naddress=\"10.0.0.2\"\nremote_as=65001";
    let config: RouterConfig = toml::from_str(toml).unwrap();
    assert_eq!(config.peers[0].password, None);
}
```

### FRR Containerlab Config for TCP-MD5
```
router bgp 65001
  neighbor 10.0.0.2 remote-as 65000
  neighbor 10.0.0.2 password secretpassword
```

### BIRD Containerlab Config for TCP-MD5
```
protocol bgp openrouter_auth {
    local 10.0.0.17 as 65005;
    neighbor 10.0.0.18 as 65000;
    password "secretpassword";
    ipv4 { import all; export all; };
}
```

### Negative Test — Mismatched Password
```bash
# On FRR side: neighbor has password "wrongpassword"
# On OpenRouter side: password = "correctpassword"
# Expected: TCP SYN sent but RST received immediately
# FRR log: "MD5 authentication check failed for peer"
# Or: connection times out (SYN dropped by kernel)
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| `TCP_MD5SIG` (exact peer addr) | `TCP_MD5SIG_EXT` with prefix flags | Linux 4.13 | Enables prefix-based matching for listen ranges; not needed for OpenRouter (exact peer IPs known) |
| Manual FRR MD5 workarounds | Native `neighbor X password Y` | FRR 3.x+ | Direct setsockopt; no manual crypto |
| BIRD requires setkey on BSD | Linux: `password "Y"` is sufficient | BIRD 1.x | On Linux, BIRD's `password` option directly calls TCP_MD5SIG setsockopt |

**Deprecated/outdated:**
- TCP-AO (RFC 5925): Next-generation replacement for TCP-MD5, deferred to v2.1 per STATE.md decision

## Open Questions

1. **Which Containerlab topology file to use for auth tests**
   - What we know: Existing `topology.clab.yml` has frr-1 and bird-1 peering with OpenRouter; existing configs have no passwords
   - What's unclear: Whether to add password to existing frr-1/bird-1 configs (breaking existing TST-04/INTOP-01 tests) or create a separate auth topology
   - Recommendation: Create a new topology file `topology-auth.clab.yml` and new `frr-auth/` and `bird-auth/` config directories; this avoids breaking the existing 306-test baseline

2. **Key removal for unauthenticated peers when listener uses socket2**
   - What we know: socket2 listener can hold multiple keys; unauthenticated peers still connect normally if no key registered for their IP
   - What's unclear: Whether to also set TCP_MD5SIG with keylen=0 to explicitly remove/disable keys (kernel behavior)
   - Recommendation: No action — key-per-IP is additive; absence of key = no auth required, which is the desired mixed-auth behavior

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in + tokio-test (unit/integration) + bash containerlab scripts |
| Config file | `Cargo.toml` `[dev-dependencies]` section |
| Quick run command | `cargo test tcp_md5` |
| Full suite command | `cargo test && sudo bash labs/run-tests-auth.sh` |

### Phase Requirements -> Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| AUTH-01 | `password` field in TOML deserializes to `Option<String>` | unit | `cargo test peer_password` | ❌ Wave 0 |
| AUTH-01 | Empty/oversized password rejected at config load | unit | `cargo test password_validation` | ❌ Wave 0 |
| AUTH-02 | Outgoing socket has TCP_MD5SIG set before connect | unit | `cargo test set_tcp_md5sig` | ❌ Wave 0 |
| AUTH-02 | TcpMd5Sig struct is 216 bytes | unit | `cargo test tcp_md5sig_struct_size` | ❌ Wave 0 |
| AUTH-03 | Listener socket has MD5 keys for all auth peers | unit | `cargo test listener_md5_keys` | ❌ Wave 0 |
| AUTH-04 | FRR session with matching password establishes | containerlab | `sudo bash labs/run-tests-auth.sh` | ❌ Wave 0 |
| AUTH-04 | BIRD session with matching password establishes | containerlab | `sudo bash labs/run-tests-auth.sh` | ❌ Wave 0 |
| AUTH-04 | Mismatched password causes TCP to fail | containerlab | `sudo bash labs/run-tests-auth.sh` | ❌ Wave 0 |
| AUTH-04 | Unauthenticated peer alongside authenticated peer works | containerlab | `sudo bash labs/run-tests-auth.sh` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test tcp_md5`
- **Per wave merge:** `cargo test`
- **Phase gate:** `cargo test` green + containerlab auth test suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/tcp_md5.rs` — `TcpMd5Sig` struct + `set_tcp_md5sig()` helper + unit tests
- [ ] `labs/topology-auth.clab.yml` — Separate topology with auth-configured peers
- [ ] `labs/frr-auth/frr.conf` — FRR config with `neighbor X password Y`
- [ ] `labs/bird-auth/bird.conf` — BIRD config with `password "Y"`
- [ ] `labs/run-tests-auth.sh` — Auth-specific integration test script
- [ ] `socket2` added to `Cargo.toml` dependencies

## Sources

### Primary (HIGH confidence)
- `/usr/include/linux/tcp.h` (build host, Linux 6.8.0-100) — `tcp_md5sig` struct exact layout, field sizes, `TCP_MD5SIG_MAXKEYLEN = 80`
- `/home/anh/.cargo/registry/.../libc-0.2.183` — `TCP_MD5SIG = 14`, `TCP_MD5SIG_EXT = 32`, `TCP_MD5SIG_MAXKEYLEN = 80` confirmed present in `src/unix/linux_like/mod.rs:948`
- `/home/anh/.cargo/registry/.../socket2-0.6.3` — `From<Socket> for std::net::TcpStream` and `From<Socket> for std::net::TcpListener` confirmed at `src/socket.rs:2445-2446`; `set_nonblocking` at line 384
- `https://docs.rs/tokio/latest/tokio/net/struct.TcpListener.html` — `from_std` requires non-blocking mode, confirmed

### Secondary (MEDIUM confidence)
- `https://docs.frrouting.org/en/latest/bgp.html` — `neighbor PEER password PASSWORD` syntax, Linux setsockopt confirmation, `net.core.optmem_max` warning
- `https://bird.network.cz/doc/bird-6.html` — `password "string"` BGP option, confirmed RFC 2385 on Linux (no setkey needed)
- Python ctypes size verification on build host — `TcpMd5Sig` size = 216 bytes confirmed

### Tertiary (LOW confidence)
- `https://blog.habets.se/2019/11/TCP-MD5.html` — TCP_MD5SIG background and Linux usage patterns (2019, concepts still valid)

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — libc constants and socket2 API verified from local cargo registry source code
- Architecture: HIGH — tcp_md5sig struct verified from /usr/include/linux/tcp.h on build host; conversion chain verified from socket2 source
- Pitfalls: HIGH for items 1-5 (verified from source); MEDIUM for item 6 (scale concern, FRR docs secondary source)

**Research date:** 2026-03-20
**Valid until:** 2026-09-20 (stable kernel ABI, stable crate versions)
