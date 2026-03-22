# Stack Research

**Domain:** IPv6 Unicast MP-BGP (RFC 4760) — additions to existing Rust BGP router
**Researched:** 2026-03-22
**Confidence:** HIGH

---

## Context: What Already Exists

The codebase ships at 13,530 LOC Rust with these crates already in `Cargo.toml`. Do not re-add or
version-bump anything listed here unless the integration section explicitly calls it out.

| Existing Crate | Version | Current Use |
|---------------|---------|-------------|
| `ipnetwork` | 0.20 | `Ipv4Network` throughout RIB, FIB, codec, config |
| `rtnetlink` | 0.20 | IPv4-only `RouteMessageBuilder<Ipv4Addr>` in `fib/netlink.rs` |
| `netlink-packet-route` | 0.28 | Route protocol constants (`RouteProtocol::Bgp`) |
| `iptrie` | 0.11 | Imported but no call sites in `src/` — available if needed |
| `socket2` | 0.6 | TCP-MD5 listener/connect; `Domain::IPV4` sockets only |
| `libc` | 0.2 | TCP-MD5 `setsockopt` FFI in `tcp_md5.rs` |
| `tokio` | 1 | Async runtime, `TcpListener`, `TcpStream` |
| `bytes` / `nom` | 1 / 7 | BGP wire codec |
| `bitflags` / `thiserror` / `anyhow` | latest | Error types, flags |
| `serde` / `toml` | 1 / 0.8 | Config deserialization |
| `tonic` / `prost` | 0.14 | gRPC management |
| `mockall` | 0.12 | Test mocking (dev-dep) |

---

## New Dependencies Required

**Answer: Zero new crates needed.** Every library required for IPv6 MP-BGP is already present in
`Cargo.toml`. The work is entirely in extending existing code to handle `Ipv6Addr` and `Ipv6Network`
types that the existing crates already expose.

---

## Recommended Stack

### Core Technologies

| Technology | Version | Purpose | Why Recommended |
|------------|---------|---------|-----------------|
| `ipnetwork::Ipv6Network` | 0.20 (installed) | IPv6 prefix representation in RIB/FIB/codec | Same crate as `Ipv4Network`; `Ipv6Network` struct with full `network()`, `prefix()`, `ip()` API already exists at 0.20. `IpNetwork` enum wraps both families. No crate change needed. |
| `rtnetlink::RouteMessageBuilder<Ipv6Addr>` | 0.20 (installed) | IPv6 route install/delete via Linux netlink | The generic `RouteMessageBuilder<T>` has a concrete `impl RouteMessageBuilder<Ipv6Addr>` that sets `AddressFamily::Inet6` automatically. API mirrors the IPv4 path: `destination_prefix(addr, len)` + `gateway(addr)`. Source confirmed in `docs.rs/rtnetlink/latest/src/rtnetlink/route/builder.rs.html`. |
| `std::net::Ipv6Addr` | stdlib | IPv6 address type for next-hops and peer addresses | No crate needed. Use `IpAddr::V6(Ipv6Addr)` for enum dispatch across address families in unified code paths. |

### Supporting Libraries (already installed, new usage)

| Library | Version | New Usage | When to Use |
|---------|---------|---------|-------------|
| `ipnetwork::IpNetwork` | 0.20 | Enum over `Ipv4Network` / `Ipv6Network` | Use in the generalised `Route` struct and `FibSink` trait when a single type needs to represent both address families. |
| `iptrie::Ipv6RTrieMap` | 0.11 | Per-AFI IPv6 prefix trie | Available if a trie-backed Loc-RIB is introduced for IPv6 (not required for v2.1 MVP — `HashMap` is sufficient). The crate has `Ipv6Prefix`, `Ipv6RTrieMap`, `Ipv6LCTrieMap` confirmed at 0.11. |
| `socket2::Domain::IPV6` | 0.6 | IPv6-capable TCP sockets for BGP peering | Use when `PeerConfig.address` is an `Ipv6Addr`. Create socket with `Domain::IPV6` instead of `Domain::IPV4`. The `socket2` 0.6 API is identical for both domains. |

### Development Tools

| Tool | Purpose | Notes |
|------|---------|-------|
| Containerlab + FRR | IPv6 BGP peer for integration tests | FRR natively supports `address-family ipv6 unicast`. Add `ip -6 addr add` and `ipv6 address` to existing topology nodes. |
| BIRD 2.13 | Second IPv6 peer for RFC compliance validation | Already in topology (`ghcr.io/srl-labs/bird:2.13`). Configure with `channel ipv6 { import all; export all; }`. |

