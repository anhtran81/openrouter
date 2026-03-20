# Phase 11: Capability Tracking and Session State - Context

**Gathered:** 2026-03-20
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase makes each BGP session track what the peer actually negotiated — Route Refresh support, 4-byte ASN support, and hold time — so that per-session encoding decisions and operational queries reflect real negotiated state rather than assumptions. Also adds configurable connect-retry interval and always-compare-med MED comparison across different ASes.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. RFCs and protocol conventions define behavior:
- Per-session capability storage from OPEN message negotiation (already partially wired in Phase 10 via `peer_is_4byte`)
- Negotiated hold time exposed via gRPC GetOperationalState response
- Route Refresh capability gating — only send ROUTE-REFRESH to peers that advertised capability code 2
- Configurable connect-retry interval per peer (RFC 4271 §8.2.2 ConnectRetryTimer)
- Always-compare-med option for MED comparison across different origin ASes (RFC 4271 §9.1.2.2 step d)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `PeerInfo.peer_is_4byte: bool` added in Phase 10 — already tracks 4-byte ASN capability
- `Capability` enum in session.rs for OPEN message capability parsing
- `PeerState` / session management in `src/session.rs`
- gRPC service in `src/management/grpc.rs` for GetOperationalState
- `BgpConfig` / peer configuration in `src/config.rs`
- Decision process in `src/rib/decision.rs` with existing MED comparison step

### Established Patterns
- Capabilities parsed from OPEN in session.rs, stored on peer state
- gRPC responses built from peer state queries
- Per-peer config fields in BgpConfig with defaults
- Decision process as ordered step functions

### Integration Points
- `session.rs` — expand capability tracking from OPEN negotiation
- `src/management/grpc.rs` — add negotiated hold time to GetOperationalState
- `src/config.rs` — add connect_retry_interval and always_compare_med fields
- `src/rib/decision.rs` — modify MED comparison for always-compare-med
- Phase 12 dependency — Route Refresh gating needed before implementing Route Refresh lifecycle

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase following RFC specifications.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
