# Phase 1: BGP Types, Codec, and FSM - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Build the BGP-4 protocol foundation: wire types for all 4 message types (OPEN, UPDATE, KEEPALIVE, NOTIFICATION), a cancel-safe codec using `tokio_util::codec::Framed`, and a complete 6-state FSM with exhaustive `match (state, event)` transitions per RFC 4271 §8. Includes capabilities negotiation (RFC 5492), 4-byte ASN support (RFC 6793), hold timer negotiation, SendHoldTimer (RFC 9687), connection collision detection (RFC 4271 §6.8), and TCP session management for multiple simultaneous peers. Phase ends with a BGP session established with FRR in Containerlab.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key architectural constraints from research:
- Use `tokio_util::codec::Framed` with custom `BgpCodec` from day one (Pitfall 7: cancel-safe framing)
- Implement FSM as exhaustive `match (state, event) -> (state, Vec<Action>)` (Pitfall 3: incomplete FSM)
- Use `bytes` + `nom` + `bitflags` for wire parsing
- Use `tokio` 1.48+ as async runtime
- Silently ignore unknown capabilities per RFC 5492 (Pitfall 12)
- Negotiate hold timer to minimum of both peers' values (Pitfall 13)
- Use Holo routing suite as primary code reference (do not copy)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- None — greenfield project, no existing code

### Established Patterns
- None yet — this phase establishes the patterns

### Integration Points
- Cargo workspace root to be created
- `bgp/` crate for protocol types, codec, FSM
- Phase 2 will consume the codec and FSM for UPDATE processing

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow RFC 4271 §8 FSM state table as the specification. Reference Holo routing suite for Rust patterns.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
