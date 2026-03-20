# Phase 8: NETCONF/YANG Management Interface - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Provide a programmatic management interface for BGP configuration. Originally scoped as NETCONF/YANG (RFC 6241/RFC 7950), but research flagged this as the highest-risk component — no off-the-shelf Rust NETCONF server exists. Acceptable alternatives include gRPC via tonic (as RustyBGP does) or a simpler HTTP/JSON API if NETCONF proves unworkable.

Core requirement: apply configuration changes (add/remove peers, modify policy) without restarting the daemon or tearing down existing BGP sessions. Query operational state (BGP summary, RIB contents).

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion. Key constraints and flexibility:
- **NETCONF/YANG is preferred** but not mandatory if implementation cost is prohibitive
- **Acceptable fallback**: gRPC API via `tonic` (protobuf-based, well-supported in Rust)
- **Acceptable fallback 2**: HTTP/JSON REST API via `axum` or `warp` (simplest option)
- Management interface communicates with Router coordinator via typed command channels — never touches FSM or RIB state directly
- Config changes write to Config Store (Arc<RwLock<RouterConfig>>), then trigger soft reconfiguration
- Soft reconfiguration: replay Adj-RIB-In through new policy without tearing down sessions
- YANG model scope (if NETCONF chosen): peer configuration, route-map definitions, prefix lists — minimal v1 schema
- Operational state queries: BGP neighbor summary, Loc-RIB dump, Adj-RIB-In/Out per peer

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/config/types.rs` — RouterConfig (serde-deserializable, already covers all BGP config)
- `src/router.rs` — Router coordinator with event loop
- `src/rib/manager.rs` — RibManager with RibCommand channel
- `src/peer_manager.rs` — PeerManager with peer lifecycle management

### Integration Points
- Router event loop — add management command channel
- RibManager — add RibCommand::GetLocRib, RibCommand::GetAdjRibIn for queries
- PeerManager — add commands for dynamic peer add/remove
- Config Store — Arc<RwLock<RouterConfig>> for shared configuration

</code_context>

<specifics>
## Specific Ideas
- Research should determine whether to attempt NETCONF or fall back to gRPC/HTTP
- Start simple — get config apply + query working, then add YANG/NETCONF if feasible
</specifics>

<deferred>
## Deferred Ideas
- Full YANG model with libyang4 validation — v2 if gRPC chosen for v1
- NETCONF SSH transport — v2 (use TCP for v1 if NETCONF attempted)
</deferred>
