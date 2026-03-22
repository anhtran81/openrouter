# Phase 22: Transport and Containerlab Validation - Research

**Researched:** 2026-03-22
**Domain:** Rust dual-stack TCP transport, TOML serde type migration, Containerlab FRR/BIRD IPv6 config
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion.

### Claude's Discretion
- How to change PeerConfig.address from Ipv4Addr to IpAddr while preserving backward compatibility
- How to implement dual-stack listening (two separate TcpListeners vs single dual-stack socket)
- How to handle TCP-MD5 on IPv6 sockets (may need separate socket options)
- How to wire outbound IPv6 peer connections through the existing connect path
- Containerlab topology changes for IPv6 peering (FRR address-family ipv6 unicast, BIRD channel ipv6)
- eBGP next-hop rewriting for IPv6 outbound (using local_address or link-local)

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.

Per REQUIREMENTS.md: TCP-MD5 for IPv6 peers is explicitly out of scope for v2.1 (TCP-AO is the proper IPv6 auth solution, deferred to v2.2).
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| XPORT-01 | Router can establish BGP session over IPv6 TCP transport | PeerConfig.address: Ipv4Addr→IpAddr; outbound connect path uses TcpSocket::new_v6(); session.rs execute_actions uses IpAddr not Ipv4Addr |
| XPORT-02 | Router listens on both IPv4 (0.0.0.0:179) and IPv6 ([::]:179) for incoming connections | Two separate TcpListeners (IPV6_V6ONLY=true on the v6 listener); both polled in the same select! loop |
| XPORT-03 | Containerlab topology validates end-to-end IPv6 route exchange with FRR peer | New frr-v6 node with address-family ipv6 unicast + neighbor activate; new topology file or extended topology |
| XPORT-04 | Containerlab topology validates end-to-end IPv6 route exchange with BIRD peer | New/updated bird config with `ipv6 { import all; export ... };` channel; verify with birdc |
</phase_requirements>

---

## Summary

Phase 22 wires IPv6 TCP transport into the existing peer_manager/session infrastructure and validates the complete stack with live FRR and BIRD peers in Containerlab. The codebase already supports IPv6 at every layer above the transport: codec (Phase 17), capabilities (Phase 18), RIB (Phase 19), policy (Phase 20), FIB (Phase 21). What remains is changing the socket/config layer.

The core Rust change is three tightly coupled things: (1) `PeerConfig.address: Ipv4Addr` becomes `IpAddr`, (2) `PeerManager` adds a second `TcpListener` bound to `[::]:179` with `IPV6_V6ONLY=true`, and (3) the outbound connect loop dispatches to `TcpSocket::new_v6()` when the peer address is `IpAddr::V6`. The session/FSM layer already accepts `SocketAddr` (which is AF-agnostic) and the `execute_actions` function signature takes `&Ipv4Addr` for the peer address — this must change to `&IpAddr` or `&SocketAddr` since the FSM actions (ReportSessionEstablished, ReportSessionDown) need to construct `SocketAddr` events.

The sessions HashMap in PeerManager currently keys on `Ipv4Addr`. It must change to `IpAddr` so IPv6 peer sessions are tracked correctly. The `SessionCmdTxUpdated` event also carries `Ipv4Addr` — it must become `IpAddr`. These are type-mechanical changes with no logic implications.

TCP-MD5 short-circuits at the `password` check: the existing code already has `connect_with_md5` rejecting IPv6 (explicit error). The `build_listener_with_md5` function is IPv4-only (`Domain::IPV4`). Since TCP-MD5 for IPv6 is out of scope, the auth_peers filter in PeerManager must explicitly guard IPv6 peers (skip them from MD5 key setup) rather than letting them reach the IPv4-only code path.

**Primary recommendation:** Two separate TcpListeners (not dual-stack single socket). IPV6_V6ONLY=true on the v6 listener allows both IPv4 and IPv6 listeners to bind port 179 simultaneously. The existing `tokio::select!` loop in `PeerManager::run` gains a second accept arm. This is the simplest, most explicit approach and avoids platform-specific dual-stack behavior.

---

## Standard Stack

