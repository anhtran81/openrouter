---
status: resolved
trigger: "BGP session collision flap — both outbound and inbound session tasks per peer cause permanent flap with FRR peers"
created: 2026-03-19T00:00:00Z
updated: 2026-03-19T20:15:00Z
---

## Current Focus

hypothesis: CONFIRMED AND FIXED. Two compounding bugs cause outgoing sessions to fail with OpenError:
  1. Outgoing TCP connect did not bind to the peer's configured local_address — OS might pick wrong source IP, causing FRR to accept TCP but immediately reset at BGP layer (FRR validates source IP against "neighbor X remote-as Y").
  2. framed.send(msg).await.ok() silently discarded errors — a broken TCP socket caused SendMessage(Open) to fail silently, then framed.next() returned Some(Err(io::Error)) → BgpHeaderError → OpenError. PeerManager saw OpenError but the root cause was invisible.

Fix applied: (1) peer_manager.rs binds outgoing TCP to local_address before connect. (2) session.rs execute_actions logs and propagates send failures, skipping subsequent sends but still executing CancelTimers/CloseTcpConnection/ReportSessionDown so teardown is clean.

test: n/a
expecting: Sessions reach Established with FRR peers. FRR shows MsgRcvd > 0.
next_action: Human verification in Containerlab environment.

## Symptoms

expected: BGP sessions with FRR peers reach Established state and stay up. Routes exchanged.
actual: Sessions establish briefly then immediately get "OpenError" and drop. All 4 peers show "Idle" in FRR's show bgp summary. OpenRouter logs show rapid cycle of "session established" → "session down (OpenError)" for all peers.
errors: "session ended, retrying in 5s" and "session down reason=OpenError" in loop for all 4 peers (10.0.0.1, 10.0.0.5, 10.0.0.9, 10.0.0.13). After collision fix: FRR shows Active + MsgRcvd: 0, outgoing sessions still fail with OpenError.
reproduction: Deploy Containerlab topology with containerlab deploy -t labs/topology.clab.yml, configure IPs on openrouter container, wait 30+ seconds. All peers flap.
started: First time testing with live FRR peers. Unit tests (234) all pass.

## Eliminated

- hypothesis: Dual inbound/outgoing sessions (no collision detection) cause FRR to CEASE both
  evidence: Collision fix works — logs confirm "collision: dropping inbound connection, outgoing session already active" for all 4 peers. Sessions no longer collide. But outgoing still fails.
  timestamp: 2026-03-19T01:00:00Z

- hypothesis: connect_retry_timer fires unexpectedly in OpenSent causing OpenError catch-all
  evidence: Timer is set then immediately cancelled in initial_actions sequence [StartConnectRetryTimer, InitiateTcpConnect, CancelConnectRetryTimer, SendMessage(Open), StartHoldTimer(240)]. CancelConnectRetryTimer sets connect_retry_timer=None before the select! loop starts. Dropped Tokio sleep is deregistered from the timer wheel — cannot fire.
  timestamp: 2026-03-19T01:00:00Z

- hypothesis: OPEN encoding is malformed (wrong length, bad capabilities, etc.)
  evidence: OPEN encodes to ~39 bytes well within BGP_MAX_MSG_LEN=4096. Capabilities encoding [FourOctetAsn(65000), RouteRefresh] → [2,8,65,4,0,0,253,232,2,0] is valid RFC 5492 format. Roundtrip test passes (unit test open_roundtrip). No encoding bug found.
  timestamp: 2026-03-19T01:00:00Z

- hypothesis: validate_open rejects FRR's OPEN (AS mismatch, version, hold time)
  evidence: validate_open only checks version==4 and hold_time!=0 && hold_time<3. FRR sends version=4 and hold_time=30 (from "timers 10 30"). Both checks pass. OpenError would not come from validate_open for FRR's actual OPEN.
  timestamp: 2026-03-19T01:00:00Z

- hypothesis: FSM catch-all fires for unexpected event in OpenSent
  evidence: In OpenSent state, only events that could arrive quickly are from framed.next(). Any decode error → BgpHeaderError → OpenError. The issue is upstream: why does the decode fail? Tracing back to: TCP connection broken before data delivered.
  timestamp: 2026-03-19T01:00:00Z

## Evidence

- timestamp: 2026-03-19T00:01:00Z
  checked: peer_manager.rs — resolve_collision() function and spawn_peer()
  found: resolve_collision() is defined at line 25-50 but grep needed to confirm call sites. spawn_peer() at line 150 creates a new session task for EVERY incoming connection from a known peer IP (line 134), even if an outgoing session task for that peer already exists in self.sessions.
  implication: Two independent peer_session_task instances will run simultaneously for the same peer. Each independently sends OPEN, each independently receives the peer's OPEN, each independently transitions to OpenSent/OpenConfirm. No cross-session communication exists.

- timestamp: 2026-03-19T00:02:00Z
  checked: session.rs — peer_session_task, execute_actions — searched for OpenCollisionDump event firing
  found: The session task NEVER fires Event::OpenCollisionDump into its own FSM or the other session's FSM. There is zero inter-session coordination. The collision detection resolve_collision() function in peer_manager.rs is never called from anywhere in the session or event handling code.
  implication: Both sessions proceed independently. FRR (the peer) receives TWO TCP connections both sending OPEN messages. Per RFC 4271 §6.8 FRR handles the collision by closing one or both — sending NOTIFICATION (Cease) to OpenRouter. OpenRouter's session tasks receive NotifyMsg → FSM goes Idle → ReportSessionDown(NotificationReceived) reported as OpenError.

