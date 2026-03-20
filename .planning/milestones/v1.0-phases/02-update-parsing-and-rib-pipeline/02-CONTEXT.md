# Phase 2: UPDATE Parsing and RIB Pipeline - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Parse UPDATE messages with all mandatory path attributes (ORIGIN, AS_PATH, NEXT_HOP), well-known discretionary attributes (LOCAL_PREF, ATOMIC_AGGREGATE), and optional attributes (MED, COMMUNITY, AGGREGATOR). Implement RFC 7606 error handling (treat-as-withdraw for malformed optional attributes). Build the three-table RIB (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) with the full 9-step BGP path selection algorithm (RFC 4271 §9.1). Generate outbound UPDATE messages with proper NLRI packing. Wire RIB manager as a Tokio actor receiving PeerEvents from session tasks.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key architectural constraints from research:
- Use `iptrie` for RIB/FIB data structures (LC-Trie optimized for BGP table distribution)
- Three-table RIB model: Adj-RIB-In (per-peer raw), Loc-RIB (best-path), Adj-RIB-Out (per-peer outbound) — do NOT skip Adj-RIB-Out
- RIB manager as central Tokio actor task (not shared Mutex) — receives PeerEvent from all peers via typed mpsc channels
- Decision process as pure functions: `compare_routes(a, b) -> Ordering` — independently unit-testable
- RFC 7606: treat-as-withdraw for malformed optional-transitive attributes, session reset only for malformed well-known mandatory
- MED only compared within same neighboring AS (same first AS in AS_SEQUENCE)
- LOCAL_PREF only applies to iBGP routes (default 100 for eBGP)
- UPDATE packing: batch multiple NLRI with same path attributes into single UPDATE
- Build on Phase 1 types: extend `UpdateMessage` from opaque `Vec<u8>` to fully parsed attributes

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/bgp/messages.rs` — UpdateMessage struct (currently opaque body, to be extended with parsed attributes)
- `src/bgp/codec.rs` — BgpCodec (Framed, cancel-safe) — UPDATE bytes arrive here
- `src/bgp/capabilities.rs` — Capability types (4-byte ASN affects AS_PATH parsing)
- `src/bgp/fsm.rs` — FSM emits UpdateReceived event, needs to route to RIB manager
- `src/session.rs` — peer_session_task drives FSM, will forward parsed UPDATEs to RIB manager
- `src/peer_manager.rs` — PeerManager/PeerEvent system for inter-task communication

### Established Patterns
- Tokio actor pattern (one task per peer, channels for communication)
- TDD: write tests first, then implementation
- `bytes` + `nom` for wire parsing
- `bitflags` for attribute flags

### Integration Points
- Session task → RIB manager via PeerEvent channel (new)
- RIB manager → Session tasks for outbound UPDATE generation (new)
- `UpdateMessage` struct needs to carry parsed path attributes

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase. Follow RFC 4271 §4.3 for UPDATE format, §9.1 for decision process. Reference Holo routing suite for Rust patterns.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
