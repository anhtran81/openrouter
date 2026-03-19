# Phase 1: BGP Types, Codec, and FSM - Research

**Researched:** 2026-03-19
**Domain:** Rust BGP-4 wire types, cancel-safe codec, RFC 4271 §8 finite state machine
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
All implementation choices are at Claude's discretion — pure infrastructure phase. Key architectural constraints from research:
- Use `tokio_util::codec::Framed` with custom `BgpCodec` from day one (Pitfall 7: cancel-safe framing)
- Implement FSM as exhaustive `match (state, event) -> (state, Vec<Action>)` (Pitfall 3: incomplete FSM)
- Use `bytes` + `nom` + `bitflags` for wire parsing
- Use `tokio` 1.48+ as async runtime
- Silently ignore unknown capabilities per RFC 5492 (Pitfall 12)
- Negotiate hold timer to minimum of both peers' values (Pitfall 13)
- Use Holo routing suite as primary code reference (do not copy)

### Claude's Discretion
All implementation choices not listed above are at Claude's discretion. This is a greenfield infrastructure phase with no prior code.

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| SES-01 | Router establishes BGP session with FRR peer (full FSM: Idle → Established) | RFC 4271 §8.2.2 FSM table; exhaustive `match (state, event)` pattern; Holo reference |
| SES-02 | Router handles all 4 BGP message types (OPEN, UPDATE, KEEPALIVE, NOTIFICATION) | BGP wire format §4; `bytes` + `nom` codec; `tokio_util::codec::Framed` |
| SES-03 | Router negotiates capabilities in OPEN message (RFC 5492) | RFC 5492 §4; unknown capabilities silently ignored; capability parsing in OPEN optional parameters |
| SES-04 | Router advertises and handles 4-byte ASN capability (RFC 6793) | RFC 6793; Capability Code 65; always advertised in OPEN even with 2-byte test ASNs |
| SES-05 | Router negotiates hold timer to minimum of both peers' values | RFC 4271 §4.2; `negotiated_hold_time = min(local, peer)` computed in OpenSent state |
| SES-06 | Router sends KEEPALIVE at 1/3 negotiated hold time | RFC 4271 §8.2.2; `keepalive_interval = negotiated_hold_time / 3`; `tokio::time::interval` |
| SES-07 | Router tears down session with NOTIFICATION on hold timer expiry | RFC 4271 §8.2.2; Hold Timer Expired error code 4; FSM transitions to Idle |
| SES-08 | Router handles connection collision detection (RFC 4271 §6.8) | RFC 4271 §6.8; compare BGP Identifiers; higher-valued ID wins; CEASE on loser |
| SES-09 | Router implements SendHoldTimer (RFC 9687) | RFC 9687; 2x negotiated HoldTime default; transitions to Idle on expiry |
| SES-10 | Router supports multiple simultaneous BGP peers | Actor-per-peer pattern; one Tokio task per peer; isolated channels; Peer Manager |
| SES-11 | Router uses cancel-safe message framing (tokio_util::codec::Framed) | `tokio_util::codec::Decoder/Encoder`; `Framed<TcpStream, BgpCodec>`; cancel-safe by design |
| TST-01 | Unit tests cover BGP FSM state transitions exhaustively | `#[test]` (no async needed); test every (state, event) pair from RFC §8.2.2; 28 events × 6 states |
</phase_requirements>

---

## Summary

Phase 1 builds the BGP-4 protocol foundation that all subsequent phases depend on. The deliverables are: (1) wire types for all four message types with a cancel-safe `Framed` codec, (2) a complete 6-state FSM as an exhaustive Rust `match` on `(state, event)` tuples, and (3) a Tokio actor-per-peer session task connecting the codec and FSM. The phase ends with a BGP session reaching `Established` with an FRR peer in Containerlab.

This phase has HIGH confidence because the specification is entirely in RFC 4271 §8 (FSM), RFC 5492 (capabilities), RFC 6793 (4-byte ASN), RFC 6608 (FSM error subcodes), and RFC 9687 (SendHoldTimer). The Holo routing suite provides a Rust reference for all patterns. The primary risk is not design uncertainty but completeness: RFC 4271 §8 defines 28 events across 6 states, and every combination must have an explicit arm or the session will silently corrupt under error conditions.

Two architectural choices are non-negotiable and must be made before writing the first line of code: (1) `tokio_util::codec::Framed` as the framing layer — switching away later requires a full I/O layer rewrite, and (2) FSM as exhaustive `match (state, event)` — retrofitting completeness after building with `if/else` chains is expensive and error-prone.

**Primary recommendation:** Build types first (no async), FSM second (no I/O, pure state), then wire the session task last. This sequence ensures every component is independently unit-testable before the async glue is added.

---

## Standard Stack

### Core (Phase 1 crates)

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tokio | 1.48+ | Async runtime, TCP, timers, channels | Only serious option for async Rust BGP; used by Holo, RustyBGP; native `select!` for peer loop |
| tokio-util | 0.7.x | `Framed<TcpStream, BgpCodec>` codec framing | Sole correct solution for cancel-safe BGP message framing (Pitfall 7); built-in `BytesMut` accumulation |
| bytes | 1.x | `BytesMut` / `Bytes` zero-copy buffers | Wire codec input/output; used by `tokio-util` codec trait; confirmed in Holo Cargo.toml |
| nom | 7.x | Binary parser combinators for BGP messages | BGP OPEN optional parameters and UPDATE path attributes have complex nested structure; `nom` is zero-copy and composable |
| bitflags | 2.x | BGP path attribute flag fields | 8-bit flag byte in every path attribute header; `bitflags!` produces a type-safe struct mapping exactly to wire format |
| thiserror | 2.x | `BgpParseError`, `SessionError` typed errors | Protocol library code needs typed errors for pattern-match in FSM; never `anyhow` in the `bgp/` module |
| tracing | 0.1.x | Structured async-aware logging | Associates log events with peer task (peer IP + state); essential for multi-peer debugging |
| tracing-subscriber | 0.3.x | Log output formatting with env-filter | `RUST_LOG=openrouter=debug` filtering; companion to `tracing` |
| anyhow | 2.x | Error context in `main.rs` / config loading | Application boundary code only; not in `bgp/` or `rib/` modules |
| serde | 1.x | `RouterConfig`, `PeerConfig` deserialization | Configuration loading from TOML; derive macros |
| toml | 0.8.x | Static configuration file parsing | Idiomatic Rust config format; BGP peer config maps naturally to TOML tables |
| clap | 4.x | CLI flags: `--config`, `--log-level` | Standard Rust CLI; derive API |

