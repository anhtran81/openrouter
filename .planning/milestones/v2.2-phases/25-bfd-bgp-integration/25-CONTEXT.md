# Phase 25: BFD + BGP Integration - Context

**Gathered:** 2026-03-23
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase implements BFD (Bidirectional Forwarding Detection) per RFC 5880 in asynchronous mode. BFD sessions monitor link liveness for BGP peers and trigger sub-second BGP teardown when a link fails. Includes CLI integration (`show bfd peers`) and Containerlab validation against FRR.

</domain>

<decisions>
## Implementation Decisions

### BFD Architecture & State Machine
- Independent `BfdManager` actor in `src/bfd/` — owns all BFD sessions, communicates with Router via channels. Not owned by PeerManager (per STATE.md design decision)
- Single UDP socket on port 3784, demux by source address. Use `socket2` for `IP_RECVTTL` ancillary data (TTL=255 validation per RFC 5881)
- `tokio::time::interval` per BFD session for TX, detection timer as `tokio::time::sleep` reset on each RX packet
- Create BFD session when BGP peer config has `bfd: true`. Destroy when peer removed or BFD disabled. State machine: AdminDown→Down→Init→Up

### BGP Integration & Failure Detection
- BfdManager sends `BfdEvent::Down(peer_addr)` to Router via channel. Router sends NOTIFICATION Cease subcode 10 (BFD Down, RFC 9384) via the peer's session actor
- Default timers: 300ms desired-min-tx, 300ms required-min-rx, detect-mult 3 → ~900ms detection time. Matches FRR defaults for interop
- Config syntax: `bfd = true` on PeerConfig (boolean). Fixed timers in v2.2. Per-peer timer profiles deferred (future BFD-06)
- When BGP peer is admin-down, BFD session goes to AdminDown state — no packets sent. Resumes when BGP re-enabled

### CLI & Observability
- `show bfd peers` output: table with LocalDisc, RemoteDisc, State, PeerAddr, TX/RX intervals, DetectMult, PacketsSent/Rcvd
- New gRPC RPC `GetBfdPeers` returning `BfdPeerState` messages. CLI calls this for `show bfd peers` (replaces Phase 24 stub)
- Containerlab validation: enable BFD on FRR peers, verify both sides show Up, simulate link failure via `ip link set down`, verify BGP tears down within 1 second
- Per-session counters: packets_sent, packets_received. Exposed in `show bfd peers`

### Claude's Discretion
- BFD discriminator generation strategy (random vs sequential)
- Exact log message format for BFD state transitions
- Whether to add `show bfd peers <addr>` for single-peer detail (beyond requirement)
- BFD packet wire format implementation details
- Error handling for socket2 `IP_RECVTTL` setup failures

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/session.rs` — BGP session actor pattern (channels, event loop) — model for BFD session design
- `src/management/commands.rs` — ManagementCommand enum for adding BfdEvent variant
- `src/bin/cli/display.rs` — `format_bfd_stub()` already exists, will be replaced with real formatter
- `src/bin/cli/commands.rs` — `show bfd peers` dispatch already routes to stub
- `proto/openrouter.proto` — needs GetBfdPeers RPC and BfdPeerState message
- `Cargo.toml` — `socket2` already present (used for TCP-MD5)

### Established Patterns
- Actor model: actors own state, communicate via channels (Router, PeerManager, RibManager pattern)
- gRPC management: proto → server handler → ManagementCommand → Router event loop
- Config types: PeerConfig in `src/config/types.rs` — add `bfd: bool` field
- CLI show commands: gRPC call → format function → print

### Integration Points
- `src/router.rs` — Router event loop needs BFD event handling (BfdEvent::Down → NOTIFICATION to peer)
- `src/config/types.rs` — PeerConfig needs `bfd: bool` field with serde
- `src/peer_manager.rs` — May need to forward admin-down events to BfdManager
- `proto/openrouter.proto` — New RPC and messages
- `src/bin/cli/display.rs` — Replace stub with real BFD formatter
- `src/bin/cli/commands.rs` — Wire `show bfd peers` to new gRPC RPC
- Containerlab topology — FRR config needs BFD enabled

</code_context>

<specifics>
## Specific Ideas

- RFC 5880 state machine is well-defined: AdminDown(0), Down(1), Init(2), Up(3)
- RFC 5881 specifies single-hop BFD: TTL=255, source port 49152-65535, dest port 3784
- RFC 9384 subcode 10 is the BFD Down cease subcode for NOTIFICATION
- STATE.md notes: "BFD TTL receive validation may require `socket2` for `IP_RECVTTL` ancillary data"
- FRR BFD defaults: min-tx 300ms, min-rx 300ms, detect-mult 3

</specifics>

<deferred>
## Deferred Ideas

- BFD echo mode (BFD-06) — requires kernel forwarding path integration
- BFD multihop (BFD-07, RFC 5883) — port 4784, different TTL rules
- BFD strict-mode (BFD-08) — IETF draft, not RFC yet
- Per-peer BFD timer profiles (CLI-10) — named profile objects for future

</deferred>
