# Phase 18: Capability Negotiation - Context

**Gathered:** 2026-03-22
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase adds IPv6 unicast multiprotocol capability advertisement (AFI=2/SAFI=1) to OPEN messages, per-peer capability gating so IPv6 UPDATEs are only sent to peers that advertised support, and IPv6 AFI tuple inclusion in the GR capability when both GR and IPv6 are configured.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- How to conditionally include `MultiprotocolExtensions { afi: 2, safi: 1 }` in `build_open` based on peer/session config
- Where to store and check the `peer_supports_ipv6_unicast` flag (likely in session or FSM state)
- How to gate IPv6 UPDATE dispatch on the flag (likely in the UPDATE sending path)
- How to extend GR capability's `afis` vec to include `(2, 1, false)` when IPv6 is configured

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/bgp/capabilities.rs` — `Capability` enum already has `MultiprotocolExtensions { afi, safi }`, `GracefulRestart { afis }`, `parse_capabilities()`, `encode_capabilities()`
- `src/bgp/fsm.rs` — `build_open()` at line 479 constructs the OPEN with hardcoded capability list; GR afis currently only `[(1, 1, false)]`
- `src/bgp/messages.rs` — `OpenMessage` with `encode_capabilities` integration
- `src/session.rs` — Session-level peer state tracking

### Established Patterns
- Capabilities are built in `build_open()` as a `Vec<Capability>` passed to `OpenMessage::new()`
- Peer capabilities parsed from received OPEN in FSM's `handle_open_received`
- GR capability includes AFI tuples and is encoded/parsed correctly for IPv4

### Integration Points
- `build_open()` needs conditional IPv6 capability insertion based on config
- FSM needs to extract `peer_supports_ipv6_unicast` from received OPEN capabilities
- UPDATE dispatch path needs gating check before sending IPv6 routes
- GR capability `afis` vec needs `(2, 1, false)` added when IPv6 is configured

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