### Dev/Test

| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| tokio (test-util feature) | 1.48+ | `#[tokio::test]`, paused-time testing | Async integration tests of the session task without real TCP |
| mockall | 0.12.x | Mock trait implementations | Mock `TcpStream` and `FibInterface` in FSM/session unit tests |

### Alternatives Considered

| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| tokio-util `Framed` | Manual `BytesMut` in `select!` | Manual approach is cancel-unsafe; partial-message state lost on branch pre-emption; architectural debt requiring I/O layer rewrite to fix |
| `nom` | Manual `&[u8]` indexing | Manual indexing is error-prone, verbose, requires hand-written bounds checks everywhere; `nom` provides composability and tested error handling |
| `bitflags` | `u8` constants | `u8` constants compile fine but lose type safety; `bitflags!` prevents combining flags from different fields |
| `thiserror` | `anyhow` in `bgp/` | `anyhow` erases error type; protocol code needs typed errors for FSM decision on error subcode selection |

**Installation (Phase 1 additions to workspace Cargo.toml):**
```toml
[dependencies]
tokio = { version = "1", features = ["full"] }
tokio-util = { version = "0.7", features = ["codec"] }
bytes = "1"
nom = "7"
bitflags = "2"
thiserror = "2"
anyhow = "2"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
serde = { version = "1", features = ["derive"] }
toml = "0.8"
clap = { version = "4", features = ["derive"] }

[dev-dependencies]
tokio = { version = "1", features = ["test-util"] }
mockall = "0.12"
```

**Version note:** Versions confirmed against STACK.md research (March 2026). Network access was unavailable at research time to re-verify against crates.io. Run `cargo search <crate>` or check crates.io before pinning exact versions.

---

## Architecture Patterns

### Recommended Module Structure (Phase 1 scope)

```
openrouter/
├── Cargo.toml                    # workspace root
└── src/
    ├── main.rs                   # spawn Peer Manager, load config, init tracing
    ├── router.rs                 # top-level coordinator: wires Peer Manager + channels
    ├── config/
    │   ├── mod.rs
    │   └── types.rs              # RouterConfig, PeerConfig (serde-deserializable)
    ├── bgp/
    │   ├── mod.rs
    │   ├── messages.rs           # BgpMessage enum + OPEN/UPDATE/KEEPALIVE/NOTIFICATION structs
    │   ├── codec.rs              # BgpCodec: Decoder + Encoder for tokio_util::codec::Framed
    │   ├── capabilities.rs       # Capability type, 4-byte ASN cap, unknown-cap ignore
    │   ├── fsm.rs                # 6-state FSM: State enum, Event enum, Action enum, Fsm::handle()
    │   └── timer.rs              # HoldTimer, KeepaliveTimer, ConnectRetryTimer, SendHoldTimer
    ├── session.rs                # Tokio task: Framed<TcpStream, BgpCodec> + select! loop
    └── peer_manager.rs           # spawn/restart peer tasks; TcpListener on port 179
```

Phase 2 adds `bgp/attributes.rs`, `rib/`, `decision/`. Phase 1 creates the workspace scaffold and fills only `bgp/` and `session.rs`.

### Pattern 1: BgpCodec with tokio_util::codec::Framed

**What:** Implement `tokio_util::codec::Decoder` and `Encoder` on a `BgpCodec` struct. Wire it with `Framed<TcpStream, BgpCodec>` in the session task. All message reads go through `framed.next().await`, all writes through `framed.send(msg).await`. The `BytesMut` accumulation buffer lives inside `Framed` — it survives `tokio::select!` cancellation because it is owned by `Framed`, not by a local variable in a `select!` arm.

**Why:** Eliminates cancel-unsafe partial-read bugs. BGP uses length-prefixed framing (19-byte marker + 2-byte length + type). The `Decoder` reads the fixed header first; if insufficient bytes are available it returns `Ok(None)` and Tokio re-drives the future with more bytes without losing state.

**Example:**
```rust
// Source: tokio_util::codec docs — https://docs.rs/tokio-util/latest/tokio_util/codec/index.html
use tokio_util::codec::{Decoder, Encoder, Framed};
use bytes::{BytesMut, BufMut, Buf};

const BGP_MARKER: [u8; 16] = [0xFF; 16];
const BGP_HEADER_LEN: usize = 19; // 16 marker + 2 length + 1 type

pub struct BgpCodec;

impl Decoder for BgpCodec {
    type Item = BgpMessage;
    type Error = BgpCodecError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<BgpMessage>, BgpCodecError> {
        // Need at least the fixed header
        if src.len() < BGP_HEADER_LEN {
            src.reserve(BGP_HEADER_LEN);
            return Ok(None);
        }
        // Validate marker
        if &src[..16] != &BGP_MARKER {
            return Err(BgpCodecError::InvalidMarker);
        }
        let msg_len = u16::from_be_bytes([src[16], src[17]]) as usize;
        if msg_len < BGP_HEADER_LEN || msg_len > 4096 {
            return Err(BgpCodecError::InvalidLength(msg_len));
        }
        // Not enough bytes for full message yet
        if src.len() < msg_len {
            src.reserve(msg_len - src.len());
            return Ok(None);
        }
        // Consume the full message
        let frame = src.split_to(msg_len);
        let msg_type = frame[18];
        let payload = &frame[BGP_HEADER_LEN..];
        Ok(Some(BgpMessage::parse(msg_type, payload)?))
    }
}
```

