# Phase 27: Route Leak Prevention - Context

**Gathered:** 2026-03-24
**Status:** Ready for planning
**Mode:** Auto-generated (infrastructure phase — pure RFC implementation)

<domain>
## Phase Boundary

BGP Roles capability is negotiated and the OTC attribute is enforced at ingress and egress to prevent route leaks. Implements RFC 9234 (BGP Roles) capability negotiation and Only-To-Customer (OTC) attribute enforcement.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase with RFC-defined behavior. Use ROADMAP phase goal, success criteria, and codebase conventions to guide decisions.

Key STATE.md decision: OTC attribute (type 35) must NOT flow through unknown-transitive passthrough path.

</decisions>

<code_context>
## Existing Code Insights

Codebase context will be gathered during plan-phase research.

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow RFC 9234 (BGP Roles and Route Leak Prevention).

</specifics>

<deferred>
## Deferred Ideas

None — infrastructure phase.

</deferred>