---

## Integration Points with Existing Code

### 1. `bgp/attributes.rs` — Add MP_REACH_NLRI and MP_UNREACH_NLRI variants

RFC 4760 introduces two new optional-non-transitive path attributes:
- Type 14: `MP_REACH_NLRI` — carries IPv6 next-hop + NLRI prefixes
- Type 15: `MP_UNREACH_NLRI` — carries withdrawn IPv6 prefixes

Add to the `PathAttribute` enum:

```rust
MpReachNlri {
    afi: u16,
    safi: u8,
    next_hop: Vec<u8>,   // variable-length: 16 bytes global + optional 16 bytes link-local
    nlri: Vec<Ipv6Network>,
},
MpUnreachNlri {
    afi: u16,
    safi: u8,
    withdrawn: Vec<Ipv6Network>,
},
```

Also add type constants to the existing `attr_type` module:

```rust
pub const MP_REACH_NLRI: u8   = 14;
pub const MP_UNREACH_NLRI: u8 = 15;
```

### 2. `bgp/update.rs` — Parse MP_REACH_NLRI / MP_UNREACH_NLRI

The existing `parse_update()` function dispatches on attribute type codes. Add cases for types 14
and 15. IPv6 NLRI wire encoding is structurally identical to IPv4 (1-byte prefix length, minimal
address bytes) but uses 16-byte addresses and up to 128-bit prefix lengths.

The existing `parse_nlri_list()` is IPv4-specific (validates `prefix_len <= 32`, reads 4-byte
addresses). Add a separate `parse_nlri_list_v6()` that validates `prefix_len <= 128` and reads
into `[u8; 16]` before constructing `Ipv6Network`.

`ParsedUpdate` currently holds `Vec<Ipv4Network>` for `withdrawn` and `nlri`. These fields need
to become address-family-aware. The cleanest approach is adding parallel fields:

```rust
pub struct ParsedUpdate {
    pub withdrawn: Vec<Ipv4Network>,           // legacy IPv4 withdrawn (RFC 4271)
    pub attributes: Vec<PathAttribute>,
    pub nlri: Vec<Ipv4Network>,                // legacy IPv4 NLRI (RFC 4271)
    // MP-BGP extensions extracted from attributes:
    pub mp_reach: Option<MpReachDecoded>,      // decoded from MP_REACH_NLRI attr
    pub mp_unreach: Option<MpUnreachDecoded>,  // decoded from MP_UNREACH_NLRI attr
}
```

This avoids touching the working IPv4 parse path — IPv4 routes continue to arrive via the legacy
WITHDRAWN/NLRI fields; IPv6 routes arrive via the MP attributes.

### 3. `rib/types.rs` — Generalise Route prefix field

`Route.prefix` is currently `Ipv4Network`. For per-AFI/SAFI RIBs the simplest approach is to
change the prefix to `ipnetwork::IpNetwork` (the enum wrapping both) and leave all other fields
unchanged. The helper methods `next_hop()`, `local_pref()`, `med()`, `neighboring_as()` all
operate on path attributes and remain valid for both families.

`RouteSource::Ibgp` carries `peer_addr: Ipv4Addr` for iBGP loop prevention. This must become
`IpAddr` to support IPv6 iBGP peers.

### 4. `rib/adj_rib_in.rs` (and adj_rib_out, loc_rib) — Per-AFI tables

Current inner key: `HashMap<(Ipv4Addr, u8), Route>`.

For IPv6 this key needs 16 bytes. Two options:

**Option A (recommended for v2.1):** Introduce parallel `AdjRibInV6` with
`HashMap<SocketAddr, HashMap<([u8; 16], u8), Route>>`. Keeps IPv4 RIB code untouched. Separate
types are explicit and prevent accidental cross-family lookups.

**Option B:** Replace `(Ipv4Addr, u8)` with `(IpAddr, u8)` in the existing table. Simpler in
terms of code volume but requires touching all existing IPv4 paths.

Use Option A for v2.1. The IPv4 RIB has extensive test coverage; keeping it isolated reduces risk.

### 5. `fib/mod.rs` and `fib/netlink.rs` — IPv6 FIB sink

