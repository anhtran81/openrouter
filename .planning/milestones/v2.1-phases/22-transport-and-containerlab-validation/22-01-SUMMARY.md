---
phase: 22-transport-and-containerlab-validation
plan: 01
subsystem: transport
tags: [bgp, ipv6, dual-stack, tcp, socket2, peer-manager, session]

# Dependency graph
requires:
  - phase: 21-fib-ipv6-sync
    provides: "IPv6 FIB sync with interface_index on PeerConfig"
provides:
  - "PeerConfig.address is IpAddr — dual-stack TOML configuration"
  - "Dual-stack TCP listeners on 0.0.0.0:179 and [::]:179 with IPV6_V6ONLY=true"
  - "AF-dispatched outbound connect: TcpSocket::new_v6() for IPv6 peers"
  - "TCP-MD5 guarded against IPv6 peers with clear error"
  - "sessions HashMap key is IpAddr throughout PeerManager"
affects:
  - "22-02 (Containerlab validation requires dual-stack transport)"
  - "IPv6 peer TOML configs: address = \"2001:db8::1\" now valid"

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "IpAddr as universal peer address type across config/session/peer_manager"
    - "Dual-stack listening: IPv4 listener + IPV6_V6ONLY IPv6 listener on same port"
    - "AF dispatch pattern: match peer_addr.is_ipv6() to select socket type"
    - "TCP-MD5 IPv6 guard: explicit Unsupported error with clear message"

key-files:
  created: []
  modified:
    - src/config/types.rs
    - src/session.rs
    - src/peer_manager.rs
    - src/rib/manager.rs
    - src/router.rs

key-decisions:
  - "PeerConfig.address: IpAddr (not generic) — minimal change, serde handles both address families automatically"
  - "IPv6 listener failure is non-fatal warning — IPv4 still works if IPv6 bind fails"
  - "TCP-MD5 explicitly blocked for IPv6 peers with Unsupported error — TCP-AO is the v2.2 solution"
  - "sessions HashMap key changed from Ipv4Addr to IpAddr throughout PeerManager"
  - "IpAddr accepted directly by SocketAddr::new() — all .into() calls removed"

patterns-established:
  - "SocketAddr::new(ip_addr, port) — IpAddr works directly without .into()"
  - "auth_peers filter: filter_map with IpAddr::V4 match to extract IPv4 for TCP-MD5"

requirements-completed: [XPORT-01, XPORT-02]

# Metrics
duration: 8min
completed: 2026-03-22
---

# Phase 22 Plan 01: Transport IpAddr Migration Summary

**BGP transport migrated from IPv4-only to dual-stack: PeerConfig.address is IpAddr, dual-stack listeners on port 179 with IPV6_V6ONLY, AF-dispatched outbound connect, TCP-MD5 guarded against IPv6 peers**

## Performance

- **Duration:** 8 min
- **Started:** 2026-03-22T07:54:59Z
- **Completed:** 2026-03-22T08:02:36Z
- **Tasks:** 2
- **Files modified:** 5

## Accomplishments
- Changed PeerConfig.address and local_address from Ipv4Addr to IpAddr — IPv6 peer addresses now accepted in TOML
- Added dual-stack TCP listeners: IPv4 on 0.0.0.0:179 and IPv6 on [::]:179 with IPV6_V6ONLY=true (simultaneous coexistence)
- AF-dispatched outbound connect: TcpSocket::new_v6() for IPv6 peers, new_v4() for IPv4, local_address bind respects AF
- TCP-MD5 explicitly blocked for IPv6 peers (returns Unsupported error) with warning logged at config time
- All 476 tests pass (474 pre-existing + 2 new backward-compat tests)

## Task Commits

Each task was committed atomically:

1. **Task 1: PeerConfig IpAddr migration and session type updates** - `c857e58` (feat)
2. **Task 2: Dual-stack listener and IPv6 outbound connect** - `896621b` (feat)

## Files Created/Modified
- `src/config/types.rs` - PeerConfig.address: IpAddr, local_address: Option<IpAddr>, added IPv4/IPv6 backward-compat tests
- `src/session.rs` - SessionCmdTxUpdated.peer_addr: IpAddr, execute_actions peer_addr: &IpAddr, SocketAddr::new no .into()
- `src/peer_manager.rs` - build_v6_listener(), dual-stack listener, IPv6 accept arm, sessions HashMap<IpAddr>, AF-dispatch outbound
- `src/rib/manager.rs` - Fix local_address_for_peer, handle_get_gr_state, test PeerConfig literals
- `src/router.rs` - peer_states HashMap<IpAddr, _>, removed IPv4-only extraction

## Decisions Made
- IPv6 listener bind failure is a warning (non-fatal) so the router still works in IPv4-only environments
- TCP-MD5 blocked for IPv6 with Unsupported error at connect time (not panic) — TCP-AO planned for v2.2
- auth_peers collection filters IPv6 with tracing::warn so operators see why password is ignored

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Fixed router.rs peer_states HashMap key type**
- **Found during:** Task 1 (PeerConfig IpAddr migration)
- **Issue:** router.rs used `HashMap<Ipv4Addr, PeerRuntimeState>` — IpAddr address caused type mismatch
- **Fix:** Changed HashMap key to `IpAddr`, simplified SessionEstablished/SessionDown handlers
- **Files modified:** src/router.rs
- **Verification:** cargo build passes, no compilation errors
- **Committed in:** c857e58

**2. [Rule 1 - Bug] Fixed rib/manager.rs local_address_for_peer and handle_get_gr_state**
- **Found during:** Task 1 (PeerConfig IpAddr migration)
- **Issue:** local_address_for_peer compared IpAddr to Ipv4Addr in peers lookup; handle_get_gr_state wrapped IpAddr in IpAddr::V4()
- **Fix:** Added IpAddr::V4() wrap in peer lookup; removed redundant IpAddr::V4 wrap in handle_get_gr_state
- **Files modified:** src/rib/manager.rs
- **Verification:** 476 tests pass
- **Committed in:** c857e58

---

**Total deviations:** 2 auto-fixed (both Rule 1 - Bug)
**Impact on plan:** Both auto-fixes were cascade fixes from the PeerConfig type change — compiler-caught, necessary for correctness. No scope creep.

## Issues Encountered
- rib/manager.rs test helper `make_peer_config(peer_ip: Ipv4Addr, ...)` passed Ipv4Addr directly to `address: IpAddr` field — fixed by wrapping with `IpAddr::V4(peer_ip)` in 3 test locations.

## Next Phase Readiness
- IPv6 TCP transport complete: peers with IPv6 addresses in TOML now accepted and connected
- Dual-stack listener running: incoming IPv4 and IPv6 BGP sessions both accepted
- Ready for Phase 22-02: Containerlab validation with FRR IPv6 dual-stack peering
- Blocker: FRR dual-stack behavior (mixed-family UPDATEs) documented in STATE.md but will be observed in 22-02 lab

---
*Phase: 22-transport-and-containerlab-validation*
*Completed: 2026-03-22*
