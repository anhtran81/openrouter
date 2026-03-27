# Phase 28: Origin Security - Context

**Gathered:** 2026-03-27
**Status:** Ready for planning
**Mode:** Auto-generated (infrastructure phase — pure RFC implementation)

<domain>
## Phase Boundary

Routes are annotated with RPKI validation state (Valid/Invalid/NotFound) derived from a live RTR cache connection, and configurable per-peer policy acts on that state. Implements RFC 6811 (RPKI Origin Validation), RFC 8210 (RTR protocol), and RFC 8893 (RTRv1).

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase with RFC-defined behavior. Use ROADMAP phase goal, success criteria, and codebase conventions to guide decisions.

Key STATE.md decisions:
- Define ValidationState + Route::rpki_validity + decision-process tiebreaker BEFORE implementing RTR client
- RPKI VRP table lifetime independent of RTR connection state (stale retention per RFC 8210)
- RPKI re-validation trigger on VRP delta — batch vs. delta-driven design decision needed before RpkiManager implementation

</decisions>

<code_context>
## Existing Code Insights

Codebase context will be gathered during plan-phase research.

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow RFC 6811 (Origin Validation), RFC 8210 (RTR protocol v0), and RFC 8893 (RTR v1).

</specifics>

<deferred>
## Deferred Ideas

None — infrastructure phase.

</deferred>
