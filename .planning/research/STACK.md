# Stack Research

**Domain:** BGP Security & Path Diversity — RPKI ROV, Add-Path, BGP Roles/OTC, GTSM, Shutdown Communication additions to existing Rust BGP router
**Researched:** 2026-03-23
**Confidence:** HIGH

---

## Context: What Already Exists

Do not re-add or version-bump anything listed here. These are locked in `Cargo.toml`.

| Existing Crate | Version | Current Use |
|---------------|---------|-------------|
| `tokio` | 1 | Async runtime, `TcpListener`, `TcpStream`, timers, `UdpSocket` |
| `socket2` | 0.6 | TCP-MD5, raw socket control, TTL setting |
| `libc` | 0.2 | setsockopt FFI (TCP-MD5 keys, BFD TTL) |
| `bytes` / `nom` | 1 / 7 | BGP wire codec |
| `serde` / `toml` | 1 / 0.8 | Config serialization |
| `tonic` / `prost` | 0.14 | gRPC management interface |
| `thiserror` / `anyhow` | 2 / 1 | Error types |
| `ipnetwork` | 0.20 | Prefix types (`IpNetwork`, `Ipv4Network`, `Ipv6Network`) |
| `rtnetlink` / `netlink-packet-route` | 0.20 / 0.28 | FIB sync |
| `reedline` | 0.46 | Interactive CLI |
| `similar` | 2 | Config diff |
| `tracing` / `tracing-subscriber` | 0.1 / 0.3 | Structured logging |
| `mockall` | 0.12 | Test mocking (dev-dep) |

---

## New Dependencies Required

One new crate is needed for v2.3. All other features are implemented using crates already in
`Cargo.toml`. Details follow in each feature section.

---

## Recommended Stack

### Core Technologies (NEW)

| Technology | Version | Purpose | Why Recommended |
|------------|---------|---------|-----------------|
| `rpki` | 0.19.2 | RTR client for receiving Validated ROA Payloads (VRPs) from RPKI validators | NLnet Labs' authoritative Rust RPKI library — they maintain Routinator (the dominant RPKI validator). The `rtr` feature provides a `Client<Sock, Target>` struct built on tokio that connects to any RTR server (Routinator, StayrTR, OctoRPKI). Generic over transport (`AsyncRead + AsyncWrite + Unpin`) and data consumer (`PayloadTarget` trait). Implements RTR protocol versions 0 and 1 (RFC 8210). Latest release 2026-01-29. No other maintained Rust RTR client crate exists. |

### GTSM (RFC 5082) — No New Crate

`socket2` 0.6 (already installed) provides `set_ttl_v4(255)` for setting outbound TTL. For inbound
TTL filtering (`IP_MINTTL = 21` on Linux), `socket2` does not expose this option. However, `libc`
0.2 (already installed) provides `libc::IP_MINTTL` and `libc::setsockopt` for the raw syscall.
The same FFI pattern used for TCP-MD5 in `tcp_md5.rs` applies directly.

**No new crate needed — use existing `socket2` + `libc`.**

### Add-Path (RFC 7911) — No New Crate

RFC 7911 adds a 4-byte Path Identifier field prepended to each NLRI in IPv4 UPDATE messages, and
uses `MP_REACH_NLRI`/`MP_UNREACH_NLRI` path ID encoding for IPv6. This is a pure wire format
change handled entirely in the existing BGP codec (`bytes`/`nom`). The capability negotiation is
a new capability code (69) in the existing OPEN capability framework. No external crate needed.

**No new crate needed — extend existing `bgp/wire.rs` codec.**

### BGP Roles / OTC (RFC 9234) — No New Crate

RFC 9234 defines a new capability (code 9) for OPEN negotiation and a new optional-transitive
path attribute (type code 35, 4-byte ASN payload). Both fit directly into the existing capability
negotiation and attribute pipeline. OTC attribute parsing follows the same pattern as any
optional-transitive attribute already handled in `bgp/attributes.rs`.

**No new crate needed — extend existing capability and attribute pipeline.**

### Shutdown Communication (RFC 8203) — No New Crate

RFC 8203 extends the `NOTIFICATION` `Cease` subcode to carry a UTF-8 reason string (max 128
bytes) in the Data field. The existing NOTIFICATION encode/decode in `bgp/wire.rs` is extended
with a `shutdown_reason: Option<String>` field. The length prefix is a single byte; the UTF-8
validation uses Rust's built-in `str::from_utf8()`.

**No new crate needed — extend existing NOTIFICATION codec.**

---

### Supporting Libraries (existing crates, new usage)

