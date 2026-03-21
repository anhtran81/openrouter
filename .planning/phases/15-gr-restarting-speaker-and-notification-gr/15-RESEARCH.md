# Phase 15: GR Restarting Speaker and NOTIFICATION GR - Research

**Researched:** 2026-03-21
**Domain:** BGP Graceful Restart (RFC 4724 restarting speaker) + RFC 8538 NOTIFICATION-based GR
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions

**Restarting Speaker State Management**
- Detect restart via persistent state file (`/tmp/openrouter-gr-state`) written on clean shutdown; presence on startup means we are restarting
- Global Selection Deferral Timer in `router.rs` — defer best-path selection until all GR-capable peers send EoR or timer fires
- Selection Deferral Timer default: 360 seconds (configurable via `selection_deferral_time` in config)
- Send EoR (empty UPDATE) to all peers after completing initial route advertisement to each peer following restart

**NOTIFICATION-based Graceful Restart (RFC 8538)**
- Send CEASE NOTIFICATION with subcode 6 (Hard Reset) for non-graceful shutdowns; other CEASE subcodes treated as graceful for GR-capable peers
- Receiving NOTIFICATION from a GR-capable peer: retain stale routes (same as TCP drop) unless Hard Reset subcode 6 is present
- Advertise Hard Reset capability alongside GR capability in OPEN (zero-length capability, signals RFC 8538 support)
- Non-GR peers sending NOTIFICATION: treat as session down with immediate route withdrawal (existing behavior unchanged)

**Testing Strategy**
- Test OpenRouter restart by stopping and restarting the OpenRouter container in Containerlab; verify R bit in reconnect OPEN, route deferral, EoR sent
- Test NOTIFICATION GR by configuring FRR to send CEASE NOTIFICATION; verify OpenRouter retains stale routes
- Extend existing `topology-gr.clab.yml` with additional test cases in `run-tests-gr.sh`
- Selection Deferral Timer test with short timer (10s), verify non-GR peers don't receive routes until timer fires or all GR peers send EoR

### Claude's Discretion
No items deferred to Claude's discretion — all questions answered directly.

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| GR-08 | Router sets R (Restart) bit in GR capability when restarting after a failure | Restart detection via state file on disk; `build_open()` in `fsm.rs` must read a global boolean flag and set `restart_state: true` only when restarting |
| GR-09 | Router defers best-path selection (Selection_Deferral_Timer) until all GR-capable peers send EoR or timer expires | New `selection_deferral_state` in RibManager (or Router): track pending GR peers, block `populate_adj_rib_out` / `send_outbound_updates` for non-GR peers until deferral window closes |
| GR-10 | Router sends EoR to all peers after completing initial route advertisement on restart | After `populate_adj_rib_out` + `send_outbound_updates` completes on PeerUp during restart, enqueue empty UPDATE (EoR) to the session via `PeerCommand::SendUpdate` |
| GR-11 | Selection_Deferral_Timer is configurable (default 360s) and exposed via gRPC | Add `selection_deferral_time: Option<u64>` to `RouterConfig`; expose in `GetOperationalState` |
| GR-12 | Router supports Hard Reset subcode (cease/6) to signal non-graceful session termination | Add `NotificationMessage::hard_reset()` constructor (error_code=6, subcode=6); add `Capability::HardReset` variant (code 9, zero-length); advertise in `build_open()` |
| GR-13 | Router treats NOTIFICATION from GR-capable peer as graceful event (retain routes) unless Hard Reset | In `session.rs`: distinguish Hard Reset NOTIFICATION from other CEASE before `ReportSessionDown`; pass a `is_hard_reset` flag to RibManager via a new channel variant or enriched `SessionDownReason` |
</phase_requirements>

---

## Summary

Phase 15 completes the Graceful Restart implementation by adding the restarting speaker role (RFC 4724 §8) and NOTIFICATION-based GR (RFC 8538). Phase 14 delivered all the helper-side machinery — stale route retention, stalepath timers, EoR detection, GR capability parsing/encoding. Phase 15 builds on top of this without replacing any of it.

The core technical challenge is coordinating the Selection Deferral Timer across multiple subsystems. The timer lives conceptually at the router level (not per-peer), but it gates per-peer route advertisement that currently happens inside `RibManager`. The cleanest implementation threads the "is restarting" flag through `RibManager` so it can block outbound advertisement to non-GR peers until the deferral window closes — then sends EoR to each peer as the window clears.

