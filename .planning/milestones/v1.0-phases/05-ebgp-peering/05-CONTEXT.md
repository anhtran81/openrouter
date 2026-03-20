# Phase 5: eBGP Peering - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Implement eBGP-specific route processing: AS_PATH prepending (own AS added to outbound advertisements), NEXT_HOP set to local interface address for eBGP peers, multiple simultaneous eBGP sessions operating independently. Wire the outbound UPDATE generation pipeline so RibManager sends route updates back to peer session tasks. Validate multi-peer eBGP in Containerlab with two FRR peers.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints:
- AS_PATH prepending: own AS prepended to AS_SEQUENCE on eBGP outbound only (not iBGP)
- NEXT_HOP: set to local interface address for eBGP (peer sees our address as next-hop)
- Outbound UPDATE generation: RibManager builds outbound UPDATEs from Adj-RIB-Out and sends via PeerCommand channel to session tasks
- Session tasks encode and send outbound UPDATEs via existing BgpCodec/Framed
- Multiple peers: each eBGP session independent (already architected with actor-per-peer)
- TTL=1 for eBGP peers (default eBGP behavior)

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/session.rs` — peer_session_task already handles PeerCommand channel
- `src/rib/manager.rs` — RibManager with Adj-RIB-Out populated, peer_senders map
- `src/bgp/update.rs` — encode_update() for outbound UPDATE generation
- `src/bgp/attributes.rs` — PathAttribute::AsPath for AS_PATH manipulation
- `src/rib/types.rs` — Route with RouteSource (eBGP/iBGP distinction)

### Established Patterns
- PeerCommand enum for session→rib and rib→session communication
- encode_update() for wire-format generation
- RouteSource::is_ebgp() for eBGP/iBGP discrimination

### Integration Points
- RibManager → session tasks via PeerCommand::SendUpdate
- Session task encode + send outbound UPDATEs
- AS_PATH prepend in outbound pipeline (before Adj-RIB-Out or during UPDATE generation)
- NEXT_HOP rewrite for eBGP outbound

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase.

</specifics>

<deferred>
## Deferred Ideas

- eBGP multihop (TTL > 1) — v1.x
- TCP MD5 authentication — v1.x

</deferred>