### Pattern 2: Exhaustive FSM as match (state, event)

**What:** The FSM is a pure state machine. `Fsm::handle(event: Event) -> Vec<Action>` takes an event, matches on `(&self.state, event)`, updates `self.state`, and returns a list of actions to perform. Actions are data (enums), not function calls — the session task executes them against the socket, timers, and channels. The FSM has no I/O.

**Why:** An exhaustive Rust `match` enforces at compile time that every `(State, Event)` combination has a handler. Adding a new state or event without handling all combinations causes a compile error. FSM has no I/O so it is unit-testable with `#[test]` — no Tokio runtime needed.

**RFC 4271 §8 event mapping (the 28 events):**

| Event # | Name | When Generated |
|---------|------|----------------|
| 1 | ManualStart | Admin command |
| 2 | ManualStop | Admin command |
| 3 | AutomaticStart | On startup (AutoStart timer) |
| 8 | AutomaticStop | On peer restart / admin |
| 9 | ConnectRetryTimer_Expires | ConnectRetry timer fires |
| 10 | HoldTimer_Expires | Hold timer fires |
| 11 | KeepaliveTimer_Expires | Keepalive timer fires |
| 13 | TcpConnection_Valid | TCP SYN received from whitelisted address |
| 14 | Tcp_CR_Invalid | TCP SYN from unknown address |
| 15 | Tcp_CR_Acked | Active TCP connect() succeeded |
| 16 | TcpConnectionFails | TCP connect() failed |
| 17 | BGPOpen | Valid OPEN message received |
| 18 | BGPOpen_with_DelayOpenTimer_running | (not needed without DelayOpenTimer) |
| 19 | BGPHeaderErr | Header parse error |
| 20 | BGPOpenMsgErr | OPEN content error |
| 21 | OpenCollisionDump | Collision: this connection is the loser |
| 22 | NotifMsgVerErr | NOTIFICATION with version error |
| 23 | NotifMsg | Any other NOTIFICATION received |
| 24 | KeepAliveMsg | Valid KEEPALIVE received |
| 25 | UpdateMsg | Valid UPDATE received |
| 26 | UpdateMsgErr | UPDATE parse error |

For Phase 1 (no DelayOpenTimer), events 5, 6, 7, 12, 18 from RFC §8.1 can be collapsed. The initial implementation MUST handle the full set of RFC §8.2.2 transitions for the selected subset.

**Example:**
```rust
// Source: RFC 4271 §8.2.2 — https://www.rfc-editor.org/rfc/rfc4271#section-8.2.2
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Connect,
    Active,
    OpenSent,
    OpenConfirm,
    Established,
}

#[derive(Debug)]
pub enum Event {
    AutomaticStart,
    ManualStop,
    ConnectRetryTimerExpired,
    HoldTimerExpired,
    KeepaliveTimerExpired,
    TcpConnectionEstablished,   // active connect succeeded
    TcpConnectionFails,
    TcpConnectionValid,         // passive: SYN from whitelisted peer
    BgpOpen(OpenMessage),
    BgpHeaderError(NotificationMessage),
    BgpOpenError(NotificationMessage),
    NotifyMsg(NotificationMessage),
    KeepaliveMsg,
    UpdateMsg,                  // parsed separately in Phase 2; Phase 1 just resets hold timer
    OpenCollisionDump,
    SendHoldTimerExpired,
}

#[derive(Debug)]
pub enum Action {
    InitiateTcpConnect(SocketAddr),
    SendMessage(BgpMessage),
    StartConnectRetryTimer,
    CancelConnectRetryTimer,
    StartHoldTimer(Duration),
    ResetHoldTimer,
    StartKeepaliveTimer(Duration),
    StartSendHoldTimer(Duration),
    ResetSendHoldTimer,
    CancelTimers,
    CloseTcpConnection,
    ReportSessionEstablished { negotiated_hold_time: Duration, peer_open: OpenMessage },
    ReportSessionDown(SessionDownReason),
}

pub struct Fsm {
    pub state: State,
    local_as: u32,
    local_bgp_id: Ipv4Addr,
    configured_hold_time: Duration,
    pub negotiated_hold_time: Duration,
    peer_bgp_id: Option<Ipv4Addr>,
    peer_addr: SocketAddr,
}

impl Fsm {
    pub fn handle(&mut self, event: Event) -> Vec<Action> {
        use State::*;
        use Event::*;
        match (&self.state, event) {
            (Idle, AutomaticStart) => {
                self.state = Connect;
                vec![
                    Action::StartConnectRetryTimer,
                    Action::InitiateTcpConnect(self.peer_addr),
                ]
            }
            (Connect, TcpConnectionEstablished) => {
                self.state = OpenSent;
                let open = self.build_open();
                vec![
                    Action::CancelConnectRetryTimer,
                    Action::SendMessage(BgpMessage::Open(open)),
                    Action::StartHoldTimer(Duration::from_secs(240)), // large initial value
                ]
            }
            (OpenSent, BgpOpen(msg)) => {
                match self.validate_open(&msg) {
                    Err(notif) => {
                        self.state = Idle;
                        vec![Action::SendMessage(BgpMessage::Notification(notif)),
                             Action::CloseTcpConnection, Action::CancelTimers]
                    }
                    Ok(()) => {
                        self.negotiated_hold_time = std::cmp::min(
                            self.configured_hold_time,
                            Duration::from_secs(msg.hold_time as u64),
                        );
                        self.peer_bgp_id = Some(msg.bgp_id);
                        self.state = OpenConfirm;
                        let mut actions = vec![
                            Action::SendMessage(BgpMessage::Keepalive),
                            Action::StartHoldTimer(self.negotiated_hold_time),
                        ];
                        if self.negotiated_hold_time > Duration::ZERO {
                            actions.push(Action::StartKeepaliveTimer(
                                self.negotiated_hold_time / 3,
                            ));
                        }
                        actions
                    }
                }
            }
            (OpenConfirm, KeepaliveMsg) => {
                self.state = Established;
                vec![
                    Action::ResetHoldTimer,
                    Action::StartSendHoldTimer(self.send_hold_timer_value()),
                    Action::ReportSessionEstablished {
                        negotiated_hold_time: self.negotiated_hold_time,
                        peer_open: /* stored from OpenSent */ todo!(),
                    },
                ]
            }
            (Established, HoldTimerExpired) => {
                self.state = Idle;
                let notif = NotificationMessage::hold_timer_expired();
                vec![
                    Action::SendMessage(BgpMessage::Notification(notif)),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::HoldTimerExpired),
                ]
            }
            (Established, SendHoldTimerExpired) => {
                self.state = Idle;
                // RFC 9687: send NOTIFICATION with code 8 (Send Hold Timer Expired)
                let notif = NotificationMessage::send_hold_timer_expired();
                vec![
                    Action::SendMessage(BgpMessage::Notification(notif)),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::SendHoldTimerExpired),
                ]
            }
            // Every unhandled (state, event) combination must be explicit:
            (_, ManualStop) => {
                let was_connected = !matches!(self.state, Idle);
                self.state = Idle;
                let mut actions = vec![Action::CancelTimers, Action::CloseTcpConnection];
                if was_connected {
                    actions.insert(0, Action::SendMessage(BgpMessage::Notification(
                        NotificationMessage::cease()
                    )));
                }
                actions.push(Action::ReportSessionDown(SessionDownReason::ManualStop));
                actions
            }
            // ... all other (state, event) combinations must be present
            (state, event) => {
                // RFC 4271 §8.2.2: unrecognised events in non-relevant states
                // generate FSM error NOTIFICATION with RFC 6608 subcode
                tracing::warn!(?state, ?event, "unexpected FSM event");
                vec![] // or send FSM error NOTIFICATION depending on state
            }
        }
    }
}
```