The NOTIFICATION GR piece (RFC 8538) is simpler: it requires detecting Hard Reset (error_code=6, subcode=6) at the session layer and passing that distinction to the RIB layer so the correct stale/flush path is taken. The capability advertisement is zero-length (just code=9 in OPEN) and the wire encoding is already handled by `encode_capabilities`.

**Primary recommendation:** Implement in two plans: (1) restarting speaker core (R bit, deferral timer, EoR on restart — GR-08 through GR-11); (2) NOTIFICATION GR and Hard Reset capability (GR-12, GR-13) plus integration tests.

---

## Standard Stack

### Core
| Component | Version/Location | Purpose | Why Standard |
|-----------|-----------------|---------|--------------|
| `std::fs::File` / `std::path::Path` | std | State file existence check (`/tmp/openrouter-gr-state`) | No dependency; file I/O at startup is synchronous |
| `std::sync::atomic::AtomicBool` or `OnceLock<bool>` | std | Router-global "is_restarting" flag readable from FSM | Avoids passing bool through every constructor; initialized once at startup |
| `tokio::time::sleep_until` | already in use | Selection Deferral Timer, same pattern as stalepath timer | Consistent with MRAI and stalepath timer patterns already in `RibManager` |
| `std::time::Instant` (deadline) | already in use | Deferral timer deadline stored as `std::time::Instant` | Matches stalepath_timers pattern — sync constructable, no Tokio runtime |

### Supporting
| Component | Version/Location | Purpose | When to Use |
|-----------|-----------------|---------|-------------|
| `serde` `#[serde(default)]` | already in Cargo.toml | `selection_deferral_time` config field | New optional config field added to `RouterConfig` |
| `Capability::HardReset` | new variant in `bgp/capabilities.rs` | RFC 8538 capability advertisement (code 9, zero-length) | New enum variant; encode/parse already handled by the capabilities module pattern |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| Global `OnceLock<bool>` for is_restarting | Thread `bool` through constructors | OnceLock simpler; constructor threading would touch FSM, session, peer_manager |
| Deferral timer in `RibManager` | Deferral timer in `Router` event loop | RibManager already has all the timer infrastructure and peer state; avoids new cross-channel coordination |

---

## Architecture Patterns

### Recommended Approach: Flag + Deferral State in RibManager

The Selection Deferral Timer and restart awareness belong in `RibManager` because:
1. RibManager already has `stalepath_timers`, `gr_states`, MRAI deadline logic in `run()`
2. Withholding route advertisement to non-GR peers requires intercepting `populate_adj_rib_out` / `send_outbound_updates`
3. All peer-up and EoR events already arrive at RibManager — no new channel required

### Pattern 1: Restart Detection via State File

**What:** On startup, check if `/tmp/openrouter-gr-state` exists. If yes, set `is_restarting = true` and delete the file. On clean shutdown, write the file.

**RFC authority:** RFC 4724 §8 says the restarting speaker "MUST set the Restart State (R) bit in the Graceful Restart Capability." The spec does not mandate how to detect restart vs. fresh start — a state file is the standard production pattern (GoBGP, FRR both use it).

**Implementation:**
```rust
// In main.rs / router startup, before Router::new()
pub fn detect_and_clear_restart_state() -> bool {
    let path = std::path::Path::new("/tmp/openrouter-gr-state");
    if path.exists() {
        let _ = std::fs::remove_file(path);
        true
    } else {
        false
    }
}

pub fn write_restart_state_file() {
    let _ = std::fs::write("/tmp/openrouter-gr-state", b"");
}
```

**Where written:** On SIGTERM / clean shutdown (in `main.rs` shutdown path, or via `ctrlc` handler). Phase 15 adds a shutdown hook.

### Pattern 2: R Bit in build_open

**What:** `Fsm::build_open()` currently hardcodes `restart_state: false`. It needs to read the global restart flag.

**Key constraint from CONTEXT.md:** The R bit is only set during restart. Normal startup (no state file) must advertise `restart_state: false` (helper-only). This is also what RFC 4724 §3 requires — the R bit is cleared once the restarting router has reestablished all sessions and completed route exchange.

**Implementation options:**

Option A — Pass `is_restarting: bool` into `Fsm::new()`:
```rust
pub fn new(
    local_as: u32,
    local_bgp_id: Ipv4Addr,
    configured_hold_time: Duration,
    peer_addr: SocketAddr,
    is_restarting: bool,  // new field
) -> Self { ... }
```
Downstream: `session.rs` `peer_session_task` receives it from `PeerConfig` or `RouterConfig` constructor arg.

Option B — Global `std::sync::OnceLock<bool>` in `main.rs`:
```rust
static IS_RESTARTING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
```
Fsm reads it via a module-level accessor. Simpler threading but harder to test.

