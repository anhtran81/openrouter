# Phase 13: TCP-MD5 Authentication - Context

**Gathered:** 2026-03-20
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase adds TCP-MD5 signature authentication (RFC 2385) to BGP sessions. Peers configured with a password will use TCP-MD5 on both outgoing and incoming connections. Peers without a password continue using plain TCP. Validated against FRR and BIRD in Containerlab.

</domain>

<decisions>
## Implementation Decisions

### Socket Implementation Strategy
- Use `socket2` crate for raw socket options (`setsockopt(TCP_MD5SIG)`) on Linux
- Single `socket2` listener with per-peer MD5 keys set via `setsockopt` before `accept()`
- Outgoing connections: build `socket2::Socket`, set `TCP_MD5SIG`, convert to `tokio::TcpStream`
- Peers without password use existing `tokio::TcpStream::connect` path unchanged — `socket2` only when password configured

### Configuration Design
- TOML field name: `password` — matches FRR (`neighbor X password Y`) and BIRD (`password "Y"`) convention
- Storage: `Option<String>` on `PeerConfig` — plaintext, consistent with FRR/BIRD
- Mixed auth topology supported — some peers with password, some without, on the same listener
- Validate at config load: non-empty string, max 80 bytes (Linux `TCP_MD5SIG` key length limit)

### Testing and Interop
- Unit tests for config parsing and socket option setting in isolation; integration tests for actual sessions
- FRR interop: Containerlab topology with `neighbor X password Y` on FRR side
- BIRD interop: Containerlab topology with `password "Y"` on BIRD side
- Negative test: verify TCP handshake fails (connection refused/timeout) when passwords don't match

### Claude's Discretion
No items deferred to Claude's discretion — all questions answered directly.

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `PeerConfig` struct in `src/config/types.rs` — add `password: Option<String>` field
- `peer_session_task` in `src/session.rs` — outgoing connection logic at line ~246
- `PeerManager::run` in `src/peer_manager.rs` — listener bind at line ~102

### Established Patterns
- Config: serde `#[serde(default)]` for optional fields on `PeerConfig`
- Connections: `tokio::TcpStream` for both listener and outgoing
- Testing: unit tests in-module, integration tests in `tests/` directory

### Integration Points
- `PeerConfig` — new `password` field
- `peer_manager.rs` line 102 — `TcpListener::bind` needs `socket2` replacement when any peer has a password
- `peer_manager.rs` line 246 — `TcpStream::connect` needs `socket2` path when peer has password
- `Cargo.toml` — add `socket2` dependency

</code_context>

<specifics>
## Specific Ideas

No specific requirements — open to standard approaches following RFC 2385 and Linux `TCP_MD5SIG` socket option.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