### Pattern 3: Peer Session Task (Tokio Actor)

**What:** A Tokio task owns the `Framed<TcpStream, BgpCodec>` and drives the FSM. It `select!`s on: (a) incoming BGP messages from `framed.next()`, (b) timer expiries, (c) commands from the Peer Manager / RIB Manager. On each message received, it generates an FSM event; on timer expiry, it generates the corresponding timer event; on command, it applies it. `framed.next()` is cancel-safe because `Framed` owns the `BytesMut` buffer.

**Why:** One task per peer means a hold timer expiry on peer A cannot delay processing for peer B. Channel isolation ensures peer A's task failure (panic) is detected by the Peer Manager via channel close, without affecting other peers.

```rust
// Source: Alice Ryhl "Actors with Tokio" — https://ryhl.io/blog/actors-with-tokio/
async fn peer_session_task(
    config: PeerConfig,
    stream: TcpStream,
    rib_tx: mpsc::Sender<PeerEvent>,
    mut cmd_rx: mpsc::Receiver<PeerCommand>,
) {
    let mut framed = Framed::new(stream, BgpCodec::new());
    let mut fsm = Fsm::new(&config);
    let mut hold_timer: Option<tokio::time::Sleep> = None;
    let mut keepalive_timer: Option<tokio::time::Interval> = None;
    let mut send_hold_timer: Option<tokio::time::Sleep> = None;

    // Initiate: generate AutomaticStart
    let actions = fsm.handle(Event::AutomaticStart);
    execute_actions(actions, &mut framed, &mut hold_timer, &mut keepalive_timer,
                    &mut send_hold_timer, &rib_tx, &config).await;

    loop {
        let hold_deadline = hold_timer.as_mut().map(|s| s.as_mut());
        let send_hold_deadline = send_hold_timer.as_mut().map(|s| s.as_mut());

        tokio::select! {
            // BGP messages from peer — cancel-safe because Framed owns the buffer
            result = framed.next() => {
                match result {
                    Some(Ok(msg)) => {
                        let event = msg_to_event(msg);
                        let actions = fsm.handle(event);
                        execute_actions(actions, &mut framed, &mut hold_timer,
                            &mut keepalive_timer, &mut send_hold_timer, &rib_tx, &config).await;
                    }
                    Some(Err(e)) => {
                        let event = codec_error_to_event(e);
                        let actions = fsm.handle(event);
                        execute_actions(actions, &mut framed, &mut hold_timer,
                            &mut keepalive_timer, &mut send_hold_timer, &rib_tx, &config).await;
                        break;
                    }
                    None => break, // TCP EOF
                }
            }
            // Hold timer expiry
            Some(_) = hold_deadline => {
                let actions = fsm.handle(Event::HoldTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer, &rib_tx, &config).await;
                break;
            }
            // Keepalive interval tick
            Some(_) = keepalive_timer.as_mut().map(|t| t.tick()),
                if keepalive_timer.is_some() => {
                let actions = fsm.handle(Event::KeepaliveTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer, &rib_tx, &config).await;
            }
            // SendHoldTimer expiry (RFC 9687)
            Some(_) = send_hold_deadline => {
                let actions = fsm.handle(Event::SendHoldTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer, &rib_tx, &config).await;
                break;
            }
            // Admin commands from Peer Manager / RIB Manager
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(PeerCommand::Shutdown) | None => break,
                    Some(PeerCommand::SendUpdate(update)) => {
                        framed.send(BgpMessage::Update(update)).await.ok();
                        // Reset SendHoldTimer on successful send
                        if let Some(ref mut t) = send_hold_timer {
                            // restart
                        }
                    }
                }
            }
        }
    }
}
```

### Pattern 4: Capabilities Negotiation (RFC 5492)

**What:** Capabilities are TLV-encoded in the OPEN message's Optional Parameters field (type 2 = Capabilities). Each capability has a code byte, length byte, and variable data. The parser MUST silently skip unknown capability codes. Only reject if a required capability is explicitly absent.

