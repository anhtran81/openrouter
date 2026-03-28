# Changelog

All notable changes to OpenRouter are documented in this file.

Version numbers below (v1.0 through v2.3) are internal milestone labels tracking feature development. The first public package version is 1.0.0.

---

## v2.3 — BGP Security and Path Diversity (2026-03-28)

- RFC 5082 GTSM: IP_TTL=255 outbound, IP_MINTTL=255 inbound; IPv6 via IPV6_MINHOPCOUNT
- RFC 9003 Shutdown Communication: human-readable reason string in Cease NOTIFICATION (encode + decode)
- RFC 9234 BGP Roles: Provider/Customer/Peer/RS/RS-Client negotiation, OTC attribute enforcement, role mismatch NOTIFICATION
- RFC 7911 Add-Path: path ID allocation per-session, multi-path advertisement, receive from Add-Path peers
- RFC 6811 RPKI origin validation: Valid/Invalid/NotFound state per route
- RFC 8210 RTR client: VRP table maintenance, incremental serial updates, stale retention on reconnect
- Per-peer RPKI policy: prefer-valid, reject-invalid
- RPKI and BGP Roles state exposed via gRPC and CLI

---

## v2.2 — CLI and BFD (2026-03-25)

- reedline interactive CLI: tab-complete, `?` context help, persistent command history
- `show bgp summary`, `show bgp neighbors`, `show ip route`, `show ipv6 route`
- `show running-config`, `show diff` (running vs startup config)
- `configure terminal` mode: admin shutdown/no shutdown per peer
- Config persistence: `write`/`save` to disk, `reload` with running delta
- RFC 5880 BFD async mode: 4-state machine, timer negotiation, UDP port 3784
- RFC 5881 BFD transport for IPv4 and IPv6 single-hop sessions
- BFD per-peer enable via config; BFD Down triggers BGP Cease (RFC 9384)
- `show bfd peers` CLI command

---

## v2.1 — IPv6 Unicast MP-BGP (2026-03-22)

- RFC 4760 MP_REACH_NLRI / MP_UNREACH_NLRI: full encode/decode for AFI=2/SAFI=1
- RFC 2545 IPv6 next-hop encoding: 16-byte (global) and 32-byte (global + link-local)
- IPv6 RIB tables: separate Adj-RIB-In, Loc-RIB, Adj-RIB-Out for IPv6 unicast
- IPv6 best-path selection using the same RFC 4271 9-step decision process
- IPv6 FIB sync via rtnetlink with RTA_OIF for link-local next-hops
- Dual-stack listener: IPv4 (0.0.0.0:179) and IPv6 ([::]:179)
- IPv6 prefix lists and route maps with address-family guards
- Validated with FRR and BIRD IPv6 peers in Containerlab

---

## v2.0 — Graceful Restart and Session Hardening (2026-03-22)

- RFC 4724 Graceful Restart helper role: stale route retention, stalepath timer, EoR detection
- RFC 4724 Graceful Restart restarting speaker: R bit, selection deferral timer, EoR advertisement
- Per-AFI/SAFI EoR marker detection and advertisement
- RFC 8538 Hard Reset subcode (cease/6) for non-graceful termination
- RFC 2385 TCP-MD5 authentication: per-peer password, both listener and connector sockets
- gRPC GR state observability: restart timer, stale route count, TCP-MD5 status
- Validated with FRR and BIRD in Containerlab

---

## v1.1 — BGP Production Readiness (2026-03-20)

- RFC 4360 Extended Communities: parse, pass-through, match/set in route maps
- RFC 8092 Large Communities: parse, pass-through, match/set in route maps
- RFC 6793 4-byte ASN interop: AS4_PATH and AS4_AGGREGATOR canonical reconstruction
- Unknown optional-transitive attribute forwarding with PARTIAL bit (RFC 4271 §5.1.8)
- ATOMIC_AGGREGATE and AGGREGATOR encoding on re-advertisement
- RFC 2918 Route Refresh: send/receive, gRPC soft-reconfig-in trigger
- RFC 7313 Enhanced Route Refresh: BoRR/EoRR markers (capability code 70)
- Configurable MRAI per peer (default 30s eBGP / 5s iBGP) with UPDATE batching
- always-compare-med configuration option
- Per-session negotiated capability tracking
- BIRD peer validated in Containerlab alongside FRR

---

## v1.0 — BGP Router in ISP Lab Topology (2026-03-19)

- RFC 4271 BGP FSM: all 6 states (Idle → Established), RFC 6608 FSM error subcodes
- BGP message codec: OPEN, UPDATE, KEEPALIVE, NOTIFICATION via tokio-util Framed
- Three-table RIB pipeline: Adj-RIB-In, Loc-RIB, Adj-RIB-Out
- RFC 4271 9-step best-path decision process
- Policy engine: prefix lists + route maps (match community/AS-path/prefix, set local-pref/MED/next-hop)
- Linux kernel FIB sync via rtnetlink
- eBGP: AS_PATH prepend, NEXT_HOP rewrite
- iBGP: LOCAL_PREF propagation, next-hop-self
- RFC 4456 Route Reflector: ORIGINATOR_ID, CLUSTER_LIST, loop prevention
- gRPC management interface (tonic): GetState, SoftReconfig
- RFC 8212: implicit deny for eBGP without configured route-map
- Containerlab ISP topology validated against FRR