**Recommendation:** Option A (pass through `RouterConfig` or as a dedicated param). It makes tests straightforward — construct `Fsm` with `is_restarting: true` and assert the OPEN has the R bit.

Concretely, add to `RouterConfig` at runtime:
```rust
// Not in TOML — set programmatically at startup
pub is_restarting: bool,  // transient, not serde
```
Or pass as a separate `startup_state: StartupState` struct. Given the codebase style (config is pure-TOML), a separate struct is cleaner.

### Pattern 3: Selection Deferral Timer in RibManager

**What:** When `is_restarting = true` at startup, RibManager enters a "deferral" mode. During deferral, `send_outbound_updates` is suppressed for non-GR peers. Once all GR-capable connected peers have sent EoR (or the deferral timer fires), deferral mode ends and normal advertisement proceeds.

**RFC 4724 §4.1 exact requirement:**
> "The Selection_Deferral_Timer SHOULD be set to the default value of Selection_Deferral_Time. [...] The router MUST NOT advertise its Adj-RIB-Out to other peers until either [...] End-of-RIB markers are received from all of the reconnecting GR-capable peers, or the Selection_Deferral_Timer fires."

Important nuance: the deferral applies to *non-GR peers and GR peers not yet reconnected*. GR-capable peers that reconnect first still receive routes normally — the deferral is about waiting for the full picture before exporting to non-GR peers.

**State fields to add to RibManager:**
```rust
/// RFC 4724 §4.1: true during the Selection_Deferral_Timer window after restart.
deferral_active: bool,
/// Deadline for Selection_Deferral_Timer. None = no deferral in progress.
deferral_deadline: Option<std::time::Instant>,
/// GR-capable peers we expect EoR from during deferral window.
/// Populated on startup from configured peers that advertised GR in their OPEN.
/// Cleared as EoR arrives.
deferral_pending_peers: std::collections::HashSet<SocketAddr>,
```

**Deferral logic in send_outbound_updates:**
```rust
fn send_outbound_updates(&mut self, prev_prefixes: &HashMap<SocketAddr, HashSet<Ipv4Network>>) {
    if self.deferral_active {
        // Only send to non-GR peers that are already connected
        // (GR-capable peers get routes immediately; they're participating in the restart)
        // Actually per RFC: don't export to non-GR peers AT ALL until deferral ends
        // Skip non-GR peers during deferral window
        for peer_addr in self.peer_senders.keys().cloned().collect::<Vec<_>>() {
            let is_gr = matches!(self.gr_states.get(&peer_addr), Some(GrState::Normal | GrState::Converged));
            if !is_gr {
                continue; // withheld
            }
            // send to GR peers normally
            self.send_updates_to_single_peer(peer_addr, prev_prefixes);
        }
        return;
    }
    // Normal path
    for peer_addr in self.peer_senders.keys().cloned().collect::<Vec<_>>() {
        self.send_updates_to_single_peer(peer_addr, prev_prefixes);
    }
}
```

**Deferral exit — triggered by:**
1. All `deferral_pending_peers` clear (all GR peers sent EoR) — in `handle_eor_received`
2. `deferral_deadline` passes — in `flush_expired_stalepath_timers` equivalent for deferral
3. No GR-capable peers connected within some window — degenerate case; timer handles it

**When deferral exits:**
```rust
fn end_deferral(&mut self) {
    self.deferral_active = false;
    self.deferral_deadline = None;
    self.deferral_pending_peers.clear();
    // Now do a full outbound advertisement sweep
    let prev = self.snapshot_adj_rib_out_prefixes();
    self.populate_adj_rib_out();
    self.send_outbound_updates(&prev);
    // Send EoR to all peers (RFC 4724 §3: restarting speaker sends EoR)
    self.send_eor_to_all_peers();
}
```

### Pattern 4: EoR to All Peers (GR-10)

**RFC 4724 §3:**
> "Once the initial UPDATE messages have been sent after the BGP session is established, the restarting speaker MUST send an End-of-RIB marker to the peer."

Note: EoR must be sent to ALL peers (GR-capable and non-GR-capable alike) — RFC 4724 §3 is explicit.

**Implementation:** EoR is an empty UPDATE with zero NLRI and zero withdrawals. The pattern already exists in `manager.rs` (used for route refresh). Add:
```rust
fn send_eor_to_all_peers(&self) {
    // RFC 4724 §3: send empty UPDATE (EoR) to all connected peers
    let eor_msg = crate::bgp::messages::BgpMessage::Update(vec![
        0, 0,  // withdrawn routes length = 0
        0, 0,  // total path attribute length = 0
        // no NLRI
    ]);
    for sender in self.peer_senders.values() {
        let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(eor_msg.clone()));
    }
}
```