### Core (already in Cargo.toml — no new dependencies needed)

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| socket2 | 0.6.3 (in Cargo.toml) | `set_only_v6(true)` on IPv6 listener socket; Domain::IPV6 socket creation | Already used for TCP-MD5; `set_only_v6` confirmed in 0.6.3 source |
| tokio::net::TcpSocket | 1.x (in Cargo.toml) | `TcpSocket::new_v6()` for outbound IPv6 connect | Existing outbound connect uses `TcpSocket::new_v4()` — symmetric pattern |
| std::net::IpAddr | std | Replace `Ipv4Addr` in PeerConfig, PeerManager sessions key, PeerEvent | `IpAddr` is the AF-agnostic standard type |

### No New Dependencies

All required functionality is available in `socket2 0.6.3` (already in Cargo.toml) and `tokio` (already present). No new crates are needed.

**Version verification:** `socket2 0.6.3` confirmed in `/home/anh/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/socket2-0.6.3/`. Method `set_only_v6` confirmed at line 2058. `Domain::IPV6` confirmed.

---

## Architecture Patterns

### Pattern 1: Dual Listener in PeerManager::run()

The existing `PeerManager::run()` builds one `TcpListener` on `0.0.0.0:179`. Add a second listener on `[::]:179` with `IPV6_V6ONLY=true` using socket2. Both are polled in the same `tokio::select!` loop.

**Building the IPv6 listener:**
```rust
// Source: socket2 0.6.3 src/lib.rs example + src/socket.rs set_only_v6
fn build_v6_listener(bind_addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.set_only_v6(true)?;  // IPV6_V6ONLY=true: allows IPv4 listener to coexist on port 179
    socket.bind(&bind_addr.into())?;
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    tokio::net::TcpListener::from_std(std_listener)
}
```

**Key insight:** `set_only_v6(true)` is mandatory. Without it, Linux may default to dual-stack mode where the IPv6 socket also accepts IPv4 connections, which would conflict with the existing IPv4 listener on port 179. With `IPV6_V6ONLY=true`, both sockets can bind port 179 simultaneously — the IPv4 socket handles `0.0.0.0:179` connections and the IPv6 socket handles `[::]:179` connections independently.

**select! extension:**
```rust
tokio::select! {
    accept_result = v4_listener.accept() => { /* existing path */ }
    accept_result = v6_listener.accept() => { /* new path — same logic, IpAddr::V6 */ }
    Some(event) = pm_event_rx.recv() => { self.handle_peer_event(event).await; }
}
```

### Pattern 2: PeerConfig.address Migration (Ipv4Addr → IpAddr)

TOML `serde` deserializes both `"10.0.0.1"` (Ipv4Addr) and `"2001:db8::1"` (Ipv6Addr) correctly when the field is typed as `IpAddr`. The change is backward compatible: existing TOML configs with IPv4 string values (`address = "10.0.0.1"`) continue to deserialize without modification.

```rust
// src/config/types.rs — before
pub struct PeerConfig {
    pub address: Ipv4Addr,
    pub local_address: Option<Ipv4Addr>,
    ...
}

// after
pub struct PeerConfig {
    pub address: IpAddr,
    pub local_address: Option<IpAddr>,
    ...
}
```

**Backward compatibility test:** Deserializing `address = "10.0.0.1"` into `IpAddr` yields `IpAddr::V4(Ipv4Addr::new(10,0,0,1))`. Existing config fixtures continue to work.

### Pattern 3: Outbound Connect Dispatch

The outbound retry loop in `spawn_peer` currently hard-codes `TcpSocket::new_v4()` in the `local_address` branch and `SocketAddr::new(peer_addr.into(), 179)` with a v4 assumption. With `peer_addr: IpAddr`, dispatch on the address family:

```rust
let addr: SocketAddr = SocketAddr::new(config.address, 179);
let connect_result = match (config.password.as_deref(), config.local_address, config.address) {
    (Some(pw), _, _) => {
        // TCP-MD5 only valid for IPv4 peers (IPv6 TCP-AO is v2.2)
        // Guard: skip if IPv6 peer
        if config.address.is_ipv6() {
            Err(std::io::Error::new(std::io::ErrorKind::Unsupported,
                "TCP-MD5 not supported for IPv6 peers (use TCP-AO, v2.2)"))
        } else {
            let local = config.local_address.map(|ip| SocketAddr::new(ip, 0));
            connect_with_md5(addr, local, pw).await
        }
    }
    (None, Some(local_ip), _) => {
        let bind_addr = SocketAddr::new(local_ip, 0);
        let socket = if config.address.is_ipv6() {
            tokio::net::TcpSocket::new_v6()
        } else {
            tokio::net::TcpSocket::new_v4()
        }?;
        socket.bind(bind_addr)?;
        socket.connect(addr).await
    }
    (None, None, _) => tokio::net::TcpStream::connect(addr).await,
};
```