`FibSink` trait currently takes `Ipv4Network` + `Ipv4Addr`. Generalise:

```rust
pub trait FibSink: Send + 'static {
    async fn add_route(&mut self, prefix: IpNetwork, gateway: IpAddr) -> anyhow::Result<()>;
    async fn del_route(&mut self, prefix: IpNetwork, gateway: IpAddr) -> anyhow::Result<()>;
}
```

In `NetlinkFib`, dispatch on the `IpNetwork` variant:

```rust
match (prefix, gateway) {
    (IpNetwork::V4(net), IpAddr::V4(gw)) => {
        RouteMessageBuilder::<Ipv4Addr>::new()
            .destination_prefix(net.ip(), net.prefix())
            .gateway(gw)
            .protocol(RouteProtocol::Bgp)
            .build()
    }
    (IpNetwork::V6(net), IpAddr::V6(gw)) => {
        RouteMessageBuilder::<Ipv6Addr>::new()
            .destination_prefix(net.ip(), net.prefix())
            .gateway(gw)
            .protocol(RouteProtocol::Bgp)
            .build()
    }
    _ => return Err(anyhow::anyhow!("address family mismatch")),
}
```

Both builders have identical method names — the dispatch is clean and `rtnetlink` 0.20 handles
the `AddressFamily::Inet6` header automatically for the IPv6 case.

The `mockall`-based `MockFibSink` in tests will need updating for the new signature — this is a
find-and-replace mechanical change, not a logic change.

### 6. `bgp/capabilities.rs` — Advertise IPv6 Unicast capability

The `Capability::MultiprotocolExtensions { afi, safi }` variant already exists and is parsed/
encoded correctly as a 4-byte TLV. The session setup code just needs to include `{ afi: 2, safi: 1 }`
(AFI=IPv6, SAFI=Unicast) in the OPEN message when a peer is configured for IPv6 family.

No changes to capability parsing are needed — it is already AFI/SAFI-agnostic by design. This
is one of the best-structured parts of the codebase for MP-BGP extension.

### 7. `config/types.rs` — IPv6 peer configuration

`PeerConfig.address` is currently `Ipv4Addr`. Change to `IpAddr` to support IPv6 peers. This
ripples through:

- `peer_manager.rs`: socket dispatch logic (IPv4 vs IPv6)
- `peer_manager.rs`: TCP listener (see §8 below)
- `session.rs`: NEXT_HOP derivation for eBGP (currently returns `local_address: Ipv4Addr`)
- `router.rs`: peer socket address construction

The `tcp_md5.rs` module explicitly guards against IPv6 peers with an error return. For v2.1,
IPv6 peers will NOT use TCP-MD5 (TCP-MD5 with IPv6 requires filling `sockaddr_in6` in
`TcpMd5Sig.tcpm_addr` — additive work, deferred). The auth dispatch logic in `peer_manager.rs`
should short-circuit TCP-MD5 for IPv6 peer addresses and use the plain `TcpStream::connect()`
path instead.

`PrefixListEntry.prefix` is `Ipv4Network`. Prefix-list filtering for IPv6 prefixes requires
either a new `Ipv6Network` field or changing to `IpNetwork`. For v2.1, add a separate
`ipv6_prefix` field or a new `PrefixListEntryV6` — do not change the IPv4 field (backward
compat for existing TOML configs).

### 8. `peer_manager.rs` — IPv6 listener

The listener currently binds `"0.0.0.0:179"` (IPv4 wildcard only). Two approaches:

**Recommended for v2.1:** Bind a second listener on `"[::]:179"` with `IPV6_V6ONLY=true` (explicit
IPv6-only socket, separate from the IPv4 socket). This is the safest approach given the TCP-MD5
listener path uses `Domain::IPV4` explicitly and cannot be trivially converted to dual-stack.

The listener accept loop in `peer_manager.rs` uses a single `tokio::select!` on `listener.accept()`.
Extend to `select!` on two listeners simultaneously — one IPv4, one IPv6. Accepted connections
are handled identically after the accept point.

---