| Library | Version | New Usage | Notes |
|---------|---------|-----------|-------|
| `rpki` | 0.19.2 (NEW) | RTR client: connect to Routinator/validator, receive VRP stream | Enable `rtr` feature only. `Payload::Origin(RouteOrigin)` carries `MaxLenPrefix` and `Asn`. Implement `PayloadTarget` + `PayloadUpdate` traits to feed an in-memory VRP table. |
| `tokio` | 1 (installed) | Spawn `RpkiManager` actor as a `tokio::task`; reconnect loop with exponential backoff | RTR client `run()` is `async`. Reconnect on `Err` from `run()` using `tokio::time::sleep` with backoff. |
| `socket2` | 0.6 (installed) | GTSM: set outbound TTL=255 on eBGP TCP socket via `set_ttl_v4(255)` / `set_unicast_hops_v6(255)` | Already used for TCP-MD5. Per-peer option: only set TTL=255 when `gtsm: true` in peer config. |
| `libc` | 0.2 (installed) | GTSM: set `IP_MINTTL=254` (discard packets with TTL < 254) on TCP listener socket via `setsockopt(fd, IPPROTO_IP, IP_MINTTL, &254, ...)` | `IP_MINTTL = 21` on Linux (confirmed in `/usr/include/linux/in.h`). RFC 5082 §3 requires accepting TTL ≥ 255 − (allowed-hops − 1) = 254 for single-hop. IPv6 equivalent: `IPV6_MINHOPCOUNT`. BIRD and FRR both use raw setsockopt for this — no abstraction crate exists or is needed. |
| `ipnetwork` | 0.20 (installed) | VRP table lookup: given a BGP prefix, find best-matching ROA entry for ROV | `IpNetwork` prefix matching already used in the RIB. VRP table can be a `Vec<RouteOrigin>` with a simple `contains()` check, or an `iptrie` (already installed) for longest-match performance. |
| `iptrie` | 0.11 (installed) | VRP lookup trie for O(log n) prefix matching across full ROA table (>1M entries in production) | Already used for the FIB. At full internet scale (~500K IPv4 ROAs, ~100K IPv6 ROAs), linear scan is too slow for the BGP decision process hot path. |

---

### Development Tools (no changes)

| Tool | Purpose | Notes |
|------|---------|-------|
| Routinator (Docker) | Local RTR server for integration tests | NLnet Labs Docker image: `nlnetlabs/routinator`. Default RTR port: 3323. Config: `rpki cache 127.0.0.1 3323` in FRR's `bgpd.conf`. Start with `--mode server --rtr 127.0.0.1:3323`. |
| FRR (Containerlab) | Interop peer for Add-Path, BGP Roles, GTSM | FRR supports Add-Path (`neighbor X addpath-tx-all-paths`), BGP Roles (`neighbor X role provider`), GTSM (`neighbor X ttl-security hops 1`), and RFC 8203 Shutdown Communication. All five v2.3 features have FRR counterparts for interop testing. |
| BIRD 2.x (Containerlab) | Second interop peer for stricter RFC validation | BIRD supports GTSM (`ttl security` in peer config). Add-Path and BGP Roles support varies by version — use FRR as primary interop target for those features. |

---

## Integration Points with Existing Code

### 1. RPKI RTR Client (`src/rpki/`) — NEW MODULE

The `rpki::rtr::client::Client<Sock, Target>` struct is the integration point. It requires:

```rust
// Transport: any tokio AsyncRead + AsyncWrite + Unpin
let stream = tokio::net::TcpStream::connect(addr).await?;

// Target: implement PayloadTarget + PayloadUpdate
struct VrpTable { /* HashMap<IpNetwork, Vec<RouteOrigin>> or iptrie */ }
impl PayloadTarget for VrpTable { type Update = VrpUpdate; }
impl PayloadUpdate for VrpUpdate { fn apply(self, target: &mut VrpTable) -> Result<(), PayloadError> }

// Run the client
let mut client = Client::new(stream, vrp_table, None /* initial state */);
client.run().await?; // returns Err on disconnect; caller reconnects
```

The `RpkiManager` actor owns the `VrpTable` behind an `Arc<RwLock<>>` shared with the
`DecisionProcess`. On VRP table update, the decision process re-evaluates ROV status for all
routes. The `Payload::Origin(RouteOrigin)` variant carries `MaxLenPrefix` (prefix + max_length)
and `Asn` — exactly what ROV needs.

ROV outcome per route: **Valid** (covering ROA with matching ASN), **Invalid** (covering ROA with
different ASN), **NotFound** (no covering ROA). RFC 6811 §5 specifies the decision process
preference: Valid > NotFound > Invalid (invalid routes should be dropped by default).

### 2. GTSM (`src/bgp/session.rs`, `src/bgp/listener.rs`) — EXTEND EXISTING

Two setsockopt calls per GTSM-enabled peer:

```rust
// Outbound: set TTL=255 on the connecting socket (IPv4)
let socket = socket2::Socket::new(Domain::IPV4, Type::STREAM, None)?;
if peer_config.gtsm {
    socket.set_ttl_v4(255)?;  // IP_TTL — socket2 method, already used for BFD
}
// Connect, then hand to tokio...

// Inbound: set IP_MINTTL=254 so kernel drops packets with TTL < 254
// (must set on the accepted socket, not the listener)
if peer_config.gtsm {
    let fd = accepted_stream.as_raw_fd();
    let minttl: libc::c_int = 254;
    unsafe {
        libc::setsockopt(
            fd, libc::IPPROTO_IP, libc::IP_MINTTL,
            &minttl as *const _ as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        );
    }
}
```

IPv6 equivalent uses `libc::IPV6_MINHOPCOUNT` (same constant value pattern, different level
`libc::IPPROTO_IPV6`).

### 3. Add-Path (`src/bgp/wire.rs`, `src/bgp/capabilities.rs`) — EXTEND EXISTING

- Capability code 69 (`ADD_PATH`) in OPEN: carries AFI/SAFI + send/receive flags per address family
- NLRI encoding when negotiated: prepend 4-byte `path_id: u32` before each prefix
- RIB change: `Adj-RIB-Out` entries need a `path_id` field; path IDs are locally assigned per peer

No changes to `bytes`/`nom` versions — just new parsing branches in the existing codec.

### 4. BGP Roles/OTC (`src/bgp/capabilities.rs`, `src/bgp/attributes.rs`) — EXTEND EXISTING

- Capability code 9 (`BGP_ROLE`) in OPEN: 1-byte role value (Provider=0, RS=1, RSClient=2,
  Customer=3, Peer=4)
- Attribute type 35 (`OTC`): optional-transitive, 4-byte ASN payload
- Decision process: routes with OTC attribute from a provider should not be re-advertised to
  other providers or peers (route leak prevention)

### 5. Shutdown Communication (`src/bgp/wire.rs`) — EXTEND EXISTING

```rust
// NOTIFICATION Cease message with optional UTF-8 reason
pub struct Notification {
    pub error_code: u8,
    pub error_subcode: u8,
    pub shutdown_reason: Option<String>, // RFC 8203: max 128 UTF-8 bytes
}
// Encode: data = [len_byte][utf8_bytes] when shutdown_reason is Some
// Decode: strip len_byte, validate UTF-8, truncate to 128 bytes per RFC
```

### 6. `Cargo.toml` changes

```toml
# Add to [dependencies]
rpki = { version = "0.19.2", default-features = false, features = ["rtr"] }
```

No version bumps to existing crates. No new dev-dependencies.

---

## What NOT to Add

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| `rpki` with `repository` / `rrdp` / `softkeys` features | These pull in OpenSSL, large X.509 cert processing, and HTTPS client stacks — none of which are needed for an RTR *client*. The full `rpki` crate with all features is ~80MB of transitive deps. The `rtr`-only build is lean. | `rpki = { version = "0.19.2", default-features = false, features = ["rtr"] }` |
| `routinator` as a library crate | Routinator is an application binary, not a library API. It embeds the RTR server, RPKI relying party processing, HTTPS UI, and more. Using it as a dep would pull in the full validator stack. | `rpki` crate with `rtr` feature only |
| `rpki-rtr` (the old standalone crate) | The functionality was merged into the `rpki` crate. `rpki-rtr` is now a thin re-export wrapper. Use the canonical source. | `rpki` crate `rtr` feature |
| A separate ROV lookup crate | ROV is three lines: find covering prefixes, check ASN, return Valid/Invalid/NotFound. No crate is justified. | Implement 30-line `fn rov_check(prefix, asn, vrp_table) -> RovResult` in `src/rpki/rov.rs` |
| `nix` crate for GTSM setsockopt | `nix` adds ~300KB of compiled size for socket option abstractions. The project already has `libc` for raw FFI (used in TCP-MD5). The GTSM setsockopt is 6 lines of unsafe code following the exact pattern already in the codebase. | `libc` 0.2 (already installed) + 6-line unsafe block |
| BGPsec / ASPA from the `rpki` crate | The `rpki` crate's RTR client also receives `RouterKey` (BGPsec) and `Aspa` payloads (RFC 8205, RFC 9582). These are out of scope for v2.3. Filter them at the `PayloadUpdate::apply()` boundary — only process `Payload::Origin` variants. | Ignore non-Origin RTR payloads in `VrpUpdate::apply()` |

---

## Alternatives Considered