### Pattern 4: Sessions HashMap Key Migration

`PeerManager.sessions: HashMap<Ipv4Addr, SessionHandle>` must change to `HashMap<IpAddr, SessionHandle>`. All `sessions.get_mut(&peer_ip)` and `sessions.insert(peer_addr, ...)` calls compile directly — `IpAddr` implements `Hash + Eq`.

The `SessionCmdTxUpdated` variant in `PeerEvent` carries `peer_addr: Ipv4Addr` — this must become `IpAddr`.

### Pattern 5: session.rs execute_actions Signature

`execute_actions` takes `peer_addr: &Ipv4Addr` and constructs `SocketAddr::new((*peer_addr).into(), 179)` for events. Change to `peer_addr: &IpAddr` and use `SocketAddr::new(*peer_addr, 179)` (IpAddr already works as the first argument to SocketAddr::new).

### Pattern 6: FRR IPv6 Peer Configuration

FRR requires explicit neighbor activation under `address-family ipv6 unicast`. The `neighbor activate` command is NOT implicit for IPv6 (unlike IPv4 which is active by default in some FRR builds).

```
router bgp 65006
  bgp router-id 10.0.0.X
  neighbor 2001:db8:1::1 remote-as 65000
  neighbor 2001:db8:1::1 timers 10 30
  neighbor 2001:db8:1::1 timers connect 5
  !
  address-family ipv6 unicast
    neighbor 2001:db8:1::1 activate
    network 2001:db8:100::/48
    neighbor 2001:db8:1::1 route-map PERMIT-ALL in
    neighbor 2001:db8:1::1 route-map PERMIT-ALL out
  exit-address-family
!
ipv6 route 2001:db8:100::/48 Null0
```

Key FRR pitfall: `no bgp default ipv4-unicast` prevents FRR from sending IPv4 NLRI on an IPv6 session (see STATE.md concern: "FRR dual-stack behavior may send IPv4 NLRI over IPv6 TCP session uninvited"). Add this to the FRR IPv6 peer config to prevent mixed-family UPDATEs on the session.

### Pattern 7: BIRD2 IPv6 Channel Configuration

BIRD2 uses channels (not address-families) within a BGP protocol block:

```
protocol bgp openrouter_v6 {
    local 2001:db8:1::2 as 65007;
    neighbor 2001:db8:1::1 as 65000;
    hold time 90;
    keepalive time 30;

    ipv6 {
        import all;
        export where net ~ [2001:db8:200::/48];
    };
}
```

BIRD2 verification command: `birdc show protocols openrouter_v6` and `birdc show route where proto = "openrouter_v6"`.

### Pattern 8: Containerlab IPv6 Addressing

Containerlab supports assigning IPv6 addresses to node interfaces via the `exec` block. For dual-stack peering, assign both IPv4 (existing) and IPv6 addresses:

```yaml
frr-v6:
  kind: linux
  image: frrouting/frr:latest
  binds:
    - ./frr-v6/frr.conf:/etc/frr/frr.conf:ro
    - ./frr-v6/daemons:/etc/frr/daemons:ro
  exec:
    - ip addr add 2001:db8:1::2/64 dev eth1
    - ip -6 route add 2001:db8:100::/48 via :: dev lo  # static for export
    - ip link set eth1 up
```

The openrouter node must also have its IPv6 address configured:
```yaml
openrouter:
  exec:
    - ip addr add 2001:db8:1::1/64 dev eth6   # new link to frr-v6
```

### Recommended Project Structure Changes

```
labs/
├── topology.clab.yml              # existing — extend with IPv6 nodes
├── topology-ipv6.clab.yml         # NEW: IPv6 validation topology (separate file)
├── frr-v6/                        # NEW: FRR IPv6-only peer config
│   ├── frr.conf
│   └── daemons
├── bird-v6/                       # NEW: BIRD IPv6 channel config (or extend bird/)
│   └── bird.conf
├── openrouter-ipv6.toml           # NEW: router config with IPv6 peer entries
└── run-tests-ipv6.sh              # NEW: IPv6 integration test script
```

Alternative: extend the existing `topology.clab.yml` by adding `frr-v6` and `bird-v6` nodes. The separate topology file approach avoids touching working IPv4 tests.

