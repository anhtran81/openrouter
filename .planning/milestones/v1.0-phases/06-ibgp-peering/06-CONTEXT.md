# Phase 6: iBGP Peering - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Implement iBGP-specific route processing: no AS_PATH modification for iBGP advertisements, LOCAL_PREF propagation within the AS (default 100 for eBGP-learned routes, propagate existing for iBGP-learned), next-hop-self (rewrite NEXT_HOP to own address when advertising eBGP-learned routes to iBGP peers). iBGP peers identified by remote_as == local_as in config.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints:
- iBGP: remote_as == local_as (already detectable via RouteSource)
- No AS_PATH prepend for iBGP outbound (Phase 5's eBGP gate already handles this)
- LOCAL_PREF: set to 100 when eBGP route enters Loc-RIB if not present; propagate existing value for iBGP-learned routes
- Next-hop-self: when advertising eBGP-learned routes to iBGP peers, rewrite NEXT_HOP to own address
- iBGP split horizon: do NOT readvertise iBGP-learned routes to other iBGP peers (without route reflector — Phase 7 adds that)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/rib/manager.rs` — apply_ebgp_outbound_attrs() pattern to follow for iBGP variant
- `src/rib/types.rs` — RouteSource with is_ebgp()/is_ibgp() methods
- `src/bgp/attributes.rs` — PathAttribute::LocalPref, PathAttribute::NextHop
- `src/config/types.rs` — PeerConfig with local_address

### Integration Points
- populate_adj_rib_out() — needs iBGP-specific transform path
- send_outbound_updates() — already dispatches to all peers
- Inbound path: set LOCAL_PREF=100 on eBGP-received routes entering RIB
- iBGP split horizon in outbound filtering

</code_context>

<specifics>
## Specific Ideas
No specific requirements — infrastructure phase.
</specifics>

<deferred>
## Deferred Ideas
- iBGP full mesh (Phase 7 route reflector eliminates this need)
</deferred>