**Required capabilities to advertise in every OPEN:**
- Code 65 — 4-Octet AS Number (RFC 6793): 4-byte value = local AS
- Code 2 — Route Refresh (RFC 2918): 0-byte data

**Capabilities FRR sends that we must not reject (silent ignore):**
- Code 64 — Graceful Restart (RFC 4724)
- Code 69 — Add-Path (RFC 7911)
- Code 71 — Enhanced Route Refresh
- Any unknown code: log at DEBUG, skip

```rust
// Source: RFC 5492 §4 — https://datatracker.ietf.org/doc/html/rfc5492#section-4
fn parse_capabilities(mut data: &[u8]) -> Result<Vec<Capability>, BgpParseError> {
    let mut caps = Vec::new();
    while !data.is_empty() {
        let code = *data.first().ok_or(BgpParseError::Truncated)?;
        let len = *data.get(1).ok_or(BgpParseError::Truncated)? as usize;
        let value = data.get(2..2 + len).ok_or(BgpParseError::Truncated)?;
        match code {
            65 => caps.push(Capability::FourOctetAsn(
                u32::from_be_bytes(value.try_into().map_err(|_| BgpParseError::Truncated)?)
            )),
            2 => caps.push(Capability::RouteRefresh),
            unknown => {
                tracing::debug!(code = unknown, "ignoring unknown BGP capability");
                // RFC 5492: MUST NOT send NOTIFICATION for unknown capabilities
            }
        }
        data = &data[2 + len..];
    }
    Ok(caps)
}
```

### Pattern 5: Connection Collision Detection (RFC 4271 §6.8)

**What:** When both sides initiate TCP simultaneously, two connections exist in `OpenConfirm` state. On receiving an OPEN with a BGP Identifier different from the one expected, compare BGP Identifiers. The higher value wins. The losing connection sends CEASE NOTIFICATION and transitions to Idle.

**Tokio coordination:** The Peer Manager tracks all connections per peer address. When a second connection for the same peer reaches `OpenConfirm` (the OPEN has been received), the Peer Manager compares BGP Identifiers and sends `OpenCollisionDump` to the losing session task, which triggers the FSM to send CEASE and close.

```rust
// RFC 4271 §6.8 — https://www.rfc-editor.org/rfc/rfc4271#section-6.8
fn resolve_collision(
    local_bgp_id: Ipv4Addr,
    peer_bgp_id: Ipv4Addr,
    connection_is_outgoing: bool,
) -> CollisionOutcome {
    // Higher BGP Identifier wins
    if local_bgp_id > peer_bgp_id {
        // Keep the connection initiated by us (outgoing wins)
        if connection_is_outgoing {
            CollisionOutcome::KeepThis
        } else {
            CollisionOutcome::DumpThis
        }
    } else {
        if connection_is_outgoing {
            CollisionOutcome::DumpThis
        } else {
            CollisionOutcome::KeepThis
        }
    }
}
```

### Pattern 6: SendHoldTimer (RFC 9687)

**What:** A second hold timer that tracks outbound sends, not inbound receives. Started when the session reaches `Established`. Reset on every successful BGP message send. If it fires, it means TCP backpressure has prevented sends for too long — the peer's receive window is full and the session is effectively dead. Action: send NOTIFICATION (code 8 = Send Hold Timer Expired) and transition to Idle.

**Default value:** `max(8 * 60, 2 * negotiated_hold_time)` per RFC 9687 §4.3.

```rust
// RFC 9687 §4 — https://www.rfc-editor.org/rfc/rfc9687
fn send_hold_timer_duration(negotiated_hold_time: Duration) -> Duration {
    let min_value = Duration::from_secs(8 * 60); // 8 minutes
    let double_hold = negotiated_hold_time * 2;
    std::cmp::max(min_value, double_hold)
}
```

### Anti-Patterns to Avoid

- **FSM with `if/else` chains:** Missing a `(state, event)` combination silently does nothing. Use exhaustive `match` so the compiler enforces completeness.
- **Partial-read buffer in `select!` arm:** Any state stored in a local variable inside a `select!` arm is discarded when another branch fires. All framing state lives in `Framed`'s internal `BytesMut`.
- **Sending NOTIFICATION after closing TCP:** RFC 4271 requires NOTIFICATION before close. Always `framed.send(notif).await` first, then `shutdown`.
- **Rejecting unknown capabilities:** RFC 5492 requires silent ignore. Rejecting causes FRR sessions to fail immediately.
- **Using configured hold time for keepalive interval:** After OPEN exchange, use `negotiated_hold_time / 3` (not `local_hold_time / 3`).
- **Hold timer as OS thread sleep:** `tokio::time::sleep_until` within the peer task; not `std::thread::sleep` in a spawned OS thread.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Cancel-safe message framing with partial-read buffering | Custom `BytesMut` buffer management inside `select!` | `tokio_util::codec::Framed` | Framed's internal buffer survives `select!` cancellation; hand-rolled buffers silently drop partial messages (Pitfall 7) |
| BGP binary protocol parser | Manual `&[u8]` indexing with pointer arithmetic | `nom` parser combinators | `nom` forces explicit bounds checking; composable; zero-copy; hand-rolled parsers reliably miss length-overflow edge cases (Pitfall 2) |
| Bit-flag types for attribute flags | `const u8` bitmask constants | `bitflags!` macro | Type safety; prevents combining flags from different fields; direct mapping to wire byte |
| Async timers (hold, keepalive, ConnectRetry, SendHold) | OS threads with `sleep()` | `tokio::time::sleep_until` + `tokio::time::interval` | OS threads (8MB stack each) do not scale to many peers; Tokio timers cancel cleanly when the future is dropped |

**Key insight:** The hard part of a BGP codec is not encoding/decoding individual fields — it is managing the accumulation buffer correctly across `select!` cancellations. `tokio_util::codec::Framed` is the entire solution to this problem.

---

## Common Pitfalls