### Anti-Patterns to Avoid

- **Single dual-stack socket on `[::]:179` with `set_only_v6(false)`:** Tempting but problematic — IPv4 connections arrive as IPv4-mapped addresses (`::ffff:10.0.0.1`), breaking the existing peer-lookup logic (sessions map keyed by IPv4). Two separate listeners is simpler and explicit.
- **Changing PeerEvent::SessionCmdTxUpdated to carry `SocketAddr` instead of `IpAddr`:** Unnecessarily broad — the event needs the peer key (IpAddr), not the port. Use `IpAddr` consistently.
- **Using `TcpStream::connect("[::]:179")` for IPv6:** This should work but is less explicit than `TcpSocket::new_v6().connect(addr)`. The explicit socket creation is consistent with the existing `local_address` bind path.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IPV6_V6ONLY socket option | Manual `libc::setsockopt` with `IPPROTO_IPV6` | `socket2::Socket::set_only_v6(true)` | Already in Cargo.toml; one-liner; correct ABI |
| IPv6 socket creation | `libc::socket(AF_INET6, ...)` | `socket2::Socket::new(Domain::IPV6, ...)` or `tokio::net::TcpSocket::new_v6()` | Handles non-blocking, async integration |
| IPv6 address parsing in TOML | Custom deserializer | `serde` + `std::net::IpAddr` (automatically handles both v4 and v6 strings) | Zero-cost, backward compatible |

**Key insight:** The socket2 crate already in use for TCP-MD5 provides everything needed for the IPv6 listener. No new dependencies.

---

## Common Pitfalls

### Pitfall 1: Missing IPV6_V6ONLY Causes EADDRINUSE
**What goes wrong:** Creating the IPv6 listener with `set_only_v6(false)` (or not calling it — Linux default varies by kernel config) while the IPv4 listener is already bound to `0.0.0.0:179`. The dual-stack IPv6 socket conflicts with the IPv4 socket on port 179, causing `EADDRINUSE`.
**Why it happens:** Linux with `net.ipv6.bindv6only=0` (common default) creates dual-stack sockets by default. The dual-stack socket captures both IPv4 and IPv6 connections, conflicting with the separate IPv4 socket.
**How to avoid:** Always call `socket.set_only_v6(true)` before `bind()` on the IPv6 listener.
**Warning signs:** `EADDRINUSE` when binding `[::]:179` even though only `0.0.0.0:179` is already bound.

### Pitfall 2: FRR Sends IPv4 NLRI Over IPv6 TCP Session
**What goes wrong:** STATE.md documented concern: FRR may send IPv4 NLRI over an IPv6 TCP session because it negotiates both IPv4 and IPv6 capabilities on all sessions by default.
**Why it happens:** FRR's default behavior enables IPv4 unicast for all sessions unless `no bgp default ipv4-unicast` is configured.
**How to avoid:** Add `no bgp default ipv4-unicast` to the FRR IPv6 peer config. This restricts the session to IPv6 NLRI only.
**Warning signs:** Router receives UPDATEs with `PathAttribute::NextHop` (type 3) on an IPv6 session — these should be rejected per RFC 4760 (already tested in CODEC-05).

### Pitfall 3: sessions HashMap Key Type Mismatch After Migration
**What goes wrong:** `PeerManager.sessions` changed from `HashMap<Ipv4Addr, SessionHandle>` to `HashMap<IpAddr, SessionHandle>`. Code that formerly called `sessions.get(&peer_ipv4)` where `peer_ipv4: Ipv4Addr` now fails to find entries if the key was inserted as `IpAddr::V4(peer_ipv4)` — because `Ipv4Addr` and `IpAddr::V4(Ipv4Addr)` are different keys in a `HashMap<IpAddr>`.
**Why it happens:** `IpAddr::V4(x) == IpAddr::V4(y)` iff `x == y`, which is correct. But code that calls `sessions.get(&Ipv4Addr::from(x))` on a `HashMap<IpAddr>` will not compile — the key type must be `IpAddr`. This is a compile-time catch, not a runtime trap.
**How to avoid:** Ensure all callsites convert to `IpAddr` consistently. Grep for all `sessions.get(` / `sessions.insert(` usages after migration.

