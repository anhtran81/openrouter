# Phase 3: Policy Engine - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Build the BGP policy engine: prefix lists (match routes by IP prefix and prefix-length range with ge/le operators), route maps (match conditions + set actions with ordered entries and default deny), and RFC 8212 enforcement (no implicit eBGP route acceptance without explicit policy). Policy functions are pure — `apply_inbound(route, config) -> Option<Route>` and `apply_outbound(route, config) -> Option<Route>` — called by the RIB manager during route processing.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints from research:
- Policy engine as pure functions: no state, independently unit-testable
- Called by RIB manager — apply_inbound before Adj-RIB-In → Loc-RIB, apply_outbound before Loc-RIB → Adj-RIB-Out
- Route maps: ordered numbered entries, each with match clauses + set actions, default deny at end
- Match conditions: prefix-list, community, AS path (basic string match, not regex in v1)
- Set actions: local-pref, community (add/remove/replace), next-hop, MED
- Prefix lists: match on IP prefix with ge/le prefix-length range operators
- RFC 8212: eBGP peers MUST have explicit inbound AND outbound policy or all routes rejected
- Remove `no bgp ebgp-requires-policy` from FRR lab config after this phase

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/bgp/attributes.rs` — PathAttribute enum (COMMUNITY, LOCAL_PREF, MED etc.)
- `src/rib/types.rs` — Route struct with attributes, RouteSource (eBGP/iBGP flag)
- `src/rib/manager.rs` — RibManager where policy will be called during route processing
- `src/config/types.rs` — PeerConfig, RouterConfig where policy config will be added

### Established Patterns
- Pure functions for protocol logic (decision/select.rs pattern)
- Config structs in src/config/types.rs
- TDD approach

### Integration Points
- RibManager::handle_update() — call apply_inbound before storing in Adj-RIB-In
- RibManager outbound path — call apply_outbound before populating Adj-RIB-Out
- PeerConfig — add policy references (inbound/outbound route-map names)
- RouterConfig — add prefix-list and route-map definitions

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow standard BGP policy patterns.

</specifics>

<deferred>
## Deferred Ideas

- AS path regex matching — v1.x (basic string match sufficient for v1)
- Extended communities — v2
- Large communities (RFC 8092) — v1.x

</deferred>