### Pitfall 1: Incomplete FSM (Phase 1 critical)
**What goes wrong:** Happy-path-only FSM ignores unexpected events. Receiving a KEEPALIVE in `OpenSent` goes unhandled instead of triggering NOTIFICATION with FSM Error subcode.
**Why it happens:** Error transitions require deliberately sending malformed state machine sequences; easy to skip.
**How to avoid:** Implement as exhaustive `match (state, event)`. Every arm is explicit. RFC 6608 error subcodes for unexpected messages in `OpenSent`, `OpenConfirm`, `Established`.
**Warning signs:** FSM implemented as `if/else`; no test cases for wrong-message-in-state.

### Pitfall 2: Cancel-Unsafe Framing (Phase 1 critical)
**What goes wrong:** Partial BGP message received, `select!` fires on a timer, partial state lost, next read parses from wrong byte offset, causing a parse error that resets the session.
**Why it happens:** `TcpStream::read()` is cancel-safe but application framing logic holding state in local variables is not.
**How to avoid:** Use `tokio_util::codec::Framed` exclusively. Never access `TcpStream` directly in the peer loop.
**Warning signs:** Session drops randomly under load; no `Framed` in peer task code.

### Pitfall 3: Missing SendHoldTimer
**What goes wrong:** TCP send window fills to zero (peer overwhelmed). Router cannot send KEEPALIVE. Remote peer times out and resets. Local router retains stale routes indefinitely — no outbound hold timer to detect the stuck state.
**Why it happens:** RFC 4271 only defines an inbound hold timer; RFC 9687 (2024) is the newer RFC that adds SendHoldTimer, easy to miss.
**How to avoid:** Implement SendHoldTimer alongside HoldTimer in the same phase. `max(8 min, 2 * negotiated_hold_time)`.
**Warning signs:** Sessions with stale routes long after a peer becomes unreachable at TCP level.

### Pitfall 4: Capabilities Rejection Instead of Silent Ignore
**What goes wrong:** FRR sends Graceful Restart, Add-Path, and Enhanced Route Refresh capabilities in OPEN. A strict implementation sends NOTIFICATION (Unsupported Capability) and the session never establishes.
**Why it happens:** Developer codes "unknown capability = reject" instead of "unknown capability = ignore."
**How to avoid:** Parser skips unknown capability codes. Only reject if a required capability is missing.
**Warning signs:** NOTIFICATION error code 2, subcode 7 immediately after OPEN exchange with FRR.

### Pitfall 5: NOTIFICATION Message Sent After TCP Close
**What goes wrong:** TCP socket is closed, then NOTIFICATION is attempted. Socket write fails silently. Peer never receives the NOTIFICATION and waits for hold timer expiry to detect the close.
**Why it happens:** Code closes the socket as the first cleanup action instead of the last.
**How to avoid:** Always `framed.send(notif).await.ok()` first, then `framed.get_mut().shutdown().await.ok()`, then drop the stream.
**Warning signs:** Peer hold timer causes delay after local session close instead of immediate detection.

### Pitfall 6: Connection Collision Not Handled
**What goes wrong:** Both sides initiate TCP simultaneously; both sessions reach `Established`. Routes are double-counted; withdrawals on one session miss the other.
**Why it happens:** Lab testing uses one-sided initiation. Collision only manifests on simultaneous restart.
**How to avoid:** Peer Manager tracks all in-progress connections per peer address. On OPEN receipt in `OpenConfirm`, check for collision and apply BGP-ID comparison.
**Warning signs:** Two entries for same peer in session diagnostics; route counts doubling after simultaneous restart.

### Pitfall 7: Peer IP Whitelist Not Enforced
**What goes wrong:** Any host can open a TCP connection to port 179 and become a BGP peer.
**Why it happens:** Port 179 listener accepts all connections for simplicity.
**How to avoid:** Peer Manager compares incoming TCP source IP against configured peer list. Close unknown connections before OPEN exchange.

---

## Code Examples

### OPEN Message Structure (RFC 4271 §4.2)

```rust
// Source: RFC 4271 §4.2 — https://www.rfc-editor.org/rfc/rfc4271#section-4.2
pub struct OpenMessage {
    pub version: u8,           // must be 4
    pub my_as: u16,            // 2-byte field; use AS_TRANS (23456) if AS > 65535
    pub hold_time: u16,        // seconds; 0 = no hold timer
    pub bgp_id: Ipv4Addr,      // router identifier (unique per BGP speaker)
    pub capabilities: Vec<Capability>,
}

// On the wire (after the 19-byte BGP header):
// 1 byte version
// 2 bytes my_as
// 2 bytes hold_time
// 4 bytes bgp_id
// 1 byte opt_params_len
// optional parameters (TLV):
//   1 byte type (2 = capabilities)
//   1 byte length
//   N bytes: sequence of capabilities each as (code u8, len u8, data [u8])
```

### NOTIFICATION Error Codes (RFC 4271 §4.5 + RFC 6608 + RFC 9687)

```rust
// Source: RFC 4271 §4.5, RFC 6608 §3, RFC 9687 §5.1
pub enum NotificationError {
    MessageHeaderError(MessageHeaderSubcode),
    OpenMessageError(OpenSubcode),
    UpdateMessageError(UpdateSubcode),
    HoldTimerExpired,
    FsmError(FsmSubcode),         // RFC 6608 subcodes
    Cease(CeaseSubcode),
    SendHoldTimerExpired,         // RFC 9687: error code 8
}

// RFC 6608 FSM subcodes (used for wrong-message-in-state)
pub enum FsmSubcode {
    UnspecifiedError = 0,
    ReceiveUnexpectedMessageInOpenSentState = 1,
    ReceiveUnexpectedMessageInOpenConfirmState = 2,
    ReceiveUnexpectedMessageInEstablishedState = 3,
}
```

### Hold Timer Negotiation

