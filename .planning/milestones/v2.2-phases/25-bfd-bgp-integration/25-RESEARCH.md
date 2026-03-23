# Phase 25: BFD + BGP Integration - Research

**Researched:** 2026-03-23
**Domain:** BFD (RFC 5880/5881/9384), UDP socket programming, Tokio async actor model
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- Independent `BfdManager` actor in `src/bfd/` — owns all BFD sessions, communicates with Router via channels. Not owned by PeerManager.
- Single UDP socket on port 3784, demux by source address. Use `socket2` for `IP_RECVTTL` ancillary data (TTL=255 validation per RFC 5881).
- `tokio::time::interval` per BFD session for TX, detection timer as `tokio::time::sleep` reset on each RX packet.
- Create BFD session when BGP peer config has `bfd: true`. Destroy when peer removed or BFD disabled. State machine: AdminDown→Down→Init→Up.
- BfdManager sends `BfdEvent::Down(peer_addr)` to Router via channel. Router sends NOTIFICATION Cease subcode 10 (BFD Down, RFC 9384) via the peer's session actor.
- Default timers: 300ms desired-min-tx, 300ms required-min-rx, detect-mult 3 → ~900ms detection time.
- Config syntax: `bfd = true` on PeerConfig (boolean). Fixed timers in v2.2. Per-peer timer profiles deferred.
- When BGP peer is admin-down, BFD session goes to AdminDown state — no packets sent.
- `show bfd peers` output: table with LocalDisc, RemoteDisc, State, PeerAddr, TX/RX intervals, DetectMult, PacketsSent/Rcvd.
- New gRPC RPC `GetBfdPeers` returning `BfdPeerState` messages.
- Containerlab validation: enable BFD on FRR peers, verify both sides show Up, simulate link failure via `ip link set down`, verify BGP tears down within 1 second.
- Per-session counters: packets_sent, packets_received.

### Claude's Discretion
- BFD discriminator generation strategy (random vs sequential)
- Exact log message format for BFD state transitions
- Whether to add `show bfd peers <addr>` for single-peer detail (beyond requirement)
- BFD packet wire format implementation details
- Error handling for socket2 `IP_RECVTTL` setup failures

### Deferred Ideas (OUT OF SCOPE)
- BFD echo mode (BFD-06) — requires kernel forwarding path integration
- BFD multihop (BFD-07, RFC 5883) — port 4784, different TTL rules
- BFD strict-mode (BFD-08) — IETF draft, not RFC yet
- Per-peer BFD timer profiles (CLI-10) — named profile objects for future
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| BFD-01 | Router runs BFD async mode sessions per RFC 5880 (UDP 3784, 4-state machine) | RFC 5880 §4.1 packet format + §6.2 state machine documented below |
| BFD-02 | BFD timer negotiation works (desired-min-tx, required-min-rx, detect-mult) | RFC 5880 §6.8.2 negotiation algorithm documented below |
| BFD-03 | User can enable BFD per peer via config (`neighbor X bfd`) | PeerConfig `bfd: bool` field; TOML serde default=false |
| BFD-04 | BFD Down triggers BGP NOTIFICATION Cease with BFD Down subcode (RFC 9384) | NotificationMessage::bfd_down() method (error_code=6, subcode=10) |
| BFD-05 | BFD sessions validated against FRR in Containerlab topology | FRR bfdd daemon config + `ip link set down` failure simulation |
</phase_requirements>

---

## Summary

Phase 25 implements Bidirectional Forwarding Detection (BFD) as an independent actor in the OpenRouter Rust BGP daemon. BFD is a sub-second liveness detection protocol defined in RFC 5880 (core), RFC 5881 (single-hop UDP), and RFC 9384 (BGP Cease subcode). The implementation uses a single UDP socket on port 3784 with TTL=255 validation for security (RFC 5881), a pure async Tokio actor model (matching the existing Router/PeerManager/RibManager pattern), and drives BGP session teardown via NOTIFICATION Cease subcode 10 when a link failure is detected.

The BFD packet format is a fixed 24-byte structure. The state machine (AdminDown/Down/Init/Up) implements a three-way handshake. Timer negotiation is deterministic: TX interval = max(local_desired_tx, remote_required_rx), detection time = detect_mult * agreed_tx_interval. At 300ms/300ms/3, detection occurs within 900ms — well under the 1-second requirement.