### Pitfall 4: session.rs peer_addr Still Typed as Ipv4Addr
**What goes wrong:** `execute_actions` takes `peer_addr: &Ipv4Addr`. When called with an IPv6 peer config, the `config.address` is `IpAddr::V6(...)`. The `.into()` conversion `(*peer_addr).into()` builds a `SocketAddr` correctly for IPv4, but with `IpAddr` the conversion `SocketAddr::new(*peer_addr, 179)` is direct and correct. The type mismatch is a compile error caught by the compiler.
**How to avoid:** Change `peer_addr: &Ipv4Addr` to `peer_addr: &IpAddr` in `execute_actions` signature and all call sites. Replace `SocketAddr::new((*peer_addr).into(), 179)` with `SocketAddr::new(*peer_addr, 179)`.

### Pitfall 5: TOML Backward Compatibility for IpAddr
**What goes wrong:** `address = "10.0.0.1"` in an existing TOML config file deserializing into `IpAddr`. Some serde configurations require exact format.
**Why it happens:** `IpAddr` derives `Deserialize` and accepts both IPv4 and IPv6 string formats. `"10.0.0.1"` correctly parses as `IpAddr::V4`.
**How to avoid:** Add a backward-compat test: deserialize an IPv4-string `address` field into `IpAddr` and assert it equals `IpAddr::V4(...)`. Run existing config fixture tests.
**Warning signs:** `toml::from_str` returning `Err` for configs with IPv4 address strings after migration.

### Pitfall 6: Missing TCP-MD5 Guard for IPv6 Peers
**What goes wrong:** An IPv6 peer config reaches `connect_with_md5()` which explicitly returns `Err` for IPv6 addresses (`"connect_with_md5 requires IPv4 peer address"`). Alternatively, `build_listener_with_md5` collects passwords from all peers including IPv6, builds a `Domain::IPV4` socket, and then tries to install an IPv6 address as a TCP-MD5 key, which the kernel rejects.
**How to avoid:** In the auth_peers collection in `PeerManager::run()`, filter out IPv6 peers: `.filter_map(|p| if p.address.is_ipv4() { p.password.as_ref().map(...) } else { None })`.

---

## Code Examples

### Building the IPv6 Listener (socket2 0.6.3, verified)
```rust
// Source: socket2 0.6.3 src/socket.rs:2058, src/lib.rs:39
use socket2::{Domain, Protocol, Socket, Type};
use std::net::SocketAddr;

fn build_v6_listener_plain(bind_addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.set_only_v6(true)?;  // IPV6_V6ONLY=true: required for coexistence with IPv4 listener
    socket.bind(&bind_addr.into())?;
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    tokio::net::TcpListener::from_std(std_listener)
}
```

### IpAddr-Based SocketAddr Construction
```rust
// std::net — IpAddr works directly as first arg to SocketAddr::new
let peer_ip: IpAddr = config.address;
let peer_socket = SocketAddr::new(peer_ip, 179);
// No .into() needed — SocketAddr::new accepts IpAddr directly
```

### FRR IPv6 Peer Config (no bgp default ipv4-unicast prevents mixed-family UPDATEs)
```
! frr-v6: AS 65006, 2001:db8:1::2
! openrouter: AS 65000, 2001:db8:1::1
!
frr defaults traditional
hostname frr-v6
no bgp default ipv4-unicast
!
router bgp 65006
  bgp router-id 10.0.0.X
  neighbor 2001:db8:1::1 remote-as 65000
  neighbor 2001:db8:1::1 timers 10 30
  neighbor 2001:db8:1::1 timers connect 5
  !
  address-family ipv6 unicast
    neighbor 2001:db8:1::1 activate
    network 2001:db8:100::/48
    neighbor 2001:db8:1::1 route-map PERMIT-ALL in
    neighbor 2001:db8:1::1 route-map PERMIT-ALL out
  exit-address-family
!
ipv6 route 2001:db8:100::/48 Null0
!
```

### BIRD2 IPv6 Channel Config
```
# bird-v6: AS 65007, local 2001:db8:1::3
# Peering with openrouter AS 65000 at 2001:db8:1::1
log syslog all;
router id 10.0.0.Y;   # BIRD router-id must still be IPv4

protocol device { }

protocol static {
    ipv6;
    route 2001:db8:200::/48 blackhole;
}

protocol bgp openrouter_v6 {
    local 2001:db8:1::3 as 65007;
    neighbor 2001:db8:1::1 as 65000;
    hold time 90;
    keepalive time 30;

    ipv6 {
        import all;
        export where net ~ [2001:db8:200::/48+];
    };
}
```