**When called:**
- During restart, after each peer's initial route advertisement AND after deferral window closes
- Actually: called once when deferral ends (that's when initial advertisement is complete)
- For non-restart normal startup: EoR is also sent after first `populate_adj_rib_out` — this is good practice per RFC 4724 §3

### Pattern 5: Hard Reset Capability (RFC 8538, GR-12)

**RFC 8538 §3:** Hard Reset capability is capability code 9, zero-length. It signals that the router understands the Hard Reset subcode.

**Add to `Capability` enum:**
```rust
/// RFC 8538: Hard Reset capability (code 9, zero-length).
/// Signals ability to send/receive CEASE NOTIFICATION with Hard Reset subcode.
HardReset,
```

**Encode/parse already follow the same pattern as `EnhancedRouteRefresh` (code 70, zero-length).** Add case 9 to both `parse_capabilities` and `encode_capabilities`.

**Hard Reset NOTIFICATION:** CEASE (error_code=6) with subcode=6. Add constructor:
```rust
pub fn hard_reset() -> Self {
    Self { error_code: 6, error_subcode: 6, data: vec![] }
}

pub fn is_hard_reset(&self) -> bool {
    self.error_code == 6 && self.error_subcode == 6
}
```

**Note from CONTEXT.md specifics:** CEASE error code is 6; Hard Reset subcode is also 6. These are the *same number* but different fields — error_code=6 (CEASE), error_subcode=6 (Hard Reset). The existing `cease()` constructor uses subcode=4 (Administrative Reset), which is correct. Do not confuse `validate_open` (which uses error_code=2, subcode=6 for bad hold time) with CEASE (error_code=6).

### Pattern 6: NOTIFICATION GR — Session Layer Detection (GR-13)

**What:** When a NOTIFICATION is received from a GR-capable peer, the session layer must distinguish Hard Reset from graceful NOTIFICATION before calling `ReportSessionDown`.

**Current flow:**
1. `session.rs` receives `BgpMessage::Notification(notif)` from TCP stream
2. Maps to `Event::NotifyMsg(notif)` — FSM sees it
3. FSM returns `Action::ReportSessionDown(SessionDownReason::NotificationReceived)`
4. Session calls `peer_tx.send(PeerEvent::SessionDown { reason })`
5. `router.rs` receives `SessionDown` event
6. `router.rs` sends `RibCommand::PeerDown { peer }` to RibManager
7. RibManager calls `handle_peer_down(peer)` — checks `gr_states` to decide stale vs. flush

**The gap:** By step 7, the information about *whether* the down reason was Hard Reset is lost. `RibCommand::PeerDown` has no payload.

**Two options to thread the Hard Reset distinction:**

Option A — Add variant to `SessionDownReason`:
```rust
pub enum SessionDownReason {
    ManualStop,
    HoldTimerExpired,
    SendHoldTimerExpired,
    NotificationReceived,           // existing — non-graceful
    NotificationReceivedGraceful,   // new — treat as TCP drop for GR peers
    TcpConnectionFailed,
    OpenError,
}
```
Then `RibCommand::PeerDown` carries `reason: SessionDownReason`, and RibManager branches on it.

Option B — Add a new `RibCommand::PeerDownGraceful { peer }` variant alongside the existing `PeerDown`.

**Recommendation:** Option A with enriched `SessionDownReason` — it keeps `RibCommand::PeerDown` as a single variant and the distinction is clear at both the event emission and handling layers.

**Where the detection happens in session.rs:**
```rust
// In the msg_to_event mapping, before FSM dispatch:
BgpMessage::Notification(notif) => {
    // Store notification in SessionState for use in ReportSessionDown
    session_state.last_notification = Some(notif.clone());
    Event::NotifyMsg(notif)
}
```
Then in `execute_actions`, `ReportSessionDown(NotificationReceived)` checks `session_state.last_notification`:
```rust
Action::ReportSessionDown(reason) => {
    let actual_reason = match reason {
        SessionDownReason::NotificationReceived => {
            if let Some(notif) = &session_state.last_notification {
                if notif.is_hard_reset() {
                    SessionDownReason::NotificationReceived // hard reset = flush
                } else if session_state.peer_is_gr_capable {
                    SessionDownReason::NotificationReceivedGraceful
                } else {
                    SessionDownReason::NotificationReceived
                }
            } else {
                reason
            }
        }
        other => other,
    };
    // emit PeerEvent::SessionDown with actual_reason
}
```
Then `router.rs` passes the reason to `RibCommand::PeerDown { peer, reason }` and RibManager uses it.

### Anti-Patterns to Avoid

- **Setting R bit on every startup:** R bit must ONLY be set during restart (state file present). Normal boot: `restart_state: false`. Violating this breaks RFC 4724 §3 semantics and will confuse peers.
- **Sending EoR only to GR-capable peers:** RFC 4724 §3 requires EoR to ALL peers. The deferral constraint applies to non-GR peers receiving other routes — EoR itself is sent to everyone.
- **Deferring all route advertisement including to GR peers:** RFC 4724 §4.1 defers only advertisement to non-GR peers. GR-capable peers that reconnect during the deferral window still receive routes (and they need to, so they can send EoR back).
- **Using Hard Reset for all clean shutdowns:** Only send Hard Reset when intentionally doing a non-graceful shutdown. The CONTEXT.md decision is: "CEASE NOTIFICATION with subcode 6 for non-graceful shutdowns; other CEASE subcodes treated as graceful."
- **Treating a `NotifyMsg` in `OpenSent` state as graceful:** GR NOTIFICATION handling only applies to `Established` sessions with GR-capable peers. Pre-ESTABLISHED NOTIFICATION is always non-graceful.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| EoR message encoding | Custom empty UPDATE builder | Existing empty UPDATE pattern from `manager.rs` (4 zero bytes: `[0,0,0,0]`) | Already implemented and tested in Phase 14 |
| Capability encoding for HardReset | New encoding path | Add to existing `encode_capabilities` / `parse_capabilities` match arms | Zero-length capability — identical pattern to `EnhancedRouteRefresh` (code 70) |
| Timer infrastructure | New timer actor | Extend existing `stalepath_timers` / MRAI pattern in `RibManager::run()` select! | All the deadline math, `Instant::from_std`, `sleep_until` is already there |
| GR state tracking | New state machine | Add fields to existing `RibManager` | `gr_states`, `stalepath_timers` HashMaps already established; deferral is two more HashMaps |

**Key insight:** Phase 14 built the complete timer and GR state infrastructure. Phase 15 is mostly extending it with new state transitions and one new code path, not new infrastructure.

---

## Common Pitfalls

### Pitfall 1: R Bit Persists After First Reconnect
**What goes wrong:** `is_restarting` flag stays `true` for the entire process lifetime, so every OPEN (including KEEPALIVE reconnects after the first session) sets the R bit.
**Why it happens:** The flag is set at startup but never cleared.
**How to avoid:** Clear `is_restarting` after all expected sessions first establish — or more practically, delete the state file at startup and set the in-memory flag only for the initial connection round. After the first successful `ReportSessionEstablished` event for all configured peers, clear the flag (or use a one-shot: write_restart_state_file only on *clean* shutdown, so the flag is automatically false after the first successful run).
**Warning signs:** FRR/BIRD logs show repeated R bit in consecutive OPENs after the first restart cycle completes.

### Pitfall 2: Deferral Blocks All Route Advertisement Including GR Peers
**What goes wrong:** `send_outbound_updates` skips ALL peers during deferral, including GR-capable ones, causing the deferral to never end (no EoR arrives because routes aren't sent).
**Why it happens:** Misreading RFC 4724 §4.1 as "defer all advertisement."
**How to avoid:** RFC §4.1 says defer export to *non-GR-capable* peers. GR-capable reconnecting peers still get their routes immediately. Only non-GR peers are withheld.
**Warning signs:** Selection_Deferral_Timer always fires (never cleared by EoR), even when GR peers are up.

### Pitfall 3: EoR Sent Before Initial Route Advertisement Completes
**What goes wrong:** EoR is sent immediately on `PeerUp` rather than after `populate_adj_rib_out` + `send_outbound_updates` complete.
**Why it happens:** Inserting EoR send in the wrong location in the `PeerUp` handler.
**How to avoid:** EoR must come after the Adj-RIB-Out is populated and dispatched. In the current `PeerUp` handler, the flow is: `populate_adj_rib_out()` → `send_outbound_updates()` → (then EoR). Add the EoR send at the END of the `PeerUp` handler when in restart mode.
**Warning signs:** Peers receive EoR with zero routes, then receive the actual routes — converges eventually but violates the protocol.

### Pitfall 4: Hard Reset Subcode Confusion
**What goes wrong:** Confusing `error_code=2, subcode=6` (Bad Hold Time in OPEN Error) with `error_code=6, subcode=6` (Hard Reset CEASE).
**Why it happens:** Both use the number 6. The codebase has `validate_open` returning `{error_code: 2, error_subcode: 6}` for hold time error — visually similar to Hard Reset.
**How to avoid:** Always check BOTH `error_code` AND `error_subcode`. `is_hard_reset()` must check `error_code == 6 && error_subcode == 6`. Document this clearly in the constant.
**Warning signs:** Non-graceful shutdowns being treated as graceful (or vice versa).

### Pitfall 5: State File Not Written on Crash
**What goes wrong:** The restart state file approach is designed for clean shutdown. If OpenRouter crashes (OOM, panic, SIGKILL), no state file is written, so on restart the R bit is NOT set — but peers may still have stale routes.
**Why it happens:** State file is written in the shutdown hook, which doesn't run on crash.
**How to avoid:** This is a known RFC 4724 limitation — the protocol is designed for clean restart, not crash recovery. Document this behavior. For crash recovery, a more sophisticated persistent state store would be needed (out of scope for v2.0). The current approach is correct per the spec.
**Warning signs:** After SIGKILL, OpenRouter restarts without R bit but peers have stale routes — they will flush after their stalepath timer expires (360s by default), which is correct behavior.

### Pitfall 6: deferral_pending_peers Populated Before Peers Connect
**What goes wrong:** `deferral_pending_peers` is populated from `RouterConfig.peers` at startup, but peers may not all be GR-capable (or may never connect). Timer never clears if a configured peer is down.
**Why it happens:** Populating expected peers from config rather than from actual OPEN capability negotiation.
**How to avoid:** Populate `deferral_pending_peers` only from peers that actually send a GR-capable OPEN (i.e., on `PeerUp` with `peer_supports_gr: true`). A peer that connects without GR capability removes itself from the pending set immediately. A peer that never connects causes the timer to eventually fire — which is correct behavior.
**Warning signs:** Deferral never ends even though all visible peers have sent EoR, because a configured-but-down non-GR peer is in the pending set.

---

## Code Examples

### Example 1: Checking and Clearing Restart State
```rust
// Source: designed from RFC 4724 §8 and CONTEXT.md decisions

/// Check for restart state file and clear it.
/// Returns true if this is a graceful restart (not a fresh start).
pub fn detect_restart() -> bool {
    let path = std::path::Path::new("/tmp/openrouter-gr-state");
    if path.exists() {
        tracing::info!("GR restart state file found — this is a graceful restart");
        let _ = std::fs::remove_file(path);
        true
    } else {
        false
    }
}

/// Write restart state file on clean shutdown.
/// Call from SIGTERM handler or tokio::signal handler.
pub fn write_restart_state() {
    let _ = std::fs::write("/tmp/openrouter-gr-state", b"restarting\n");
    tracing::info!("GR restart state file written — next startup will set R bit");
}
```

### Example 2: R Bit in build_open (pass-through)
```rust
// In session.rs peer_session_task, Fsm::new gains is_restarting param:
let mut fsm = Fsm::new(
    router_config.local_as,
    router_config.router_id,
    Duration::from_secs(router_config.hold_time),
    peer_socket,
    router_config.is_restarting,  // new
);

// In fsm.rs build_open:
Capability::GracefulRestart {
    restart_time: 120,
    restart_state: self.is_restarting,  // was: false
    afis: vec![(1, 1, false)],
},
```

### Example 3: EoR Wire Format (from Phase 14 pattern)
```rust
// Source: RFC 4724 §2 — empty UPDATE = End-of-RIB
// Wire: UPDATE header + body = [0,0] (no withdrawals) + [0,0] (no path attrs) + no NLRI
fn build_eor_update() -> Vec<u8> {
    vec![
        0, 0,  // withdrawn routes length = 0
        0, 0,  // total path attribute length = 0
        // no NLRI bytes
    ]
}

fn send_eor_to_all_peers(&self) {
    let eor_msg = crate::bgp::messages::BgpMessage::Update(build_eor_update());
    for sender in self.peer_senders.values() {
        let _ = sender.try_send(crate::session::PeerCommand::SendUpdate(eor_msg.clone()));
    }
    tracing::info!(
        peer_count = self.peer_senders.len(),
        "GR: sent End-of-RIB to all peers (restarting speaker)"
    );
}
```

### Example 4: Hard Reset Capability (RFC 8538)
```rust
// In capabilities.rs Capability enum:
/// RFC 8538: Hard Reset capability (code 9, zero-length).
HardReset,

// In encode_capabilities match arm:
Capability::HardReset => {
    inner.push(9u8);
    inner.push(0u8);
}

// In parse_capabilities match arm:
9 => {
    caps.push(Capability::HardReset);
}

// In messages.rs NotificationMessage:
pub fn hard_reset() -> Self {
    Self { error_code: 6, error_subcode: 6, data: vec![] }
}

pub fn is_hard_reset(&self) -> bool {
    self.error_code == 6 && self.error_subcode == 6
}
```

### Example 5: Session Layer NOTIFICATION Distinction
```rust
// In session.rs SessionState, add:
last_notification: Option<NotificationMessage>,
peer_supports_gr: bool,  // populated on ReportSessionEstablished

// In execute_actions ReportSessionDown:
Action::ReportSessionDown(reason) => {
    let effective_reason = if matches!(reason, SessionDownReason::NotificationReceived) {
        match &session_state.last_notification {
            Some(notif) if !notif.is_hard_reset() && session_state.peer_supports_gr => {
                // GR-capable peer sent non-Hard-Reset NOTIFICATION — treat as graceful
                SessionDownReason::NotificationReceivedGraceful
            }
            _ => reason,
        }
    } else {
        reason
    };
    peer_tx.send(PeerEvent::SessionDown {
        peer_addr: sock_addr,
        reason: effective_reason,
    }).await.ok();
}
```

### Example 6: Deferral Timer Integration in RibManager::run()
```rust
// Existing timer deadline computation extends to include deferral:
let deferral_deadline = self.deferral_deadline
    .map(|d| Instant::from_std(d));

let next_deadline = [mrai_deadline, stalepath_deadline, deferral_deadline]
    .into_iter()
    .flatten()
    .min();

// In the timer branch:
_ = &mut sleep_fut => {
    self.flush_mrai_pending();
    self.flush_expired_stalepath_timers();
    self.check_deferral_timer();  // new
}

fn check_deferral_timer(&mut self) {
    if let Some(deadline) = self.deferral_deadline {
        if std::time::Instant::now() >= deadline {
            tracing::info!("GR: Selection_Deferral_Timer fired — ending deferral window");
            self.end_deferral();
        }
    }
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Manual TCP teardown → immediate route withdrawal | RFC 4724 GR helper role (Phase 14) | Phase 14 complete | Stale routes held during peer restart |
| No R bit support | RFC 4724 restarting speaker role | This phase (15) | OpenRouter can now restart gracefully |
| All NOTIFICATIONs = hard failure | RFC 8538 NOTIFICATION-based GR | This phase (15) | CEASE from GR peer treated as graceful unless Hard Reset subcode |

**Deprecated/outdated:**
- `restart_state: false` hardcoded in `build_open` — replaced by conditional based on is_restarting flag
- `NotificationReceived` as single reason for all NOTIFICATION downs — extended with `NotificationReceivedGraceful`

---

## Open Questions

1. **When to clear the is_restarting flag during a live restart**
   - What we know: The R bit should be set for the initial OPEN after restart. RFC 4724 §3 says the R bit should be cleared once the restarting router is done.
   - What's unclear: Should the R bit be cleared in subsequent OPEN messages sent by the same process (e.g., if a session drops and reconnects after the restart is complete)? FRR clears it after all sessions converge.
   - Recommendation: Use a one-shot flag — set on startup, cleared once all expected GR peers have sent EoR (or deferral timer fires). Any OPEN after that point uses `restart_state: false`. Implementation: `is_restarting` becomes a mutable field in Fsm (set to false after first Established) or a global `AtomicBool` cleared by RibManager when deferral ends.

2. **What constitutes "initial route advertisement complete" for EoR timing**
   - What we know: RFC 4724 §3 says EoR is sent "once the initial UPDATE messages have been sent."
   - What's unclear: In the current implementation, `populate_adj_rib_out` + `send_outbound_updates` runs synchronously; EoR can be sent immediately after. But MRAI adds a delay — should EoR be sent after MRAI flush?
   - Recommendation: Send EoR immediately after `send_outbound_updates` during restart (not after MRAI flush). MRAI applies to subsequent updates, not to the initial post-restart advertisement. RFC 4724 §3 does not mention MRAI interaction — keep it simple.

3. **Interaction between deferral and the existing PeerUp flow that immediately sends routes**
   - What we know: On `PeerUp`, `populate_adj_rib_out()` + `send_outbound_updates()` runs immediately. During deferral, `send_outbound_updates` must be selectively suppressed for non-GR peers.
   - What's unclear: Should GR-capable peers still get immediate routes on PeerUp during deferral? RFC 4724 §4.1 implies yes.
   - Recommendation: During deferral, `send_outbound_updates` sends only to GR-capable peers (those in `gr_states` as `Normal` or `Converged`). Non-GR peers are withheld and will get their full route set when `end_deferral()` fires.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test (`cargo test`) |
| Config file | none — `#[cfg(test)]` modules inline |
| Quick run command | `cargo test --lib -- gr` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| GR-08 | R bit set in GR capability when is_restarting=true | unit | `cargo test --lib -- gr_restarting_r_bit` | ❌ Wave 0 |
| GR-08 | R bit NOT set when is_restarting=false | unit | `cargo test --lib -- gr_normal_startup_no_r_bit` | ❌ Wave 0 |
| GR-09 | Non-GR peers withheld during deferral window | unit | `cargo test --lib -- selection_deferral_withholds_non_gr` | ❌ Wave 0 |
| GR-09 | Deferral ends when all GR peers send EoR | unit | `cargo test --lib -- selection_deferral_ends_on_all_eor` | ❌ Wave 0 |
| GR-09 | Deferral ends when timer fires | unit | `cargo test --lib -- selection_deferral_timer_fires` | ❌ Wave 0 |
| GR-10 | EoR sent to all peers after initial advertisement | unit | `cargo test --lib -- eor_sent_to_all_peers_on_restart` | ❌ Wave 0 |
| GR-11 | selection_deferral_time config field deserializes | unit | `cargo test --lib -- selection_deferral_time_config` | ❌ Wave 0 |
| GR-12 | Hard Reset capability (code 9) encodes/parses correctly | unit | `cargo test --lib -- hard_reset_capability` | ❌ Wave 0 |
| GR-12 | is_hard_reset() returns true for error_code=6,subcode=6 only | unit | `cargo test --lib -- notification_is_hard_reset` | ❌ Wave 0 |
| GR-13 | NOTIFICATION from GR peer triggers stale retention (not flush) | unit | `cargo test --lib -- notification_gr_peer_retains_stale` | ❌ Wave 0 |
| GR-13 | Hard Reset NOTIFICATION from GR peer triggers flush | unit | `cargo test --lib -- hard_reset_notification_flushes_routes` | ❌ Wave 0 |
| GR-13 | NOTIFICATION from non-GR peer triggers flush | unit | `cargo test --lib -- notification_non_gr_peer_flushes` | ❌ Wave 0 |
| GR-08..13 | Integration: OpenRouter restart in Containerlab | integration (manual) | `sudo bash labs/run-tests-gr.sh` (manual) | ✅ (extend existing) |

### Sampling Rate
- **Per task commit:** `cargo test --lib -- gr`
- **Per wave merge:** `cargo test`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] All unit tests above — written in new `#[cfg(test)]` blocks in `src/rib/manager.rs`, `src/bgp/fsm.rs`, `src/bgp/messages.rs`, `src/bgp/capabilities.rs`
- [ ] No new test files needed — follow existing inline test pattern (e.g., manager.rs has 100+ tests inline at the bottom)
- [ ] Extend `labs/run-tests-gr.sh` with restart and NOTIFICATION test cases (GR-08, GR-09, GR-10, GR-12, GR-13 integration scenarios)

---

## Sources

### Primary (HIGH confidence)
- Direct codebase inspection: `src/bgp/fsm.rs`, `src/bgp/capabilities.rs`, `src/bgp/messages.rs`, `src/rib/manager.rs`, `src/session.rs`, `src/config/types.rs`, `src/router.rs` — complete Phase 14 implementation reviewed
- CONTEXT.md (Phase 15) — all decisions locked, no discretion areas
- RFC 4724 §3, §4.1, §8 — restarting speaker requirements (well-established, HIGH confidence)
- RFC 8538 §3 — Hard Reset subcode and capability code 9 (HIGH confidence)

### Secondary (MEDIUM confidence)
- Established patterns from Phase 14 implementation (stalepath timers, GrState, EoR detection) — directly observable in codebase
- GoBGP/FRR state file approach for restart detection — MEDIUM (common pattern, not independently verified against official docs in this session)

### Tertiary (LOW confidence)
- None — all claims are based on direct codebase reading or RFC text.

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — Rust std + existing codebase patterns; no external dependencies added
- Architecture patterns: HIGH — derived from RFC 4724/8538 and direct codebase reading
- Pitfalls: HIGH — inferred from RFC exact wording and codebase structure

**Research date:** 2026-03-21
**Valid until:** 2026-06-21 (stable — RFCs and codebase don't change)