| Recommended | Alternative | When to Use Alternative |
|-------------|-------------|------------------------|
| `rpki` 0.19.2 with `rtr` feature | Implement RTR wire protocol from scratch using `nom` | Only if you needed to avoid the dependency entirely. RTR has a non-trivial state machine (serial numbers, session reset, incremental vs full updates, version negotiation). The `rpki` crate handles all of this correctly. The from-scratch path is ~800 lines of state machine code with subtle edge cases. The `rpki` crate is the reference Rust RTR implementation — use it. |
| `libc::IP_MINTTL` via raw setsockopt | `nix` crate's `SockOpt` abstraction | Use `nix` only if the project needs more than 2-3 raw socket options and the `unsafe` ceremony becomes repetitive. For a single GTSM call, the overhead of the `nix` dep is not justified. |
| `iptrie` for VRP lookup (already installed) | `std::collections::HashMap` or `BTreeMap` | Use `HashMap`/`BTreeMap` only for the initial implementation or if the VRP table stays small (< 50K entries). For production-scale (500K+ IPv4 ROAs), `iptrie` longest-prefix-match is required. Since `iptrie` is already installed for the FIB, use it for the VRP table too. |

---

## Version Compatibility

| Package | Compatible With | Notes |
|---------|-----------------|-------|
| `rpki` 0.19.2 | `tokio` ^1.0 | RTR client uses `tokio::io::{AsyncRead, AsyncWrite}` — compatible with `tokio` 1.x already in the project |
| `rpki` 0.19.2 | `serde` 1 (optional) | `serde-support` feature not needed for RTR client usage |
| `libc::IP_MINTTL` | Linux kernel ≥ 2.6.34 | `IP_MINTTL` was added in Linux 2.6.34 (2010). Ubuntu 22.04+ / Containerlab hosts are Linux 5.x+. No compatibility concern. |
| `socket2::set_ttl_v4(255)` | `socket2` 0.6 (installed) | Already used for BFD TTL=255. No change. |

---

## Sources

- [rpki 0.19.2 docs.rs — rtr module](https://docs.rs/rpki/0.19.2/rpki/rtr/index.html) — Client struct, PayloadTarget/PayloadUpdate traits confirmed (HIGH confidence)
- [rpki 0.19.2 docs.rs — rtr client module](https://docs.rs/rpki/0.19.2/rpki/rtr/client/struct.Client.html) — `new()`, `run()`, type parameters, trait bounds confirmed (HIGH confidence)
- [rpki-rs Changelog](https://github.com/NLnetLabs/rpki-rs/blob/main/Changelog.md) — Version 0.19.2 released 2026-01-29 confirmed (HIGH confidence)
- [rpki-rs/src/rtr/payload.rs](https://github.com/NLnetLabs/rpki-rs/blob/main/src/rtr/payload.rs) — `RouteOrigin` fields (`MaxLenPrefix`, `Asn`) confirmed (HIGH confidence)
- [socket2 docs.rs — Socket struct](https://docs.rs/socket2/latest/socket2/struct.Socket.html) — `set_ttl_v4()`, `set_unicast_hops_v6()` present; `IP_MINTTL` absent (HIGH confidence)
- Linux headers `/usr/include/linux/in.h` — `IP_MINTTL = 21` confirmed on this host (HIGH confidence)
- [RFC 5082](https://datatracker.ietf.org/doc/html/rfc5082) — GTSM: TTL=255 outbound, accept TTL ≥ 254 inbound for single-hop (HIGH confidence — primary spec)
- [RFC 7911](https://www.rfc-editor.org/rfc/rfc7911.html) — Add-Path: capability code 69, 4-byte path ID prepended to NLRI (HIGH confidence — primary spec)
- [RFC 9234](https://datatracker.ietf.org/doc/html/rfc9234) — BGP Roles: capability code 9, OTC attribute type 35 (HIGH confidence — primary spec)
- [RFC 8203](https://www.rfc-editor.org/rfc/rfc8203.html) — Shutdown Communication: 1-byte len + UTF-8 in Cease NOTIFICATION Data (HIGH confidence — primary spec)
- [RFC 6811](https://datatracker.ietf.org/doc/html/rfc6811) — ROV: Valid/Invalid/NotFound states, decision process preference (HIGH confidence — primary spec)
- [Routinator RTR Service docs](https://routinator.docs.nlnetlabs.nl/en/stable/rtr-service.html) — Default port 3323, RTR v1 (RFC 8210) support confirmed (HIGH confidence)
- [BIRD GTSM discussion](https://bird-users.network.narkive.com/DRXpkPiA/gtsm-ttl-security-rfc-5082-support) — BIRD uses `IP_MINTTL` via `setsockopt(s->fd, IPPROTO_IP, IP_MINTTL, &ttl, ...)` (MEDIUM confidence — mailing list)
- [FRR BGP docs — GTSM](https://docs.frrouting.org/en/latest/bgp.html) — `neighbor X ttl-security hops 1` config pattern (HIGH confidence)

---

*Stack research for: v2.3 BGP Security & Path Diversity additions to OpenRouter*
*Researched: 2026-03-23*
