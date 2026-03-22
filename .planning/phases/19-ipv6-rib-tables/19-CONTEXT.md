# Phase 19: IPv6 RIB Tables - Context

**Gathered:** 2026-03-22
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase adds separate per-AFI/SAFI RIB tables for IPv6 unicast: AdjRibInV6, LocRibV6, AdjRibOutV6. The 9-step decision process runs on IPv6 routes. IPv6 End-of-RIB detection dispatches EorReceived with AFI/SAFI. IPv6 outbound routes are gated on the peer_supports_ipv6_unicast capability flag from Phase 18.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- Whether to create new `RouteV6` type or generalize `Route` to be address-family-aware
- Whether to create separate `AdjRibInV6`/`LocRibV6`/`AdjRibOutV6` structs or parameterize the existing ones
- How to integrate IPv6 RIB tables into `RibManager` alongside existing IPv4 tables
- How to detect IPv6 EoR (empty MP_UNREACH_NLRI with AFI=2/SAFI=1) and dispatch EorReceived with AFI/SAFI
- How to gate IPv6 outbound dispatch on `peer_supports_ipv6_unicast` from Phase 18

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/rib/adj_rib_in.rs` — `AdjRibIn` with `HashMap<SocketAddr, HashMap<(Ipv4Addr, u8), Route>>` pattern
- `src/rib/loc_rib.rs` — `LocRib` with `HashMap<Ipv4Network, Route>` for best-path storage
- `src/rib/adj_rib_out.rs` — `AdjRibOut` with `HashMap<SocketAddr, Vec<Route>>` for outbound routes
- `src/rib/types.rs` — `Route` struct, `PeerInfo`, `RibCommand` enum
- `src/rib/manager.rs` — `RibManager` orchestrating all RIB operations, GR stale retention, EoR handling
- `src/decision/select.rs` — 9-step BGP decision process implementation

### Established Patterns
- RIB tables use `HashMap` with `SocketAddr` peer keys and network prefix inner keys
- `RibManager` holds `adj_rib_in: AdjRibIn`, `loc_rib: LocRib`, `adj_rib_out: AdjRibOut` as fields
- `RibCommand` enum dispatches operations via channel from sessions to RibManager
- EoR is detected in session.rs and sent as `RibCommand::EorReceived { peer }`
- Decision process in `select.rs` takes candidate routes and returns best path

### Integration Points
- `RibManager` needs parallel IPv6 RIB fields (adj_rib_in_v6, loc_rib_v6, adj_rib_out_v6)
- `RibCommand` needs IPv6 route variants or an AFI-aware wrapper
- Session UPDATE processing needs to dispatch IPv6 routes from `MpReachNlri`/`MpUnreachNlri` to IPv6 RIBs
- EoR detection needs AFI/SAFI awareness (empty MP_UNREACH_NLRI vs empty UPDATE)
- Outbound route dispatch needs `peer_supports_ipv6_unicast` gating from Phase 18

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