The critical implementation challenge is TTL=255 validation on received packets. The `socket2` crate (v0.6.3, already in Cargo.toml) added `recvmsg`/`MsgHdrMut` in v0.6.0, but `IP_RECVTTL` ancillary data parsing requires manually calling `setsockopt(IPPROTO_IP, IP_RECVTTL, 1)` via `libc` (already in Cargo.toml) and parsing the resulting `cmsghdr` data from `recvmsg`. This is a known pattern in the Linux networking stack — straightforward but requires low-level code that must be tested carefully. The TTL failure mode must be non-fatal (log and drop, don't abort the BFD manager).

**Primary recommendation:** Implement BfdManager as a single Tokio task (not per-session tasks), using one `UdpSocket` for all BFD peers. Sessions are managed in a `HashMap<IpAddr, BfdSession>` inside the actor. The actor loop uses `tokio::select!` over: socket RX, per-session TX tick, detection timer fire, and channel commands from Router. This keeps the design simple and directly parallels how PeerManager handles BGP.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tokio | 1.x (in Cargo.toml) | Async runtime, UdpSocket, time::interval, time::sleep | Already used for all async actors |
| socket2 | 0.6.3 (in Cargo.lock) | UDP socket creation with `setsockopt` for TTL transmission; `recvmsg` for TTL ancillary data | Already in Cargo.toml for TCP-MD5 |
| libc | 0.2 (in Cargo.toml) | `IP_RECVTTL`, `IPPROTO_IP`, `IP_TTL` constants for setsockopt; `cmsghdr` layout | Already in Cargo.toml |
| prost/tonic | 0.14 (in Cargo.toml) | gRPC for `GetBfdPeers` RPC | Existing gRPC stack |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| rand | Not in Cargo.toml | BFD discriminator generation | Add if choosing random discriminators; alternatively use sequential counter |
| tracing | 0.1 (in Cargo.toml) | BFD state transition logging | Already used throughout |

**Note on `rand` crate:** For discriminator generation, a simple approach is a thread-local counter (u32 starting at 1, incrementing per session). This avoids adding a dependency. If randomness is desired for security, `rand` should be added; however RFC 5880 does not require randomness, only uniqueness and non-zero.

**Installation:**
No new dependencies required. All needed crates are already in Cargo.toml. Verified against Cargo.lock:
- `socket2 = "0.6"` → resolves to 0.6.3
- `libc = "0.2"` → present
- `tokio = { version = "1", features = ["full"] }` → present

**Version verification:**
```bash
# Already in Cargo.lock as 0.6.3
grep -A2 'name = "socket2"' Cargo.lock
```

---

## Architecture Patterns

### Recommended Project Structure
```
src/
├── bfd/
│   ├── mod.rs           # pub use, module declarations
│   ├── manager.rs       # BfdManager actor (main loop, session map, socket)
│   ├── session.rs       # BfdSession struct (per-peer state machine state)
│   ├── packet.rs        # BFD control packet encode/decode (RFC 5880 §4.1)
│   └── fsm.rs           # BFD state machine transitions (optional: can inline in manager)
├── management/
│   └── commands.rs      # Add GetBfdPeers command variant
├── config/
│   └── types.rs         # Add `bfd: bool` to PeerConfig
├── bgp/
│   └── messages.rs      # Add NotificationMessage::bfd_down()
└── router.rs            # Handle BfdEvent::Down in event loop
proto/
└── openrouter.proto     # Add GetBfdPeers RPC + BfdPeerState message
src/bin/cli/
├── display.rs           # Replace format_bfd_stub() with real formatter
└── commands.rs          # Wire show bfd peers to new gRPC RPC
labs/
├── frr/daemons          # Enable bfdd=yes
├── frr/frr.conf         # Add `neighbor X bfd` and bfd peer stanza
└── topology-bfd.clab.yml  (or modify topology.clab.yml)
```

### Pattern 1: BfdManager Actor (mirrors PeerManager/RibManager)
**What:** Single Tokio task owning all BFD state; communicates with Router via two channels (inbound commands + outbound events).
**When to use:** Required — all actors in this codebase follow this pattern.

```rust
// src/bfd/manager.rs
pub struct BfdManager {
    sessions: HashMap<IpAddr, BfdSession>,
    socket: Arc<UdpSocket>,        // tokio UdpSocket bound to 0.0.0.0:3784
    bfd_event_tx: mpsc::Sender<BfdEvent>,  // to Router
    cmd_rx: mpsc::Receiver<BfdCommand>,    // from Router
}

pub enum BfdCommand {
    AddPeer { addr: IpAddr },
    RemovePeer { addr: IpAddr },
    AdminDown { addr: IpAddr },    // when BGP peer goes admin-down
    AdminUp { addr: IpAddr },      // when BGP peer comes back up
}

pub enum BfdEvent {
    Down(IpAddr),   // sent to Router; Router triggers NOTIFICATION Cease subcode 10
    Up(IpAddr),     // informational; Router may log
}
```

### Pattern 2: BfdSession Per-Peer State
**What:** Value struct (not actor) stored in BfdManager's HashMap. No channels — state transitions happen synchronously within the manager's event loop.
**When to use:** BFD sessions have simple state; spawning a task per session is overkill and creates coordination overhead.

```rust
// src/bfd/session.rs
#[derive(Debug, Clone, PartialEq)]
pub enum BfdState {
    AdminDown,
    Down,
    Init,
    Up,
}

pub struct BfdSession {
    pub peer_addr: IpAddr,
    pub local_discriminator: u32,   // nonzero, unique per session
    pub remote_discriminator: u32,  // 0 until first packet received
    pub state: BfdState,
    pub desired_min_tx_us: u32,     // 300_000 µs = 300ms
    pub required_min_rx_us: u32,    // 300_000 µs = 300ms
    pub detect_mult: u8,            // 3
    // Remote negotiated values (updated from received packets)
    pub remote_desired_min_tx_us: u32,
    pub remote_required_min_rx_us: u32,
    pub remote_detect_mult: u8,
    // Operational state
    pub packets_sent: u64,
    pub packets_received: u64,
    pub tx_interval: tokio::time::Interval,    // fires at negotiated TX rate
    pub detect_deadline: Option<tokio::time::Instant>,  // updated on each RX
}
```

### Pattern 3: BFD Packet Wire Format (RFC 5880 §4.1)
**What:** Fixed 24-byte mandatory section. No optional auth section (out of scope per REQUIREMENTS.md).
**When to use:** Encode on TX, decode on RX.

```rust
// src/bfd/packet.rs
// BFD Control packet — 24 bytes, big-endian
#[derive(Debug, Clone)]
pub struct BfdPacket {
    pub version: u8,            // 1
    pub diag: u8,               // 0 = no diagnostic
    pub state: u8,              // 0=AdminDown, 1=Down, 2=Init, 3=Up
    pub poll: bool,             // P bit
    pub final_: bool,           // F bit
    pub detect_mult: u8,
    pub my_discriminator: u32,
    pub your_discriminator: u32,
    pub desired_min_tx_interval: u32,   // microseconds
    pub required_min_rx_interval: u32,  // microseconds
    pub required_min_echo_rx_interval: u32,  // 0 (echo not supported)
}

impl BfdPacket {
    pub fn encode(&self) -> [u8; 24] {
        let mut buf = [0u8; 24];
        buf[0] = (1 << 5) | (self.diag & 0x1f);       // Vers=1 | Diag
        let mut flags = (self.state & 0x3) << 6;
        if self.poll  { flags |= 0x20; }
        if self.final_ { flags |= 0x10; }
        buf[1] = flags;
        buf[2] = self.detect_mult;
        buf[3] = 24;  // Length — mandatory section only
        buf[4..8].copy_from_slice(&self.my_discriminator.to_be_bytes());
        buf[8..12].copy_from_slice(&self.your_discriminator.to_be_bytes());
        buf[12..16].copy_from_slice(&self.desired_min_tx_interval.to_be_bytes());
        buf[16..20].copy_from_slice(&self.required_min_rx_interval.to_be_bytes());
        buf[20..24].copy_from_slice(&self.required_min_echo_rx_interval.to_be_bytes());
        buf
    }

    pub fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < 24 { return None; }
        let version = (buf[0] >> 5) & 0x7;
        if version != 1 { return None; }
        let diag = buf[0] & 0x1f;
        let state = (buf[1] >> 6) & 0x3;
        let poll = (buf[1] & 0x20) != 0;
        let final_ = (buf[1] & 0x10) != 0;
        let detect_mult = buf[2];
        let length = buf[3] as usize;
        if length < 24 || buf.len() < length { return None; }
        Some(BfdPacket {
            version,
            diag,
            state,
            poll,
            final_,
            detect_mult,
            my_discriminator:  u32::from_be_bytes(buf[4..8].try_into().ok()?),
            your_discriminator: u32::from_be_bytes(buf[8..12].try_into().ok()?),
            desired_min_tx_interval: u32::from_be_bytes(buf[12..16].try_into().ok()?),
            required_min_rx_interval: u32::from_be_bytes(buf[16..20].try_into().ok()?),
            required_min_echo_rx_interval: u32::from_be_bytes(buf[20..24].try_into().ok()?),
        })
    }
}
```

### Pattern 4: Timer Negotiation (RFC 5880 §6.8.2)
**What:** Negotiated TX interval = max(local.desired_min_tx, remote.required_min_rx). Detection time = detect_mult * agreed_tx.
**When to use:** Every time a new BFD packet is received from the remote system.

```rust
// Agreed TX interval (what we actually transmit at)
fn agreed_tx_interval(local_desired_tx: u32, remote_required_rx: u32) -> u32 {
    local_desired_tx.max(remote_required_rx)
}

// Detection time for this system (when to declare Down)
fn detection_time(detect_mult: u8, agreed_tx: u32) -> u32 {
    (detect_mult as u32) * agreed_tx  // microseconds
}

// At 300ms/300ms/3:
// agreed_tx = max(300_000, 300_000) = 300_000 µs
// detection_time = 3 * 300_000 = 900_000 µs = 900ms
```

### Pattern 5: BFD State Machine (RFC 5880 §6.2)
**What:** Transition table for received packet state field vs local state.
**When to use:** On every received BFD packet.

```
Local State  + Received Sta  → New Local State
-----------    ------------    ----------------
Down           Down            Init
Down           Init            Up
Down           Up              (stay Down — wait for Init)
Init           Down            Init
Init           Init            Up
Init           Up              Up
Up             Down            Down  → fire BfdEvent::Down
Up             (timeout)       Down  → fire BfdEvent::Down
AdminDown      *               AdminDown  (no transitions)
```

### Pattern 6: IP_RECVTTL Socket Setup (Linux/libc)
**What:** Enable TTL ancillary data on the UDP socket so each `recvmsg` call includes the received TTL. RFC 5881 requires TTL=255 on all received single-hop BFD packets.
**When to use:** Socket initialization in BfdManager::new().

The critical fact: `socket2` 0.6.3 provides `recvmsg()` + `MsgHdrMut`, but does NOT expose `IP_RECVTTL` as a typed method. You must call `setsockopt` directly via `libc`.

```rust
// src/bfd/manager.rs — socket setup
use std::os::fd::AsRawFd;

fn enable_recv_ttl(socket: &tokio::net::UdpSocket) -> std::io::Result<()> {
    let fd = socket.as_raw_fd();
    let enable: libc::c_int = 1;
    // SAFETY: valid fd, IP_RECVTTL takes a c_int option value
    let ret = unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            libc::IP_RECVTTL,
            &enable as *const libc::c_int as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if ret != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
```

For receiving TTL from `recvmsg` ancillary data, the pattern uses a control buffer and manually iterates `cmsghdr`:

```rust
// Receiving with TTL validation — uses raw recvmsg
fn recv_with_ttl(fd: libc::c_int, buf: &mut [u8]) -> std::io::Result<(usize, std::net::SocketAddr, u8)> {
    let mut ctrl_buf = [0u8; 256];
    let mut iov = libc::iovec { iov_base: buf.as_mut_ptr() as *mut _, iov_len: buf.len() };
    let mut src_addr: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    let mut msg = libc::msghdr {
        msg_name: &mut src_addr as *mut _ as *mut _,
        msg_namelen: std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        msg_iov: &mut iov,
        msg_iovlen: 1,
        msg_control: ctrl_buf.as_mut_ptr() as *mut _,
        msg_controllen: ctrl_buf.len(),
        msg_flags: 0,
    };
    let n = unsafe { libc::recvmsg(fd, &mut msg, 0) };
    if n < 0 { return Err(std::io::Error::last_os_error()); }

    // Parse TTL from ancillary data
    let mut ttl: u8 = 0;
    let mut cmsg = unsafe { libc::CMSG_FIRSTHDR(&msg) };
    while !cmsg.is_null() {
        let cm = unsafe { &*cmsg };
        if cm.cmsg_level == libc::IPPROTO_IP && cm.cmsg_type == libc::IP_TTL {
            // IP_TTL ancillary data is a c_int
            let data = unsafe { libc::CMSG_DATA(cmsg) };
            let val: libc::c_int = unsafe { std::ptr::read_unaligned(data as *const libc::c_int) };
            ttl = val as u8;
        }
        cmsg = unsafe { libc::CMSG_NXTHDR(&msg, cmsg) };
    }
    Ok((n as usize, /* parse src_addr */, ttl))
}
```

**IMPORTANT INTEGRATION NOTE:** `tokio::net::UdpSocket` wraps the raw fd and owns nonblocking mode. To use raw `recvmsg` safely, you must use `socket.try_recv_from` combined with `socket.readable().await`, or use a `socket2::Socket` directly and convert to tokio via `UdpSocket::from_std`. The cleanest pattern is: create via `socket2::Socket`, call `setsockopt` for `IP_RECVTTL` and `IP_TTL`, set nonblocking, then convert to `tokio::net::UdpSocket::from_std(socket.into())`. Then for `recvmsg`, call `socket.readable().await` then `socket.try_io(Interest::READABLE, || { /* raw recvmsg */ })`.

### Pattern 7: BGP NOTIFICATION with BFD Down subcode (RFC 9384)
**What:** Add a `bfd_down()` constructor to `NotificationMessage`. Error code 6, subcode 10.
**When to use:** When Router receives `BfdEvent::Down(peer_addr)`.

```rust
// src/bgp/messages.rs — add to NotificationMessage impl
/// RFC 9384: BFD Down — error code 6 (Cease), subcode 10.
pub fn bfd_down() -> Self {
    Self { error_code: 6, error_subcode: 10, data: vec![] }
}
```

In `src/router.rs` event loop, handle `BfdEvent::Down`:
```rust
// In router event loop select! branch for bfd_event_rx:
BfdEvent::Down(peer_ip) => {
    tracing::warn!(?peer_ip, "BFD session down — sending NOTIFICATION Cease BFD Down");
    // Find the peer's cmd_tx in peer_states or keep a separate map
    if let Some(cmd_tx) = peer_cmd_txs.get(&peer_ip) {
        let notif = NotificationMessage::bfd_down();
        let _ = cmd_tx.try_send(PeerCommand::SendNotification(notif));
        // Or: PeerCommand::Shutdown (sends NOTIFICATION Cease internally)
    }
}
```

**Existing PeerCommand::Shutdown sends Cease (6,4)**, not (6,10). You need either:
- Add `PeerCommand::SendNotification(NotificationMessage)` variant to session.rs
- Or: add `PeerCommand::BfdDown` that hardcodes the subcode

The simplest approach matching the codebase style: add `PeerCommand::BfdShutdown` that the session actor handles by sending `NotificationMessage::bfd_down()` then closing.

### Pattern 8: FRR BFD Configuration (Containerlab)
**What:** Enable `bfdd` daemon and configure `neighbor X bfd` in FRR.
**When to use:** BFD-05 Containerlab validation.

```
# labs/frr/daemons — change bfdd=no to bfdd=yes
bfdd=yes

# labs/frr/frr.conf — add BFD peer and BGP neighbor bfd command
bfd
 peer 10.0.0.2
  no shutdown
!

router bgp 65001
  neighbor 10.0.0.2 remote-as 65000
  neighbor 10.0.0.2 timers 10 30
  neighbor 10.0.0.2 bfd        ← add this line
```

FRR default BFD timers: detect-mult=3, rx=300ms, tx=300ms. These match the OpenRouter defaults exactly, so interoperability is guaranteed.

### Anti-Patterns to Avoid
- **One Tokio task per BFD session:** Spawning a task per peer creates N concurrent timers and complicates shutdown. BfdManager as a single actor handles all sessions in one select! loop — simpler and efficient for the number of BGP peers (~5 in Containerlab).
- **Using tokio::net::UdpSocket::recv_from() for TTL validation:** `recv_from` does not expose ancillary data. TTL validation requires `recvmsg`. Must use `try_io` with raw recvmsg.
- **Blocking the Router event loop for BFD:** BfdManager must be independent. Only `BfdEvent::Down` crosses into the Router loop — no synchronous calls.
- **Sending BFD packets from source port 3784:** RFC 5881 requires source port in range 49152–65535 (ephemeral). Binding to 3784 only for receiving; the OS will assign an ephemeral source port on sendto unless you explicitly bind source port (don't bind source port for TX packets).

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Timer jitter | Custom jitter logic | Inline: `interval ± 25%` with simple rand | RFC 5880 §6.8.7 says "a random jitter of up to 25%" — but FRR doesn't apply jitter at these rates and it complicates testing. Omit jitter for v2.2. |
| Packet serialization | Custom bit manipulation | See encode/decode pattern above | 24-byte fixed format is simple enough to hand-roll (no external crate needed) |
| State machine framework | Generic FSM library | Direct match in manager.rs | BFD FSM has only 4 states — a state machine crate adds dependency complexity for minimal gain |
| UDP socket creation | Raw libc socket() call | socket2::Socket then into tokio | Established pattern in this codebase (peer_manager.rs lines 61-70) |

**Key insight:** BFD's simplicity (24-byte packet, 4-state machine, 2 timers) means the right approach is direct implementation, not framework adoption.

---

## Common Pitfalls

### Pitfall 1: TTL Receive Validation Complexity
**What goes wrong:** `tokio::net::UdpSocket::recv_from()` does not deliver TTL in ancillary data. Code compiles and runs but TTL validation never fires.
**Why it happens:** The standard Tokio UDP API abstracts away `recvmsg` ancillary data — it was designed for simplicity, not protocol-level socket options.
**How to avoid:** Use `socket.readable().await` + `socket.try_io(Interest::READABLE, || raw_recvmsg(fd, ...))`. Must call `setsockopt(IP_RECVTTL, 1)` before the socket is converted to tokio.
**Warning signs:** TTL validation logging never appears even on test packets.

**Non-fatal failure path:** If `setsockopt(IP_RECVTTL)` fails (e.g., unexpected kernel configuration), log a warning and continue without TTL validation rather than crashing. Log: `"BFD: IP_RECVTTL setsockopt failed — TTL validation disabled (security degraded)"`.

### Pitfall 2: Discriminator Demultiplexing During Handshake
**What goes wrong:** During Init state, the remote's `Your Discriminator` is 0 (they haven't seen our discriminator yet). If you demux solely by `Your Discriminator`, early packets get dropped.
**Why it happens:** RFC 5880 §6.3 says: "If Your Discriminator is nonzero, it MUST be used to select the session. Otherwise demultiplex by source address."
**How to avoid:** Two-path demux: if `your_discriminator != 0`, look up by discriminator; else look up by source IP address.

### Pitfall 3: Detection Timer Not Reset on Poll/Final Exchange
**What goes wrong:** During timer negotiation (P/F bit exchange), the detection timer continues running and may fire spuriously, causing a false Down event.
**Why it happens:** RFC 5880 §6.8.4 says detection timer is NOT reset upon receiving a poll packet — only upon receiving a packet that is not a poll-only (F-bit) response.
**How to avoid:** Only reset the detection timer (deadline) on packets where the F bit is 0 (or when going from Down/Init→Up).

### Pitfall 4: BGP Hold Timer Still Active After BFD Down
**What goes wrong:** BFD fires, BfdEvent::Down is sent, but if the peer's `cmd_tx` is unavailable (session already in Idle), the NOTIFICATION is silently dropped. Hold timer fires 90 seconds later as if BFD never fired.
**Why it happens:** `try_send` returns `Err` when channel is full or closed; the error is silently ignored.
**How to avoid:** Check the result of sending to peer cmd_tx. Log if the send fails. The session may already be down (acceptable) or may be stuck.

### Pitfall 5: FRR BFD Interoperability — Source Port
**What goes wrong:** FRR sends BFD control packets from port 3784 in some configurations (violation of RFC 5881, but it happens). If OpenRouter validates source port, FRR sessions never come up.
**Why it happens:** FRR bfdd has had bugs around source port selection.
**How to avoid:** Do NOT validate source port on received BFD packets. Validate only: TTL=255, destination port=3784, packet length >= 24, version=1.

### Pitfall 6: AdminDown State Handling
**What goes wrong:** When BGP peer is admin-down, BFD continues sending packets, causing the remote to show the BFD session as Up even though BGP is down.
**Why it happens:** Missing the signal from Router/PeerManager to put BFD session into AdminDown state.
**How to avoid:** When Router processes an `admin_down` config change for a peer, send `BfdCommand::AdminDown` to BfdManager. In AdminDown state, set `sta=AdminDown` (0) in all outgoing packets and stop the TX interval timer. Resume on `BfdCommand::AdminUp`.

### Pitfall 7: socket2 recvmsg on Tokio UdpSocket
**What goes wrong:** Calling socket2's `Socket::recvmsg()` on a socket that was created as a `tokio::net::UdpSocket` doesn't work — tokio owns the fd.
**Why it happens:** `tokio::net::UdpSocket` does not expose `recvmsg` directly.
**How to avoid:** Create the socket with `socket2::Socket::new(Domain::IPV4, Type::DGRAM, None)`, call `setsockopt`, set nonblocking, then `tokio::net::UdpSocket::from_std(socket2_socket.into())`. Then use `socket.try_io()` for raw recvmsg calls.

---

## Code Examples

Verified patterns from existing codebase and RFC sources:

### Existing socket2 pattern (peer_manager.rs lines 61-70 — HIGH confidence)
```rust
// This exact pattern is used in peer_manager.rs for IPv6 TCP — same approach for UDP
use socket2::{Domain, Protocol, Socket, Type};
let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
socket.set_reuse_address(true)?;
socket.bind(&"0.0.0.0:3784".parse::<SocketAddr>().unwrap().into())?;
socket.set_nonblocking(true)?;
let std_socket: std::net::UdpSocket = socket.into();
let udp = tokio::net::UdpSocket::from_std(std_socket)?;
```

### BFD Discriminator Generation (Claude's discretion — sequential is sufficient)
```rust
// In BfdManager: simple sequential discriminator, starting at 1
let mut next_discriminator: u32 = 1;
fn next_disc(counter: &mut u32) -> u32 {
    let d = *counter;
    *counter = counter.wrapping_add(1).max(1);  // never returns 0
    d
}
```

### NotificationMessage::bfd_down() (follows existing pattern — HIGH confidence)
```rust
// RFC 9384: error_code=6 (Cease), error_subcode=10 (BFD Down)
pub fn bfd_down() -> Self {
    Self { error_code: 6, error_subcode: 10, data: vec![] }
}
```

### gRPC Proto additions (follows existing pattern — HIGH confidence)
```protobuf
// Add to openrouter.proto
service ManagementService {
  // ... existing RPCs ...
  rpc GetBfdPeers (GetBfdPeersRequest) returns (GetBfdPeersResponse);
}

message GetBfdPeersRequest {}

message GetBfdPeersResponse {
  repeated BfdPeerState peers = 1;
}

message BfdPeerState {
  string peer_address = 1;
  uint32 local_discriminator = 2;
  uint32 remote_discriminator = 3;
  string state = 4;           // "AdminDown", "Down", "Init", "Up"
  uint32 tx_interval_ms = 5;  // negotiated TX interval in milliseconds
  uint32 rx_interval_ms = 6;  // negotiated RX interval in milliseconds
  uint32 detect_mult = 7;
  uint64 packets_sent = 8;
  uint64 packets_received = 9;
}
```

### ManagementCommand additions (follows existing pattern — HIGH confidence)
```rust
// Add to ManagementCommand enum in commands.rs
GetBfdPeers {
    reply_tx: oneshot::Sender<Vec<BfdPeerState>>,
},

// Add BfdPeerState struct
#[derive(Debug, Clone, Default)]
pub struct BfdPeerState {
    pub peer_address: String,
    pub local_discriminator: u32,
    pub remote_discriminator: u32,
    pub state: String,
    pub tx_interval_ms: u32,
    pub rx_interval_ms: u32,
    pub detect_mult: u8,
    pub packets_sent: u64,
    pub packets_received: u64,
}
```

### format_bfd_peers() display (follows format_bgp_summary pattern — HIGH confidence)
```rust
// Replace format_bfd_stub() in display.rs
pub fn format_bfd_peers(peers: &[BfdPeerState]) -> String {
    if peers.is_empty() {
        return "No BFD peers configured.\n".to_string();
    }
    let mut out = String::new();
    out.push_str(&format!(
        "{:<18} {:>12} {:>12} {:>10} {:>8}/{:<8} {:>6} {:>10} {:>10}\n",
        "Peer", "LocalDisc", "RemoteDisc", "State", "TX(ms)", "RX(ms)", "DtMlt", "PktSent", "PktRcvd"
    ));
    out.push_str(&"-".repeat(100));
    out.push('\n');
    for p in peers {
        out.push_str(&format!(
            "{:<18} {:>12} {:>12} {:>10} {:>8}/{:<8} {:>6} {:>10} {:>10}\n",
            p.peer_address,
            p.local_discriminator,
            if p.remote_discriminator == 0 { "pending".to_string() } else { p.remote_discriminator.to_string() },
            p.state,
            p.tx_interval_ms,
            p.rx_interval_ms,
            p.detect_mult,
            p.packets_sent,
            p.packets_received,
        ));
    }
    out
}
```

### BfdManager event loop skeleton
```rust
pub async fn run(mut self) {
    loop {
        tokio::select! {
            // Receive BFD packet from network
            Ok(()) = self.socket.readable() => {
                self.recv_and_process().await;
            }
            // Process commands from Router
            Some(cmd) = self.cmd_rx.recv() => {
                self.handle_command(cmd).await;
            }
            // Per-session TX ticks are driven inside recv_and_process / session timers
            // Detection timer fires are polled via a min-heap or by iterating sessions
        }
    }
}
```

**Note on detection timer management:** With ~5 sessions, iterating all sessions on each select! wake is acceptable. A more scalable approach uses a `BinaryHeap<(Instant, IpAddr)>` for detection deadlines and a `tokio::time::sleep_until` for the earliest deadline. For v2.2 scale, the simple approach works.

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| BGP hold timer for failure detection (90s) | BFD sub-second detection (900ms) | RFC 5880 published 2010 | 100x faster failure detection |
| Per-session BFD task | Single BfdManager actor with session map | Project decision | Simpler, consistent with existing actors |
| `nix` crate for socket2 recvmsg | `socket2` 0.6 MsgHdrMut + `libc` direct setsockopt | socket2 0.6.0 (2024) | One less dependency |

**Deprecated/outdated:**
- BGP NOTIFICATION subcode 4 (Administrative Reset) for BFD-triggered teardown: RFC 9384 (2023) assigned subcode 10 specifically for BFD Down. Use subcode 10.
- BFD strict-mode: IETF draft (rev 16), not yet RFC. Excluded from scope per REQUIREMENTS.md.

---

## Open Questions

1. **Detection timer implementation for multiple sessions**
   - What we know: Tokio has no built-in "timer wheel" for N concurrent deadlines.
   - What's unclear: Whether `sleep_until` in the select! loop or iterating sessions on each wake is cleaner.
   - Recommendation: Iterate sessions on each recv wake (at most ~5 peers). Add a `tokio::time::sleep` for the next earliest detection deadline as a third select! branch. Simple and sufficient.

2. **TTL validation non-fatal path**
   - What we know: `setsockopt(IP_RECVTTL)` works on Linux 6.8 (lab environment). The project runs on Linux.
   - What's unclear: If the setsockopt fails or TTL ancillary data is absent from a packet (could happen if kernel strips it under load?).
   - Recommendation: Log and drop packets with TTL != 255. If `setsockopt` fails at startup, log warning and proceed without TTL validation. Do not crash BfdManager.

3. **BfdManager wiring into main.rs / Router**
   - What we know: Router spawns FIB, RIB, PeerManager, and gRPC in `router.rs::run()`. BfdManager follows the same pattern.
   - What's unclear: Whether BfdCommand should come through the Router event loop or directly from a management channel.
   - Recommendation: Route through Router event loop (consistent with all other actors). On config change (EditConfig), Router sends `BfdCommand::AddPeer` / `BfdCommand::RemovePeer` to BfdManager directly.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test (`cargo test`) + `tokio::test` |
| Config file | None — tests in-module (`#[cfg(test)]`) or `tests/` |
| Quick run command | `cargo test --lib bfd` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| BFD-01 | BFD state machine: Down→Init→Up transitions | unit | `cargo test --lib bfd::session` | ❌ Wave 0 |
| BFD-01 | Packet encode/decode round-trip | unit | `cargo test --lib bfd::packet` | ❌ Wave 0 |
| BFD-01 | Decode rejects invalid version/length | unit | `cargo test --lib bfd::packet` | ❌ Wave 0 |
| BFD-02 | Timer negotiation: agreed_tx = max(local, remote) | unit | `cargo test --lib bfd::session` | ❌ Wave 0 |
| BFD-02 | Detection time = detect_mult * agreed_tx | unit | `cargo test --lib bfd::session` | ❌ Wave 0 |
| BFD-03 | PeerConfig `bfd = true` deserializes from TOML | unit | `cargo test --lib config::types` | ❌ Wave 0 |
| BFD-04 | NotificationMessage::bfd_down() has error_code=6, subcode=10 | unit | `cargo test --lib bgp::messages` | ❌ Wave 0 |
| BFD-05 | FRR BFD session comes Up in Containerlab | integration/manual | `labs/run-tests-bfd.sh` | ❌ Wave 0 |
| BFD-05 | `ip link set down` causes BGP teardown < 1s | integration/manual | Manual Containerlab test | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib`
- **Per wave merge:** `cargo test` (full suite)
- **Phase gate:** Full suite green + Containerlab BFD validation before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/bfd/packet.rs` — covers BFD-01 encode/decode
- [ ] `src/bfd/session.rs` — covers BFD-01 state machine, BFD-02 timers
- [ ] `src/bfd/manager.rs` — integration logic
- [ ] `src/bfd/mod.rs` — module entry point
- [ ] `src/config/types.rs` — add `bfd: bool` to PeerConfig (BFD-03)
- [ ] `src/bgp/messages.rs` — add `bfd_down()` (BFD-04)
- [ ] `labs/frr/daemons` — enable bfdd=yes (BFD-05)
- [ ] `labs/frr/frr.conf` — add `neighbor X bfd` (BFD-05)
- [ ] `labs/run-tests-bfd.sh` — Containerlab validation script (BFD-05)

---

## Sources

### Primary (HIGH confidence)
- [RFC 5880 — Bidirectional Forwarding Detection (BFD)](https://www.rfc-editor.org/rfc/rfc5880.html) — §4.1 packet format, §6.2 state machine, §6.8 timer negotiation
- [RFC 5881 — BFD for IPv4/IPv6 Single Hop](https://www.rfc-editor.org/rfc/rfc5881.html) — UDP port 3784, TTL=255, source port range 49152-65535
- [RFC 9384 — BGP Cease NOTIFICATION Subcode for BFD](https://datatracker.ietf.org/doc/rfc9384/) — error code 6, subcode 10
- [FRR BFD Documentation](https://docs.frrouting.org/en/latest/bfd.html) — FRR bfdd daemon config, `neighbor X bfd` syntax, default timers
- Project codebase: `src/tcp_md5.rs`, `src/peer_manager.rs` — socket2 + libc patterns
- Project codebase: `src/bgp/messages.rs` — NotificationMessage constructor pattern
- Project codebase: `proto/openrouter.proto` — gRPC message/RPC pattern

### Secondary (MEDIUM confidence)
- [socket2 crate docs](https://docs.rs/socket2/latest/socket2/struct.Socket.html) — recvmsg/MsgHdrMut availability confirmed in 0.6.0
- [socket2 CHANGELOG](https://github.com/rust-lang/socket2/blob/master/CHANGELOG.md) — v0.6.0 added `recvmsg` and `MsgHdrMut`
- [socket2 issue #313](https://github.com/rust-lang/socket2/issues/313) — ancillary data support status (resolved in 0.6.0)

### Tertiary (LOW confidence)
- No LOW confidence findings. All key claims are verified by RFC text or codebase inspection.

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all crates verified in Cargo.lock; no new dependencies needed
- Architecture: HIGH — follows established actor pattern; RFC text directly consulted
- Pitfalls: HIGH — TTL ancillary data complexity verified via socket2 issue tracker and libc docs; FRR interop from official FRR docs
- Timer negotiation: HIGH — directly from RFC 5880 §6.8.2 text

**Research date:** 2026-03-23
**Valid until:** 2026-09-23 (stable RFCs; socket2 0.6.x API stable)
