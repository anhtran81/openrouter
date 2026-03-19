# Technology Stack

**Project:** OpenRouter — Open Standards Network Router (BGP)
**Researched:** 2026-03-19
**Research method:** WebSearch + WebFetch (crates.io, docs.rs, GitHub, official project repos)

---

## Recommended Stack

### Async Runtime

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| tokio | 1.48+ (current stable) | Async I/O, TCP sockets, timers, task scheduling | De-facto standard for async Rust. BGP session management requires handling many simultaneous peer connections, keepalive timers, and connection retries — all async-natural problems. Tokio is used by every serious Rust networking project including RustyBGP, Holo, and bgpd-rs. Alternatives (async-std, smol) have smaller ecosystems and less networking-specific support. |

**Confidence: HIGH** — Verified via official docs, confirmed as runtime used by all known Rust BGP implementations.

---

### BGP Protocol Layer

**Do not use an existing BGP library as the core. Build the FSM from scratch.**

Rationale: The project's stated goal is to deeply understand BGP by implementing it. Existing libraries either are:
- Full daemons (RustyBGP) — you would be configuring someone else's code, not learning
- Stale codecs (bgp-rs, zettabgp) — last released 2021-2022, limited maintenance
- MRT/dump-file parsers (bgpkit-parser) — wrong use case entirely

The correct approach is to implement the BGP-4 FSM yourself (RFC 4271), using low-level building blocks for byte handling and protocol framing:

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| bytes | 1.x | Efficient byte buffer management (BytesMut, Bytes) | Zero-copy byte manipulation for BGP message encoding/decoding. Used by Holo, tokio-util, and every serious network stack in Rust. Avoids Vec<u8> copies when parsing wire format. |
| tokio-util | 0.7.x | Codec + Framing (Encoder/Decoder traits, Framed) | BGP messages are length-prefixed (19-byte marker + 2-byte length). `tokio_util::codec::Framed` handles the read-buffer accumulation problem cleanly, letting you implement a `BgpCodec` that handles message boundaries without manual buffering. |
| nom | 7.x | Parser combinators for BGP attribute parsing | BGP UPDATE messages contain variable-length path attributes with complex nested structure. `nom` is the standard Rust tool for binary protocol parsing — zero-copy, composable, well-tested. Alternative (manual indexing) is error-prone and verbose. |
| bitflags | 2.x | BGP flag fields (path attribute flags, etc.) | BGP path attributes have 8-bit flag fields. `bitflags!` macro creates type-safe flag types that map directly to wire format. Used by Holo for the same purpose. |

**Confidence: HIGH** — `bytes`, `tokio-util`, `bitflags` are confirmed by Holo's Cargo.toml as the exact crates used in production Rust routing. `nom` is the standard for binary protocol parsing in Rust.

