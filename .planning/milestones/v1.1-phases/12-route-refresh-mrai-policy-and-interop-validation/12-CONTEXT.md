# Phase 12: Route Refresh, MRAI, Policy, and Interop Validation - Context

**Gathered:** 2026-03-20
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase completes the BGP production readiness milestone with four capabilities: Route Refresh lifecycle (receive/re-advertise/send per RFC 2918, Enhanced Route Refresh BoRR/EoRR per RFC 7313), MRAI timer enforcement per peer, Extended and Large Community match/set in route maps, and BIRD peer interop validation in Containerlab.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. RFCs and protocol conventions define behavior:
- Route Refresh receive: re-send full Adj-RIB-Out followed by End-of-RIB marker (RFC 2918)
- Route Refresh send: gated on per-peer capability (SESS-04 from Phase 11 provides `peer_supports_route_refresh`)
- Enhanced Route Refresh: BoRR/EoRR markers per RFC 7313
- gRPC soft-reconfig-in: trigger Route Refresh send without session teardown
- MRAI: configurable per peer, default 30s eBGP / 5s iBGP, batch pending UPDATEs and flush on timer expiry
- Policy: extend existing route map match/set to support ExtCommunity type/subtype and LargeCommunity global-admin/local-data
- BIRD interop: add BIRD peer to Containerlab topology, verify attribute pass-through and route refresh

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `peer_supports_route_refresh: bool` on PeerInfo (Phase 11)
- Route map engine in `src/policy/` with existing match/set for standard communities
- `PathAttribute::ExtCommunity` and `PathAttribute::LargeCommunity` variants (Phase 10)
- `encode_update()` / `parse_update()` for building UPDATE messages
- gRPC management service for triggering operations
- Containerlab topology in `labs/topology.clab.yml`

### Established Patterns
- Policy match/set via `MatchCondition` / `SetAction` enums in route map
- Per-peer config fields with serde defaults (Phase 11 pattern)
- Timer-based state machines in session.rs
- Integration tests against FRR in Containerlab

### Integration Points
- `src/session.rs` — Route Refresh message handling (new message type)
- `src/rib/manager.rs` — Adj-RIB-Out re-advertisement, MRAI batching
- `src/policy/` — ExtCommunity/LargeCommunity match/set conditions
- `src/management/server.rs` — gRPC soft-reconfig-in endpoint
- `labs/topology.clab.yml` — BIRD peer addition
- Integration test suite — FRR + BIRD interop tests

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase following RFC specifications.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
