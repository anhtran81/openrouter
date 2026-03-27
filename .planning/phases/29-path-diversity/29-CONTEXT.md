# Phase 29: Path Diversity - Context

**Gathered:** 2026-03-27
**Status:** Ready for planning
**Mode:** Auto-generated (infrastructure phase — pure RFC implementation)

<domain>
## Phase Boundary

Multiple paths per prefix are advertised to and received from Add-Path-capable peers, preventing path hiding in route-reflector topologies. Implements RFC 7911 (Add-Path) capability negotiation, multi-path storage, and path ID management.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase with RFC-defined behavior. Use ROADMAP phase goal, success criteria, and codebase conventions to guide decisions.

Key STATE.md decisions:
- Add-Path path IDs are per-session not global; Loc-RIB key must include peer_addr
- GR stale-route tracking (gr_state.rs) must extend stale key to include path_id; not in architecture research — confirm scope

</decisions>

<code_context>
## Existing Code Insights

Codebase context will be gathered during plan-phase research.

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow RFC 7911 (Advertisement of Multiple Paths in BGP).

</specifics>

<deferred>
## Deferred Ideas

None — infrastructure phase.

</deferred>