**Reference implementation to study (not copy):** [holo-routing/holo](https://github.com/holo-routing/holo) — the most complete Rust routing stack, MIT-licensed, implements BGP + OSPF + IS-IS + VRRP.

---

### IP Prefix / Routing Table (FIB)

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| ipnetwork | 0.20.x | IP address + prefix type (IpNetwork, Ipv4Network) | Standard Rust IP network type used across the ecosystem (rtnetlink, holo, etc.). Provides `Ipv4Network`, `Ipv6Network`, and subnet math. |
| iptrie | 0.11.1 | FIB/RIB data structure for longest-prefix match lookups | Best-in-class performance for real BGP routing tables (as opposed to random data). Implements both Patricia Trie (for mutable RIB) and LC-Trie (for optimized FIB lookups). Released Jan 2026 — actively maintained. This is the right choice for a BGP RIB (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) implementation. |

**Confidence: MEDIUM-HIGH** — `ipnetwork` confirmed by Holo Cargo.toml. `iptrie` confirmed via docs.rs (v0.11.1, Jan 2026, active). `prefix-trie` is Holo's choice but benchmarks show `iptrie`'s LC-Trie outperforms it for real BGP tables.

**Why not prefix-trie:** Holo uses it, and it has a good API, but for real BGP-scale routing tables (800k+ IPv4 prefixes), LC-Trie benchmarks better. Use `iptrie` for Loc-RIB and FIB; `iptrie`'s Patricia trie for the mutable Adj-RIB structures.

---

### Linux Kernel Route Integration

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| rtnetlink | 0.14.x | Install routes into Linux kernel FIB via Netlink | BGP-learned routes must be programmed into the kernel so actual traffic is forwarded. `rtnetlink` provides `RouteHandle::add()` / `RouteHandle::del()` which is equivalent to `ip route add`. This is the standard Rust interface to the kernel routing table. Used by Holo. |

**Confidence: HIGH** — Confirmed by Holo workspace Cargo.toml. This is the only serious option for Linux kernel route programming in Rust.

---

### Data Plane / Packet Forwarding

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| tun-tap | 0.1.x | Create TUN virtual interface for packet I/O | For forwarding actual IP packets in a virtual lab, a TUN interface captures packets from the kernel and injects processed packets back. Simpler than raw sockets for learning purposes. Works well with tokio via `tokio::io::unix::AsyncFd`. |

**Note:** For a learning/lab project peering with FRR in Containerlab, the Linux kernel's own forwarding (via `ip_forward`) handles the data plane once routes are installed via rtnetlink. The TUN interface is needed only if you want to implement your own forwarding logic — this is a phase 2 concern. Phase 1 can rely entirely on kernel forwarding.

**Confidence: MEDIUM** — tun-tap crate is lightly maintained (last release ~2021) but the underlying Linux API is stable. For kernel-assisted forwarding, no extra crate is needed beyond rtnetlink.

---

### NETCONF/YANG Management Interface

This is the most underdeveloped area of the Rust ecosystem.

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| yang4 | 0.x (holo-maintained) | Rust bindings to libyang4 C library | The only production-grade YANG library for Rust. Used by the Holo routing suite. `yang4` is an FFI wrapper around `libyang` (the reference C implementation). Requires `libyang4` as a system dependency. Provides schema loading, data tree validation, and YANG data manipulation. |
| tokio + custom XML/SSH | — | NETCONF transport (SSH + XML) | There is no mature Rust NETCONF *server* library. The correct approach is to build a minimal NETCONF server: SSH listener (via `russh` or `openssh`), XML parser (via `quick-xml`), and YANG-validated data trees (via `yang4`). |
| quick-xml | 0.36.x | XML parsing and generation | NETCONF uses XML encoding. `quick-xml` is the fastest, most actively maintained XML parser in Rust. Required for NETCONF message parsing. |

**Confidence: MEDIUM** — `yang4` confirmed from Holo's Cargo.toml. NETCONF server is build-from-scratch territory; no off-the-shelf Rust NETCONF server exists. ipSpace.net blog (Jun 2025) confirms NETCONF tooling remains sparse. This is the highest-risk stack component.

**Alternative if NETCONF is descoped for MVP:** Implement a simple gRPC API using `tonic` (as RustyBGP does) for initial management. Add NETCONF/YANG in a later phase when the BGP core is stable.

---

### Configuration

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| serde | 1.x | Serialization framework | Universal Rust serialization. Required by almost every other crate. Derive macros eliminate boilerplate. |
| serde_json | 1.x | JSON config/API responses | For API responses and debug output |
| toml | 0.8.x | Static configuration file format | TOML is the idiomatic Rust config format (used by Cargo itself). BGP peer configuration (neighbor addresses, AS numbers, route policies) maps cleanly to TOML tables. |
| clap | 4.6.x | CLI argument parsing and daemon flags | Standard Rust CLI library. Used for `--config`, `--log-level`, `--foreground` flags. Derive API reduces boilerplate. |

**Confidence: HIGH** — All are industry-standard Rust crates with verified current versions.

---

### Observability

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| tracing | 0.1.x | Structured, async-aware logging and spans | Unlike `log`, `tracing` is async-context-aware — it correctly associates log events with the BGP peer task that emitted them. Essential for debugging multi-peer BGP sessions. Tokio integrates natively with tracing. Used by Holo. |
| tracing-subscriber | 0.3.x | Log output formatting and filtering | Provides env-filter (e.g. `RUST_LOG=openrouter=debug,tokio=warn`) and pretty-print formatter. Required companion to `tracing`. |

**Confidence: HIGH** — Confirmed by Holo Cargo.toml. Tokio team maintains `tracing` as the official async logging solution.

---

### Error Handling

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| thiserror | 2.x | Typed error definitions for library/protocol code | Use for BGP-specific error types (`BgpParseError`, `SessionError`, `RibError`). Typed errors enable pattern-matching on error variants in protocol logic. |
| anyhow | 2.x | Error context propagation in application code | Use in `main.rs`, daemon startup, config loading. `anyhow::Context` adds location/context without boilerplate. Do not use in the BGP protocol library modules — use `thiserror` there. |

**Confidence: HIGH** — Both confirmed as the 2025 consensus pattern for Rust error handling.

---

### Testing Infrastructure

| Technology | Version | Purpose | Why |
|------------|---------|---------|-----|
| Containerlab | current | Virtual lab topology for end-to-end BGP peering tests | Industry standard for containerized network lab testing. Spin up FRR containers as BGP peers, connect to the OpenRouter container, verify session establishment and route exchange. YAML topology files are reproducible. |
| FRRouting (FRR) | current | Reference BGP implementation for interop testing | The benchmark for BGP correctness. If OpenRouter peers with FRR and exchanges routes correctly, the implementation is correct. FRR containers are available as Docker images. |
| tokio-test | 0.4.x | Async test utilities | `tokio::test` macro for async unit tests of BGP FSM logic without spawning full sockets. |
| mockall | 0.12.x | Mock trait implementations | Mock network connections and kernel interfaces in unit tests to test FSM transitions in isolation. |

**Confidence: HIGH for Containerlab + FRR** — Confirmed as the standard approach by multiple sources. FRR's Docker image is the canonical BGP interop target.

---

## Alternatives Considered

| Category | Recommended | Alternative | Why Not |
|----------|-------------|-------------|---------|
| Async runtime | tokio | async-std | Smaller ecosystem, less networking-specific tooling, most network crates target tokio specifically |
| BGP core | Build from scratch | RustyBGP (reuse) | Daemon, not library; defeats the learning goal; gRPC-centric architecture not suitable for embedding |
| BGP core | Build from scratch | zettabgp | Last release Oct 2022, 16 GitHub stars, limited community; codec-only (no FSM), would still need full FSM impl |
| BGP core | Build from scratch | bgp-rs | Last actively updated ~2021, archived-feeling state |
| FIB/LPM | iptrie | prefix-trie | prefix-trie is Holo's choice and has a cleaner API, but LC-Trie in iptrie outperforms for real BGP table sizes |
| FIB/LPM | iptrie | ip_network_table-deps-treebitmap | Tree-bitmap wins on random prefixes but LC-Trie wins on real BGP tables (structured prefix distribution) |
| YANG | yang4 | yang2 | yang4 is the updated successor maintained by holo-routing; yang2 appears superseded |
| Packet framing | tokio-util Framed | manual BytesMut slicing | Framed + Codec pattern eliminates the partial-read buffer management problem that plagues manual implementations |
| Logging | tracing | log + env_logger | log crate is not async-context-aware; loses task/peer association in multi-peer scenarios |
| NETCONF transport | build custom | netconf-rs | netconf-rs (jiegec) is client-only, not a server implementation |
| Config format | TOML | YAML/JSON | TOML is idiomatic for Rust daemons; human-readable; maps cleanly to BGP config structure |
| Error handling | thiserror + anyhow | failure, error-chain | Both deprecated; thiserror+anyhow is the 2025 consensus |

---

## Installation

```toml
[dependencies]
# Async runtime
tokio = { version = "1", features = ["full"] }

# Protocol byte handling
bytes = "1"
tokio-util = { version = "0.7", features = ["codec"] }
nom = "7"
bitflags = "2"

# Networking / IP types
ipnetwork = "0.20"
iptrie = "0.11"

# Linux kernel integration
rtnetlink = "0.14"

# YANG/NETCONF
yang4 = "0.4"
quick-xml = "0.36"

# Configuration
serde = { version = "1", features = ["derive"] }
serde_json = "1"
toml = "0.8"
clap = { version = "4", features = ["derive"] }

# Observability
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }

# Error handling
thiserror = "2"
anyhow = "2"

[dev-dependencies]
tokio = { version = "1", features = ["test-util"] }
mockall = "0.12"
```

> **Note:** Verify all version numbers with `cargo search <crate>` before starting — versions listed are current as of March 2026 research but patch versions increment frequently.

---

## Key Architecture Decision: No BGP Library

The single most important stack decision for this project: **implement the BGP-4 FSM, message codec, and RIB yourself.** Use only low-level building blocks (`bytes`, `tokio-util`, `nom`, `bitflags`).

This is correct because:
1. The project goal is understanding BGP by building it
2. Existing BGP libraries are either daemons (not embeddable), unmaintained, or incomplete
3. The BGP wire format is well-specified (RFC 4271) and tractable to implement correctly
4. The Holo project proves this approach works at production quality in Rust

The `holo-routing/holo` repository is the most valuable reference — it implements BGP, OSPF, IS-IS, and YANG management in Rust with exactly the same stack recommended here.

---

## Sources

- [tokio releases/changelog](https://github.com/tokio-rs/tokio/blob/master/tokio/CHANGELOG.md) — verified v1.48+ current, MEDIUM-HIGH confidence
- [Holo BGP Cargo.toml](https://raw.githubusercontent.com/holo-routing/holo/master/holo-bgp/Cargo.toml) — production Rust BGP dependency reference, HIGH confidence
- [Holo workspace Cargo.toml](https://raw.githubusercontent.com/holo-routing/holo/master/Cargo.toml) — full workspace deps, HIGH confidence
- [holo-routing/holo GitHub](https://github.com/holo-routing/holo) — Holo routing suite overview, HIGH confidence
- [iptrie on lib.rs](https://lib.rs/crates/iptrie) — v0.11.1, Jan 2026, actively maintained, HIGH confidence
- [prefix-trie on docs.rs](https://docs.rs/prefix-trie) — v0.8.1, benchmark data, MEDIUM confidence
- [zettabgp on GitHub](https://github.com/wladwm/zettabgp) — v0.3.0 Oct 2022, limited maintenance, HIGH confidence for "avoid" recommendation
- [bgpd-rs on GitHub](https://github.com/thepacketgeek/bgpd-rs) — last commit Feb 2021, stale, HIGH confidence for "avoid" recommendation
- [RustyBGP on GitHub](https://github.com/osrg/rustybgp) — daemon (not library), updated Jan 2025, HIGH confidence
- [yang4 on docs.rs](https://docs.rs/yang4) — holo-maintained bindings to libyang4, MEDIUM confidence
- [tokio-util codec docs](https://docs.rs/tokio-util/latest/tokio_util/codec/index.html) — Framed + Codec pattern, HIGH confidence
- [crates.io BGP keyword](https://crates.io/keywords/bgp) — ecosystem survey, MEDIUM confidence
- [Containerlab BGP FRR examples](https://containerlab.dev/lab-examples/srl-frr/) — integration test approach, HIGH confidence
- [ipSpace.net NETCONF tooling 2025](https://blog.ipspace.net/2025/06/netconf-tooling/) — NETCONF ecosystem sparseness, MEDIUM confidence