Note: BIRD2 `router id` must be an IPv4 address even for IPv6-only sessions. Use a dummy/loopback IPv4 address.

### OpenRouter TOML with IPv6 Peer
```toml
# IPv6 peer entry — address field accepts IpAddr strings
[[peers]]
address = "2001:db8:1::2"    # FRR IPv6 peer
remote_as = 65006
hold_time = 90
local_address = "2001:db8:1::1"   # openrouter's IPv6 address on that link
enable_ipv6 = true
inbound_route_map = "PERMIT-ALL"
outbound_route_map = "PERMIT-ALL"
```

### Integration Test Verification Commands (run-tests-ipv6.sh patterns)
```bash
# Verify FRR IPv6 session established
vtysh_cmd frr-v6 "show bgp ipv6 unicast summary"
# Look for time column (HH:MM:SS) — same frr_session_up() pattern

# Verify FRR received IPv6 route from openrouter
vtysh_cmd frr-v6 "show bgp ipv6 unicast 2001:db8:200::/48"

# Verify IPv6 FIB installation on openrouter node
clab_exec openrouter "ip -6 route show"
# Check for 2001:db8:100::/48 (FRR's exported prefix)

# Verify BIRD IPv6 session
clab_exec bird-v6 "birdc show protocols openrouter_v6"
# Look for "Established"

# Verify BIRD received IPv6 route
clab_exec bird-v6 "birdc show route"
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Single IPv4 listener on `0.0.0.0:179` | Dual listeners: `0.0.0.0:179` + `[::]:179` with `IPV6_V6ONLY=true` | Phase 22 | Both IPv4 and IPv6 peers can connect simultaneously |
| `PeerConfig.address: Ipv4Addr` | `PeerConfig.address: IpAddr` | Phase 22 | IPv6 peer configs are now valid TOML |
| `PeerManager.sessions: HashMap<Ipv4Addr, ...>` | `HashMap<IpAddr, ...>` | Phase 22 | IPv6 sessions tracked correctly |
| Outbound connect always uses IPv4 socket | Dispatch on `address.is_ipv6()` to `TcpSocket::new_v6()` or `new_v4()` | Phase 22 | Outbound IPv6 BGP sessions work |

**Note maintained:** TCP-MD5 is v1.x IPv4-only. IPv6 authentication is TCP-AO (RFC 5925), deferred to v2.2. This is an explicit out-of-scope item in REQUIREMENTS.md.

---

## Open Questions

1. **eBGP Next-Hop Rewriting for IPv6 Outbound**
   - What we know: IPv4 eBGP rewriting uses `local_address` as the NEXT_HOP (PathAttribute::NextHop). IPv6 eBGP next-hop goes into `MpReachNlri.next_hop_global`. Phase 20 introduced `SetAction::NextHopV6` but the outbound pipeline (`populate_adj_rib_out_v6`) uses the stored next-hop from the received route.
   - What's unclear: Does the outbound populate function need to override next_hop_global with local_address for eBGP? If a route was learned from peer A with next_hop=A's_address, and we're advertising to peer B, does the next-hop get rewritten to our local IPv6 address?
   - Recommendation: For eBGP outbound, follow RFC 4760 §5: the Next Hop in MP_REACH_NLRI SHOULD be set to the router's own address on the link. Examine `populate_adj_rib_out_v6` in the RIB to determine if next-hop rewriting is already done or needs to be added. This may require a small FIB sync check in the labs test.

2. **IPv6 Address Assignment for New Containerlab Nodes**
   - What we know: Containerlab assigns addresses via `exec` block. New nodes need a /64 or /30-equivalent link prefix.
   - What's unclear: Whether the new IPv6 nodes should reuse existing eth interfaces (add IPv6 to existing frr/bird nodes) or be new dedicated nodes.
   - Recommendation: New dedicated nodes (`frr-v6`, `bird-v6`) with their own eth interfaces. Avoids disrupting existing IPv4 tests. Address block: `2001:db8:1::/64` for frr-v6 link, `2001:db8:2::/64` for bird-v6 link. Using `2001:db8::/32` (RFC 3849 documentation prefix) keeps it test-realistic.

3. **Containerlab IPv6 Prefix for FIB Verification**
   - What we know: XPORT-03 requires `ip -6 route show on the router node confirms FIB installation`.
   - What's unclear: The FIB installation path for IPv6 (Phase 21) installs routes via rtnetlink. This should already work if Phase 21 is complete.
   - Recommendation: Use a distinct /48 customer prefix per peer (e.g., `2001:db8:100::/48` for frr-v6, `2001:db8:200::/48` for bird-v6) to make FIB verification unambiguous.

---

## Validation Architecture

### Test Framework

| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` / `#[tokio::test]` + bash integration tests |
| Config file | None — inline `cargo test` |
| Quick run command | `cargo test --lib -- peer_manager transport config 2>&1 | head -50` |
| Full suite command | `cargo test 2>&1 | tail -20` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| XPORT-01 | BGP session establishes over IPv6 TCP | unit | `cargo test --lib -- ipv6` | ❌ Wave 0 |
| XPORT-01 | PeerConfig.address accepts IpAddr (IPv4 backward compat) | unit | `cargo test --lib -- config` | Partial (existing IPv4 tests pass) |
| XPORT-02 | IPv6 listener binds with IPV6_V6ONLY=true | unit (compile+ignore) | `cargo test --lib -- v6_listener` | ❌ Wave 0 |
| XPORT-03 | FRR IPv6 route exchange in Containerlab | integration | `sudo bash labs/run-tests-ipv6.sh` | ❌ Wave 0 |
| XPORT-04 | BIRD IPv6 route exchange in Containerlab | integration | `sudo bash labs/run-tests-ipv6.sh` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib 2>&1 | tail -5`
- **Per wave merge:** `cargo test 2>&1 | tail -10`
- **Phase gate:** Full suite green + `sudo bash labs/run-tests-ipv6.sh` all PASS before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/peer_manager.rs` — add `test_ipv6_peer_config_accepted` (IpAddr::V6 deserialization) and `test_dual_listener_ipv6_only` (IPV6_V6ONLY binding, `#[ignore]`)
- [ ] `labs/run-tests-ipv6.sh` — integration test script for XPORT-03 and XPORT-04
- [ ] `labs/topology-ipv6.clab.yml` — topology with frr-v6 and bird-v6 nodes
- [ ] `labs/frr-v6/frr.conf` — FRR IPv6 peer config
- [ ] `labs/bird-v6/bird.conf` (or extend `labs/bird/bird.conf`) — BIRD IPv6 channel config
- [ ] `labs/openrouter-ipv6.toml` — router config with IPv6 peer entries