## What NOT to Add

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| New trie crate (`ipnet-trie`, `prefix-trie`) | `iptrie` 0.11 already has `Ipv6RTrieMap` with confirmed IPv6 prefix support; adding another crate is redundant | `iptrie::Ipv6RTrieMap` if a trie is needed (HashMap is sufficient for MVP) |
| `ip_network` crate | Separate crate from `ipnetwork`; introduces duplicate types with different API | `ipnetwork::IpNetwork` enum (already in `Cargo.toml`) |
| Upgrading `rtnetlink` or `netlink-packet-route` | 0.20/0.28 already support IPv6 routes via `RouteMessageBuilder<Ipv6Addr>`; upgrading risks breaking the working IPv4 FIB | Stay on 0.20 — it works |
| New BGP parsing crate (`bgpkit-parser`, etc.) | MP-BGP attribute parsing is ~100 lines of hand-written code that matches the project's exact error handling model; a dependency would own the security surface of BGP parsing | Extend existing `parse_update()` function |
| `ipv6` feature flags on existing crates | `ipnetwork` and `rtnetlink` do not gate IPv6 behind Cargo features — it is always present in 0.20 | No feature flags needed |
| Dual-stack `[::]` listener replacing the existing IPv4 listener | Conflicts with the TCP-MD5 path which uses `Domain::IPV4` socket; dual-stack complicates per-peer auth dispatch | Two separate listeners (IPv4 `0.0.0.0:179`, IPv6 `[::]:179`) |

---

## Alternatives Considered

| Recommended | Alternative | When to Use Alternative |
|-------------|-------------|------------------------|
| `ipnetwork::IpNetwork` enum for dual-stack `Route.prefix` | Separate `RouteV4` / `RouteV6` structs | If the RIB grows to need radically different per-AFI fields (e.g., MPLS labels in a future milestone). Not the case for v2.1 unicast. |
| Parallel `AdjRibInV6` type (Option A) | Change inner key to `(IpAddr, u8)` (Option B) | Option B is simpler when IPv4 test coverage is less dense. Given 364 tests, Option A preserves existing coverage without risk. |
| Two TCP listeners (IPv4 + IPv6) | Dual-stack single listener on `[::]` with `IPV6_V6ONLY=false` | Dual-stack would be simpler if TCP-MD5 did not exist. Since MD5 requires `Domain::IPV4`, keep them separate. |
| Generalise `FibSink` to `IpNetwork` + `IpAddr` | New `FibSinkV6` trait | Separate trait doubles the wiring with no benefit. A single trait with address-family dispatch is cleaner. |

---

## Version Compatibility

| Package | Compatible With | Notes |
|---------|-----------------|-------|
| `ipnetwork` 0.20 | `rtnetlink` 0.20, `netlink-packet-route` 0.28 | `Ipv6Network` confirmed at 0.20; `IpNetwork` enum covers both families |
| `rtnetlink` 0.20 | `netlink-packet-route` 0.28 | `RouteMessageBuilder<Ipv6Addr>` with `AddressFamily::Inet6` confirmed in source |
| `socket2` 0.6 | `tokio` 1 | `Domain::IPV6` available; `TcpSocket::from_std_stream` works for both families |
| `iptrie` 0.11 | standalone | `Ipv6RTrieMap`, `Ipv6LCTrieMap`, `Ipv6Prefix` confirmed at 0.11.1 |

---

## Cargo.toml Changes

None. The existing `Cargo.toml` already has all required crates. No version bumps or new entries
are needed for v2.1.

---

## Sources

- [rtnetlink 0.20 route/builder.rs source](https://docs.rs/rtnetlink/latest/src/rtnetlink/route/builder.rs.html) — Confirmed `impl RouteMessageBuilder<Ipv6Addr>` with `destination_prefix`, `gateway`, `AddressFamily::Inet6` (HIGH confidence)
- [ipnetwork 0.20 docs](https://docs.rs/ipnetwork/0.20.0/ipnetwork/) — Confirmed `Ipv6Network`, `IpNetwork` enum present (HIGH confidence)
- [iptrie 0.11 docs](https://docs.rs/iptrie/latest/iptrie/) — Confirmed `Ipv6RTrieMap`, `Ipv6LCTrieMap`, `Ipv6Prefix` available; tested with 175k+ real IPv6 prefixes (HIGH confidence)
- Codebase review of `src/fib/netlink.rs`, `src/tcp_md5.rs`, `src/rib/types.rs`, `src/bgp/capabilities.rs`, `src/config/types.rs`, `src/peer_manager.rs` — Integration points and gaps identified by reading source directly (HIGH confidence)

---

*Stack research for: IPv6 Unicast MP-BGP (RFC 4760) additions to OpenRouter v2.1*
*Researched: 2026-03-22*
