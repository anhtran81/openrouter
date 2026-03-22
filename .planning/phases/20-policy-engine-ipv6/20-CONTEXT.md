# Phase 20: Policy Engine IPv6 - Context

**Gathered:** 2026-03-22
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase extends the policy engine for IPv6: IPv6 prefix list entries with ge/le matching, address-family guards preventing cross-family match hits, and IPv6 next-hop set actions on route maps. IPv4 policy behavior must remain completely unchanged.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- Whether to create separate `prefix_list_v6.rs` or extend existing `prefix_list.rs` with Ipv6Network support
- How to represent IPv6 prefix list entries in config types (separate type or enum wrapper)
- How to implement address-family guards in route map evaluation (type-based dispatch or AF tag)
- How to add IPv6 next-hop set action to route maps
- Whether `entry_matches_route` gets a V6 variant or uses trait-based dispatch

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/policy/prefix_list.rs` — `entry_matches()` and `evaluate_prefix_list()` for IPv4 with ge/le logic
- `src/policy/route_map.rs` — `entry_matches_route()` with match clauses (PrefixList, Community, AsPath, ExtCommunity), `apply_route_map()` with set actions
- `src/config/types.rs` — `PrefixListEntry` (uses Ipv4Network), `RouteMapEntry`, `MatchClause`, `SetAction` enums
- `src/rib/types.rs` — `RouteV6` from Phase 19

### Established Patterns
- Prefix list entries have `seq`, `action`, `prefix` (Ipv4Network), `ge`, `le` fields
- Route map evaluation is `AND` logic across match clauses, first-match by seq
- Set actions modify route attributes in-place (NextHop, LocalPref, Med, Community, etc.)
- Policy is applied in `RibManager` during inbound/outbound processing

### Integration Points
- Config types need IPv6 prefix list entry type (Ipv6Network-based)
- `MatchClause` needs IPv6 prefix list variant
- Route map evaluation needs `RouteV6` support with AF guard
- `SetAction` needs IPv6 next-hop variant
- `RibManager` needs to apply policy to IPv6 routes in the V6 pipeline

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