---

## Sources

### Primary (HIGH confidence)
- `socket2 0.6.3` local source `/home/anh/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/socket2-0.6.3/src/socket.rs:2058` — `set_only_v6` confirmed
- `socket2 0.6.3` local source `src/lib.rs:39` — `set_only_v6(true)` example in official crate docs
- `src/peer_manager.rs`, `src/config/types.rs`, `src/session.rs`, `src/tcp_md5.rs` — direct code inspection
- `labs/topology.clab.yml`, `labs/frr/frr.conf`, `labs/bird/bird.conf`, `labs/run-tests.sh` — direct code inspection
- `.planning/STATE.md` — Phase 22 documented concerns, accumulated decisions

### Secondary (MEDIUM confidence)
- [FRR BGP docs](https://docs.frrouting.org/en/latest/bgp.html) — `address-family ipv6 unicast`, `neighbor activate`
- [socket2 docs.rs](https://docs.rs/socket2/latest/socket2/struct.Socket.html) — `set_only_v6` method signature
- [tokio TcpSocket docs](https://docs.rs/tokio/latest/tokio/net/struct.TcpSocket.html) — `new_v6()` method confirmed

### Tertiary (LOW confidence)
- [BIRD2 dn42 wiki](https://wiki.dn42.us/howto/Bird2) — `ipv6 { ... }` channel syntax (consistent with other BIRD2 sources)
- [BGP Labs IPv6 FRR guide](https://bgplabs.net/basic/4-ipv6/) — `no bgp default ipv4-unicast` pattern

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — socket2 0.6.3 source confirmed locally; tokio API stable
- Architecture: HIGH — dual-listener with IPV6_V6ONLY is the standard Linux approach; session key migration is mechanical
- Pitfalls: HIGH — IPV6_V6ONLY EADDRINUSE and TCP-MD5 guard are based on actual code inspection
- FRR/BIRD configs: MEDIUM — based on documentation + known FRR behavior; will be confirmed in lab

**Research date:** 2026-03-22
**Valid until:** 2026-04-22 (stable libraries; FRR/BIRD config syntax changes rarely)