```rust
// Source: RFC 4271 §4.2 — https://www.rfc-editor.org/rfc/rfc4271#section-4.2
// After receiving peer's OPEN:
let negotiated_hold_time = std::cmp::min(
    self.configured_hold_time,
    Duration::from_secs(peer_open.hold_time as u64),
);
// RFC: if negotiated value < 3 seconds and not 0, it is an error
if negotiated_hold_time > Duration::ZERO && negotiated_hold_time < Duration::from_secs(3) {
    return Err(NotificationMessage::open_error(OpenSubcode::UnacceptableHoldTime));
}
let keepalive_interval = if negotiated_hold_time == Duration::ZERO {
    None // hold timer disabled; no keepalives needed
} else {
    Some(negotiated_hold_time / 3)
};
```

### 4-Byte ASN Capability (RFC 6793)

```rust
// Source: RFC 6793 §3 — https://www.rfc-editor.org/rfc/rfc6793#section-3
// Capability code 65, length 4, value = local AS as u32 big-endian
fn encode_four_octet_asn_capability(local_as: u32) -> Vec<u8> {
    let mut buf = Vec::with_capacity(6);
    buf.push(65u8);        // capability code
    buf.push(4u8);         // length
    buf.extend_from_slice(&local_as.to_be_bytes());
    buf
}

// When AS > 65535, the 2-byte my_as field in OPEN must be AS_TRANS
const AS_TRANS: u16 = 23456;

fn open_my_as(local_as: u32) -> u16 {
    if local_as > 65535 {
        AS_TRANS
    } else {
        local_as as u16
    }
}
```

### Containerlab Smoke Test Setup (FRR config)

