# Phase 22: Transport and Containerlab Validation - Context

**Gathered:** 2026-03-22
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase adds IPv6 TCP transport support: PeerConfig.address becomes IpAddr (accepting both IPv4 and IPv6), the router listens on both `0.0.0.0:179` and `[::]:179` with IPV6_V6ONLY=true, outbound connections to IPv6 peers use IPv6 TCP, and the Containerlab topology is extended with IPv6 peering for FRR and BIRD validation.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- How to change PeerConfig.address from Ipv4Addr to IpAddr while preserving backward compatibility
- How to implement dual-stack listening (two separate TcpListeners vs single dual-stack socket)
- How to handle TCP-MD5 on IPv6 sockets (may need separate socket options)
- How to wire outbound IPv6 peer connections through the existing connect path
- Containerlab topology changes for IPv6 peering (FRR address-family ipv6 unicast, BIRD channel ipv6)
- eBGP next-hop rewriting for IPv6 outbound (using local_address or link-local)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/peer_manager.rs` — PeerManager with TcpListener on `0.0.0.0:179`, outgoing peer tasks, incoming accept loop
- `src/config/types.rs` — `PeerConfig` with `address: Ipv4Addr`, `local_address: Option<Ipv4Addr>`
- `src/tcp_md5.rs` — `connect_with_md5()` and `build_listener_with_md5()` for TCP-MD5 authentication
- `src/session.rs` — Session handling with SocketAddr peer addresses
- `labs/` — Containerlab topology files for existing IPv4 FRR/BIRD peering

### Established Patterns
- PeerManager spawns one outgoing task per configured peer via `tokio::spawn`
- Incoming connections matched to configured peers by source IP
- TCP-MD5 uses raw socket options on the listener/connect sockets
- Containerlab uses FRR and BIRD as peers with config templates

### Integration Points
- `PeerConfig.address` needs to become `IpAddr` (std::net::IpAddr)
- `PeerConfig.local_address` needs to become `Option<IpAddr>`
- PeerManager needs second TcpListener for `[::]:179` with IPV6_V6ONLY
- Outbound connect needs to handle IPv6 peer addresses
- Session peer matching needs to work with both IPv4 and IPv6 SocketAddr
- Containerlab topology needs IPv6 peer configs for FRR and BIRD

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
