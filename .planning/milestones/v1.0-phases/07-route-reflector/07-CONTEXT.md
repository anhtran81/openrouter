# Phase 7: Route Reflector - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Implement BGP Route Reflector (RFC 4456): OpenRouter operates as an RR, reflecting routes between RR clients and non-clients. Add ORIGINATOR_ID (type 9) and CLUSTER_LIST (type 10) attributes. Implement loop prevention — drop routes where ORIGINATOR_ID matches own BGP ID, drop routes where own CLUSTER_ID is in CLUSTER_LIST. Override Phase 6's iBGP split horizon — RR reflects iBGP-learned routes to other iBGP peers (clients and non-clients per RFC 4456 rules).

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints from research:
- ORIGINATOR_ID: set to route originator's BGP ID when reflecting; receiver drops if == own BGP ID
- CLUSTER_LIST: RR prepends own CLUSTER_ID when reflecting; receiver drops if own CLUSTER_ID in list
- CLUSTER_ID defaults to router_id if not explicitly configured
- RR client/non-client: per-peer config flag in PeerConfig
- Reflection rules (RFC 4456 §8):
  - Route from client → reflect to all clients and non-clients
  - Route from non-client → reflect to clients only
  - Route from eBGP → reflect to all iBGP peers (clients and non-clients)
- Override iBGP split horizon from Phase 6 — RR MUST readvertise iBGP routes

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/rib/manager.rs` — populate_adj_rib_out with iBGP split horizon to override
- `src/bgp/attributes.rs` — PathAttribute enum (add OriginatorId, ClusterList)
- `src/config/types.rs` — PeerConfig (add rr_client flag), RouterConfig (add cluster_id)
- `src/rib/types.rs` — RouteSource tracks peer identity

### Integration Points
- populate_adj_rib_out() — reflection logic replaces split horizon for RR
- PathAttribute parsing in update.rs — add ORIGINATOR_ID (type 9) and CLUSTER_LIST (type 10)
- Decision process — ORIGINATOR_ID tiebreaker (step 8 uses originator ID instead of peer BGP ID)

</code_context>

<specifics>
## Specific Ideas
No specific requirements — infrastructure phase. Follow RFC 4456 strictly.
</specifics>

<deferred>
## Deferred Ideas
- Multiple cluster IDs — v2
- RR client-to-client reflection disable — v2
</deferred>