```
# FRR frr.conf for Phase 1 Containerlab smoke test
# Use `no bgp ebgp-requires-policy` during Phase 1 only (no policy engine yet)
router bgp 65001
  bgp router-id 10.0.0.1
  no bgp ebgp-requires-policy
  neighbor 10.0.0.2 remote-as 65000
  neighbor 10.0.0.2 timers 10 30
  neighbor 10.0.0.2 timers connect 5
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Session-reset on any UPDATE error (RFC 4271 §6.3) | Treat-as-withdraw for optional attributes (RFC 7606) | 2015 | Must implement RFC 7606 before Phase 2 UPDATE processing |
| 2-byte ASN only | 4-byte ASN with AS_TRANS fallback (RFC 6793) | 2007; FRR uses 4-byte ASNs exclusively | Must always advertise capability code 65 in OPEN |
| No outbound hold timer | SendHoldTimer for stuck TCP send (RFC 9687) | 2024 | Implement in Phase 1 alongside HoldTimer |
| Generic FSM error code | FSM error subcodes per state (RFC 6608) | 2012 | Use specific subcode for unexpected-message-in-state errors |

**Note for Phase 1:** RFC 7606 only matters when processing UPDATE path attributes — that is Phase 2. Phase 1 handles UPDATE messages as opaque events (resets hold timer, passes to RIB manager). The FSM in Phase 1 does not need to implement RFC 7606; it just needs to not crash on receiving an UPDATE in `Established` state.

---

## Open Questions

1. **FRR RFC 8212 workaround during Phase 1 Containerlab smoke test**
   - What we know: FRR enforces RFC 8212 by default (no implicit eBGP route acceptance). The Phase 1 smoke test only needs the session to reach `Established` — no route exchange required.
   - What's unclear: Should FRR be configured with `no bgp ebgp-requires-policy` for the Phase 1 smoke test, or should a minimal stub prefix-list be built?
   - Recommendation: Use `no bgp ebgp-requires-policy` in the Phase 1 FRR config. The policy engine is Phase 3 work; the stub prefix-list would be throwaway code. Document the workaround clearly so it is removed in Phase 3.

2. **Workspace structure: single crate or workspace from day one**
   - What we know: ARCHITECTURE.md recommends a single binary crate for v1. Phase 2 will add `rib/` and `decision/`. CONTEXT.md notes `bgp/` crate for protocol types.
   - What's unclear: Single crate with `bgp/` as a module, or Cargo workspace with `bgp` as a separate library crate?
   - Recommendation: Single binary crate with `bgp/` as an internal module for Phase 1. Extract to a library crate only if Phase 2 or 3 reveals a clear reuse boundary. Avoid premature workspace complexity.

3. **Connection collision detection: passive listener tracking**
   - What we know: RFC 4271 §6.8 requires comparing BGP Identifiers when both connections are in `OpenConfirm`.
   - What's unclear: How the Peer Manager tracks both connections simultaneously (the active outgoing and the passive incoming) for the same peer address before BGP IDs are known.
   - Recommendation: Peer Manager maintains a `HashMap<SocketAddr, Vec<SessionHandle>>`. When a new TCP connection (incoming) arrives for a peer already in `OpenConfirm`, hold it. Once both have exchanged OPENs, compare BGP Identifiers and send `OpenCollisionDump` to the loser. The two handles share a `PeerEntry` that gets written when OPEN is received on each.

4. **Containerlab IP/AS addressing for all subsequent phases**
   - What we know: ROADMAP.md calls for documenting topology IP/AS scheme in `labs/topology-plan.md` in Phase 1.
   - Recommendation: Use AS 65000 for OpenRouter, AS 65001 and AS 65002 for FRR peers. IPv4 /30 links (10.0.0.0/30, 10.0.0.4/30). Loopbacks: 192.168.0.0/24 range. Document in `labs/topology-plan.md` before the first Containerlab test.

---

## Validation Architecture

### Test Framework

| Property | Value |
|----------|-------|
| Framework | Rust built-in test + `#[tokio::test]` for async |
| Config file | None needed — `cargo test` discovers all `#[test]` and `#[tokio::test]` automatically |
| Quick run command | `cargo test -p openrouter --lib 2>&1 \| tail -20` |
| Full suite command | `cargo test -p openrouter 2>&1` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| SES-01 | Full FSM Idle → Established transition | unit | `cargo test fsm:: -p openrouter --lib` | ❌ Wave 0 |
| SES-02 | Parse all 4 BGP message types from bytes | unit | `cargo test bgp::codec:: -p openrouter --lib` | ❌ Wave 0 |
| SES-03 | Parse/encode capabilities in OPEN; unknown caps ignored | unit | `cargo test bgp::capabilities:: -p openrouter --lib` | ❌ Wave 0 |
| SES-04 | 4-byte ASN capability advertised; AS_TRANS for AS>65535 | unit | `cargo test bgp::capabilities::four_octet -p openrouter --lib` | ❌ Wave 0 |
| SES-05 | `min(local, peer)` hold time negotiation | unit | `cargo test fsm::hold_timer_negotiation -p openrouter --lib` | ❌ Wave 0 |
| SES-06 | Keepalive at 1/3 negotiated hold time | unit | `cargo test fsm::keepalive_interval -p openrouter --lib` | ❌ Wave 0 |
| SES-07 | NOTIFICATION sent on hold timer expiry | unit | `cargo test fsm::hold_timer_expired -p openrouter --lib` | ❌ Wave 0 |
| SES-08 | Collision detection: higher BGP-ID wins | unit | `cargo test peer_manager::collision -p openrouter --lib` | ❌ Wave 0 |
| SES-09 | SendHoldTimer fires → session closes | unit | `cargo test fsm::send_hold_timer -p openrouter --lib` | ❌ Wave 0 |
| SES-10 | Multiple peer tasks isolated (hold timer on A doesn't affect B) | integration | `cargo test session::peer_isolation -p openrouter` | ❌ Wave 0 |
| SES-11 | Framed codec survives select! cancellation (no partial message loss) | unit | `cargo test bgp::codec::cancel_safety -p openrouter --lib` | ❌ Wave 0 |
| TST-01 | Exhaustive FSM state transitions (all 6 states × key events) | unit | `cargo test fsm:: -p openrouter --lib` | ❌ Wave 0 |

### Sampling Rate

- **Per task commit:** `cargo test bgp:: fsm:: -p openrouter --lib 2>&1 | tail -20`
- **Per wave merge:** `cargo test -p openrouter 2>&1`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps

All test files are new (greenfield project):

- [ ] `src/bgp/codec.rs` (or `src/bgp/codec/tests.rs`) — unit tests for `BgpCodec::decode` with good/truncated/malformed frames; covers SES-02, SES-11
- [ ] `src/bgp/capabilities.rs` unit tests — known caps parsed; unknown caps ignored; 4-byte ASN encoding round-trip; covers SES-03, SES-04
- [ ] `src/bgp/fsm.rs` unit tests — all 6 states × key events; hold timer negotiation; hold timer expiry; keepalive interval; SendHoldTimer; covers SES-01, SES-05, SES-06, SES-07, SES-09, TST-01
- [ ] `src/peer_manager.rs` unit tests — collision detection resolution (mock two connections with different BGP IDs); covers SES-08
- [ ] `tests/session_isolation.rs` — `#[tokio::test]` with two mock peers; confirm hold timer on peer A does not affect peer B; covers SES-10
- [ ] Framework install: none — Rust built-in test is zero-configuration; `cargo test` works immediately

---

## Sources

### Primary (HIGH confidence)

- RFC 4271 §4, §6, §8 — BGP-4: message formats, FSM states/events/transitions, collision detection: https://www.rfc-editor.org/rfc/rfc4271
- RFC 5492 §4 — Capabilities Advertisement: silent ignore of unknown codes: https://datatracker.ietf.org/doc/html/rfc5492
- RFC 6793 §3 — 4-byte ASN: Capability code 65, AS_TRANS (23456): https://www.rfc-editor.org/rfc/rfc6793
- RFC 9687 §4 — BGP Send Hold Timer (2024): timer value formula, error code 8: https://www.rfc-editor.org/rfc/rfc9687
- RFC 6608 §3 — FSM Error Subcodes: subcodes 1-3 for unexpected messages by state: https://www.rfc-editor.org/rfc/rfc6608
- tokio_util::codec docs — Framed, Decoder, Encoder traits: https://docs.rs/tokio-util/latest/tokio_util/codec/index.html
- Holo BGP Cargo.toml — production Rust BGP crate list (bytes, nom, bitflags confirmed): https://raw.githubusercontent.com/holo-routing/holo/master/holo-bgp/Cargo.toml
- Alice Ryhl "Actors with Tokio" — canonical Rust actor pattern: https://ryhl.io/blog/actors-with-tokio/

### Secondary (MEDIUM confidence)

- Holo routing suite source — `holo-bgp/` module structure and FSM patterns (reference, not copy): https://github.com/holo-routing/holo
- FRR BGP docs — capabilities advertised by FRR; `no bgp ebgp-requires-policy` workaround: https://docs.frrouting.org/en/latest/bgp.html
- FRR issue #6915 — capability negotiation interop failure (unknown cap rejection): https://github.com/FRRouting/frr/issues/6915
- martimy/clab-bgp-frr — Containerlab FRR BGP topology reference: https://github.com/martimy/clab-bgp-frr

### Tertiary (LOW confidence)

- BGP Connection Collision Detection walkthrough (practical implementation notes): https://brianrlarson.blogspot.com/2014/07/bgp-connection-collision-detection.html
- Cancel safety in tokio::select! — Oxide RFD 400: https://rfd.shared.oxide.computer/rfd/400

---

## Metadata

**Confidence breakdown:**

- Standard stack: HIGH — core crates (tokio, tokio-util, bytes, nom, bitflags) confirmed from Holo's production Cargo.toml; versions from STACK.md (March 2026 research)
- Architecture: HIGH — exhaustive `match` FSM and `Framed` codec patterns are directly from RFC spec and production reference (Holo); no novel design choices
- Pitfalls: HIGH — all Phase 1 pitfalls verified against RFCs (4271, 5492, 6793, 9687, 6608); FRR bug tracker confirms real-world occurrence
- Test mapping: HIGH — test commands verified against Rust `cargo test` invocation syntax; all files identified as Wave 0 gaps (greenfield project)

**Research date:** 2026-03-19
**Valid until:** 2026-06-19 (stable RFCs; crate versions may increment, re-verify before planning)
