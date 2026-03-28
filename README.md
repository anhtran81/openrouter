# OpenRouter

![CI](https://github.com/anhtran81/openrouter/actions/workflows/ci.yml/badge.svg)

A BGP-4 router daemon written in Rust. Peers with FRR and BIRD, validated in Containerlab ISP topologies. Implements 27 RFCs covering the core protocol, security, IPv6, graceful restart, RPKI, and BFD.

## Features

| Feature | Description |
|---------|-------------|
| BGP-4 Core | RFC 4271 FSM (all 6 states), UPDATE parsing, 9-step best-path decision process |
| eBGP / iBGP | AS_PATH prepend, NEXT_HOP rewrite, LOCAL_PREF propagation, next-hop-self |
| Route Reflection | RFC 4456 route reflector with ORIGINATOR_ID and CLUSTER_LIST loop prevention |
| IPv6 Unicast | RFC 4760 MP-BGP with dual-stack listener (0.0.0.0:179 + [::]:179) |
| Graceful Restart | RFC 4724 helper + restarting speaker, RFC 8538 hard reset subcode |
| Policy Engine | Prefix lists + route maps (match community/AS-path/prefix, set local-pref/MED/next-hop/communities) |
| Communities | Standard (RFC 1997), Extended (RFC 4360), Large (RFC 8092) |
| Security | TCP-MD5 (RFC 2385), GTSM/TTL security (RFC 5082), BGP Roles (RFC 9234) |
| RPKI | RTR client (RFC 8210), origin validation Valid/Invalid/NotFound (RFC 6811) |
| BFD | RFC 5880 async mode sessions, BFD Down triggers BGP Cease (RFC 9384) |
| Add-Path | RFC 7911 multi-path advertisement with per-session path IDs |
| Route Refresh | RFC 2918 + RFC 7313 Enhanced Route Refresh (BoRR/EoRR markers) |
| 4-byte ASN | RFC 6793 AS4_PATH and AS4_AGGREGATOR reconstruction |
| FIB Sync | Linux kernel route table via rtnetlink (IPv4 + IPv6) |
| gRPC Management | GetState, SoftReconfig, AdminShutdown via tonic gRPC server |
| Interactive CLI | reedline REPL with tab-complete, show commands, configure terminal mode |

## RFC Compliance

OpenRouter implements 27 RFCs:

| RFC | Title | Area |
|-----|-------|------|
| RFC 4271 | A Border Gateway Protocol 4 (BGP-4) | Core |
| RFC 5492 | Capabilities Advertisement with BGP-4 | Core |
| RFC 8212 | Default External BGP (eBGP) Route Propagation Behavior | Core |
| RFC 6608 | Subcodes for BGP Finite State Machine Error | Core |
| RFC 2918 | Route Refresh Capability for BGP-4 | Capabilities |
| RFC 7313 | Enhanced Route Refresh Capability | Capabilities |
| RFC 6793 | BGP Support for Four-Octet Autonomous System Numbers | Capabilities |
| RFC 7606 | Revised Error Handling for BGP UPDATE Messages | Error Handling |
| RFC 4760 | Multiprotocol Extensions for BGP-4 | IPv6 |
| RFC 2545 | Use of BGP-4 Multiprotocol Extensions for IPv6 | IPv6 |
| RFC 4724 | Graceful Restart Mechanism for BGP | Graceful Restart |
| RFC 8538 | Notification Message Support for BGP Graceful Restart | Graceful Restart |
| RFC 2385 | TCP MD5 Signature Option | Security |
| RFC 5082 | The Generalized TTL Security Mechanism (GTSM) | Security |
| RFC 9234 | Route Leak Prevention and Detection Using Roles | Security |
| RFC 9003 | Extended BGP Administrative Shutdown Communication | Security |
| RFC 9687 | BGP Shutdown Reason Flags | Security |
| RFC 1997 | BGP Communities Attribute | Communities |
| RFC 4360 | BGP Extended Communities Attribute | Communities |
| RFC 8092 | BGP Large Communities Attribute | Communities |
| RFC 4456 | BGP Route Reflection | Other |
| RFC 6811 | BGP Prefix Origin Validation | RPKI |
| RFC 8210 | The RPKI to Router Protocol (RTR) | RPKI |
| RFC 5880 | Bidirectional Forwarding Detection (BFD) | BFD |
| RFC 5881 | BFD for IPv4 and IPv6 (Single Hop) | BFD |
| RFC 9384 | A BGP Cease NOTIFICATION Subcode for BFD | BFD |
| RFC 7911 | Advertisement of Multiple Paths in BGP (Add-Path) | Other |

## Architecture

OpenRouter is built as a set of async Tokio actors communicating over bounded channels. Each component is an independent module with a clear ownership boundary.

| Component | Source | Description |
|-----------|--------|-------------|
| BGP FSM | `src/bgp/fsm.rs` | RFC 4271 finite state machine (Idle → Established), all 6 states |
| Message Codec | `src/bgp/codec.rs`, `src/bgp/messages.rs` | BGP wire format encode/decode via tokio-util Framed |
| UPDATE Parser | `src/bgp/update.rs`, `src/bgp/attributes.rs` | Path attribute parsing with RFC 7606 treat-as-withdraw error handling |
| Capabilities | `src/bgp/capabilities.rs` | OPEN capability negotiation (12+ capabilities) |
| Session Actor | `src/session.rs` | Per-peer async Tokio task; owns TCP socket + codec |
| Peer Manager | `src/peer_manager.rs` | Orchestrates all peer sessions, handles collision detection |
| RIB Pipeline | `src/rib/` | Adj-RIB-In → Loc-RIB → Adj-RIB-Out (separate IPv4 and IPv6 tables) |
| Decision Process | `src/decision/` | RFC 4271 9-step best-path selection |
| Policy Engine | `src/policy/` | Prefix lists (IPv4/IPv6) + route maps with match/set clauses |
| FIB Sync | `src/fib/` | Linux kernel FIB via rtnetlink (route install/withdraw) |
| gRPC Management | `src/management/` | tonic gRPC server: GetState, SoftReconfig, AdminShutdown |
| CLI | `src/bin/cli/` | reedline REPL with tab-complete, `show` commands, `configure terminal` mode |
| BFD | `src/bfd/` | RFC 5880 async mode sessions (UDP port 3784), BFD Down triggers BGP Cease |
| RPKI | `src/rpki/` | RTR protocol client (RFC 8210), VRP table, per-route validation state |
| GTSM | `src/gtsm.rs` | TTL security socket options (IP_MINTTL, IPV6_MINHOPCOUNT) |
| TCP-MD5 | `src/tcp_md5.rs` | TCP_MD5SIG socket option for per-peer authentication |

## Getting Started

### Prerequisites

- **Rust** (stable toolchain) — `rustup install stable`
- **protoc** (Protocol Buffers compiler) — `sudo apt-get install protobuf-compiler`
- **Linux** — required for rtnetlink, TCP_MD5SIG, and IP_MINTTL syscalls
- **Docker** + [**Containerlab**](https://containerlab.dev/install/) — for running lab topologies

### Build from Source

```bash
git clone https://github.com/anhtran81/openrouter
cd openrouter
cargo build --release
```

### Install from Git

```bash
cargo install --git https://github.com/anhtran81/openrouter --bin openrouter
```

### Run with Containerlab

The fastest way to see OpenRouter in action is the ISP lab topology — OpenRouter peers with 3 FRR routers, a route reflector, and a BIRD instance:

```bash
# Build and place binary
cargo build --release
cp target/release/openrouter labs/openrouter-binary

# Deploy the 6-node topology
sudo clab deploy -t labs/topology.clab.yml

# Verify BGP sessions from the FRR side
sudo docker exec clab-openrouter-isp-frr-1 vtysh -c "show bgp summary"

# Run the full integration test suite
sudo bash labs/run-tests.sh

# Tear down when done
sudo clab destroy -t labs/topology.clab.yml --cleanup
```

See [labs/README.md](labs/README.md) for the full topology diagram, IP assignments, and all available test suites (auth, graceful restart, IPv6).

### Run Standalone

```bash
sudo ./target/release/openrouter --config examples/ebgp-basic.toml
```

`sudo` (or `CAP_NET_ADMIN`) is required for FIB route installation via netlink.

## Example Configurations

The `examples/` directory contains annotated TOML configurations for common BGP topologies:

- `examples/ebgp-basic.toml` — Simple eBGP peering with two neighbors
- `examples/ibgp-route-reflector.toml` — iBGP route reflector with eBGP upstreams
- `examples/security-hardened.toml` — TCP-MD5, GTSM, BGP Roles, RPKI, and BFD combined

See [examples/](examples/) for the full annotated configs.

## Testing

```bash
cargo test --all
```

1400+ unit and integration tests covering FSM state transitions, attribute parsing, policy evaluation, RIB pipeline, graceful restart, IPv6 MP-BGP, BFD, RPKI validation, and more.

### Lab Topologies

| Topology | File | Description |
|----------|------|-------------|
| ISP Core | `labs/topology.clab.yml` | 5 peers (3 FRR + 1 RR + 1 BIRD), eBGP + iBGP route reflection |
| Auth | `labs/topology-auth.clab.yml` | TCP-MD5 auth with correct/missing/wrong password peers |
| Graceful Restart | `labs/topology-gr.clab.yml` | GR helper + restarting speaker with FRR and BIRD |
| IPv6 | `labs/topology-ipv6.clab.yml` | Dual-stack MP-BGP with FRR, BIRD, and Cisco XRd |

## License

OpenRouter is dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE). You may choose either license.

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for the full version history (v1.0 through v2.3).