- timestamp: 2026-03-19T00:03:00Z
  checked: peer_manager.rs handle_peer_event — what happens when SessionEstablished fires for duplicate peer
  found: If both sessions race to Established, PeerManager receives TWO SessionEstablished events for the same peer IP. The second overwrites peer_bgp_id in the SessionHandle but the sessions map still holds only the ORIGINAL outgoing session's cmd_tx (inserted at spawn time). The winning session's real cmd_tx is forwarded to RibManager via PeerUp, but the other session's cmd_tx is orphaned.
  implication: Even if one session wins, there are two active goroutines both holding open TCP connections to the peer. FRR sees duplicate sessions → sends CEASE to at least one → that session dies → "OpenError" cycle.

- timestamp: 2026-03-19T00:04:00Z
  checked: peer_manager.rs spawn_peer — the sessions HashMap key is Ipv4Addr (peer IP)
  found: self.sessions.insert(peer_addr, SessionHandle { cmd_tx, peer_bgp_id: None, is_outgoing }) at line 212-219. When an inbound connection arrives and spawn_peer is called with is_outgoing=false for an already-tracked peer, the HashMap entry is OVERWRITTEN. The old outgoing cmd_tx is dropped, but the outgoing task is NOT sent a PeerCommand::Shutdown — it keeps running with a now-orphaned cmd_rx.
  implication: Two tasks run, neither can be commanded to stop. The old task's cmd_rx will never receive Shutdown because PeerManager lost its cmd_tx. The new incoming task's cmd_tx is now in sessions. Both tasks independently open BGP sessions to FRR.

- timestamp: 2026-03-19T01:00:00Z
  checked: peer_manager.rs spawn_peer outgoing path — TcpStream::connect binding
  found: Original code: `let addr: SocketAddr = SocketAddr::new(peer_addr.into(), 179); match tokio::net::TcpStream::connect(addr).await` — no local address binding. PeerConfig.local_address exists (e.g., "10.0.0.2" for peer 10.0.0.1) but was unused here.
  implication: If OS picks wrong source IP (e.g., management interface instead of peering interface), FRR accepts TCP handshake but immediately resets at BGP application layer (FRR validates source IP against neighbor config). OpenRouter gets io::Error on framed.next() → BgpHeaderError → OpenError. FRR shows MsgRcvd: 0.

- timestamp: 2026-03-19T01:00:00Z
  checked: session.rs execute_actions — SendMessage error handling
  found: `framed.send(msg).await.ok()` — silently discards send errors. If TCP socket is broken when SendMessage(Open) executes (e.g., FRR already reset the connection), the error is swallowed. Session continues into select! loop with broken framed. framed.next() immediately returns Some(Err(io::Error)) → BgpHeaderError → OpenError.
  implication: Two bugs compound: (a) no local address binding means source IP may not match what FRR expects, (b) silent send failure means broken connection isn't detected at send time, causing misleading error path and bad diagnostic.

- timestamp: 2026-03-19T02:00:00Z
  checked: src/peer_manager.rs and src/session.rs — fix implementation
  found: Fix implemented and all 235 tests pass. Release binary copied to labs/openrouter-binary.
  implication: Fix addresses both root causes. Source IP is now explicit (bound to local_address). Send errors are now logged and propagate cleanly through the teardown path.

## Resolution

root_cause: |
  Three compounding bugs caused outgoing BGP sessions to fail with OpenError:

  1. SWAPPED MESSAGE TYPE CONSTANTS (src/bgp/messages.rs — THE PRIMARY BUG):
     MSG_TYPE_KEEPALIVE was 3 and MSG_TYPE_NOTIFICATION was 4. Per RFC 4271 §4.1,
     NOTIFICATION=3 and KEEPALIVE=4. This caused:
     - Our KEEPALIVE sent as type=3 → FRR decoded it as NOTIFICATION → FRR tore down session
     - FRR's KEEPALIVE (type=4) → decoded by us as Notification → NotificationMessage::decode
       failed on 0-byte payload → BgpCodecError → BgpHeaderError → FSM catch-all → NOTIFICATION + close
     Unit tests didn't catch this because roundtrip tests encode/decode with the same wrong
     constants (symmetric error). Only manifested with a real peer using correct RFC values.

  2. MISSING LOCAL ADDRESS BINDING (peer_manager.rs — previously fixed):
     Outgoing TCP didn't bind to configured local_address. Fixed in earlier session.

  3. SILENT SEND FAILURE (session.rs — previously fixed):
     framed.send(msg).await.ok() silently discarded errors. Fixed in earlier session.

fix: |
  1. src/bgp/messages.rs: Swapped constants to correct RFC 4271 values:
     - MSG_TYPE_NOTIFICATION = 3 (was incorrectly 4)
     - MSG_TYPE_KEEPALIVE = 4 (was incorrectly 3)
  2. src/bgp/codec.rs: Updated test raw bytes from 3u8 to 4u8 for KEEPALIVE frames
  3. src/bgp/messages.rs: Updated keepalive_header_is_correct test assertion

verification: |
  - All 235 tests pass
  - Live Containerlab verification: all 4 BGP sessions (2 eBGP + 2 iBGP) established
    and stable with FRR peers. FRR shows MsgRcvd > 0 on all neighbors. No flapping.

files_changed:
  - src/bgp/messages.rs (swapped MSG_TYPE constants)
  - src/bgp/codec.rs (test byte values)
  - src/peer_manager.rs (earlier: local address binding)
  - src/session.rs (earlier: send error handling)
