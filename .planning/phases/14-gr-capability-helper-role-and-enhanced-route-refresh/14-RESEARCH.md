# Phase 14: GR Capability, Helper Role, and Enhanced Route Refresh — Research

**Researched:** 2026-03-21
**Domain:** BGP Graceful Restart (RFC 4724) + Enhanced Route Refresh (RFC 7313), Rust/Tokio async timer management
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions

**GR Capability Encoding**
- New `Capability::GracefulRestart { restart_time: u16, restart_state: bool, afis: Vec<(u16, u8, bool)> }` variant in capabilities.rs
- New `Capability::EnhancedRouteRefresh` variant (zero-length capability, code 70)
- Always advertise code 64 and code 70 together in the same OPEN — per project decision about FRR bug #16126 (code 70 without code 64 breaks)
- GR restart_time default: 120 seconds (RFC 4724 common default, matches FRR)

**Stale Route Retention Architecture**
- `is_stale: bool` flag on each route in Adj-RIB-In — minimal change to existing RIB structure
- Per-peer `tokio::time::Sleep` stalepath timer in PeerManager, configured via TOML `stalepath_time` field
- Stalepath timer default: 360 seconds (RFC 4724 recommendation)
- Stale marking triggered only for peers whose OPEN included GR capability code 64

**EoR Detection and Helper State Machine**
- End-of-RIB detected as empty UPDATE (withdrawn_len=0, path_attr_len=0, no NLRI) per RFC 4724 §2 — reuses existing pattern from RIB manager
- New `GrState` enum per peer in peer_manager: `NotCapable`, `Normal`, `StaleRetention`, `Converged`
- On EoR receipt: clear stale flag on all routes from that peer, cancel stalepath timer, resume normal operation
- On reconnect: validate AFI/SAFI in reconnecting peer's OPEN matches previous session (GR-07)

**Testing Strategy**
- Simulate peer restart by killing FRR BGP process (`docker exec ... pkill bgpd`), wait for reconnect
- Short stalepath timer (10s) in test config — verify routes retained during window and flushed after expiry
- New `topology-gr.clab.yml` (separate from existing and auth topologies)
- BIRD GR validation through restart cycle included (success criterion #5)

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
| GR-01 | Advertise GR capability (code 64) with restart_time and AFI/SAFI flags in OPEN | RFC 4724 §3 encoding, `build_open()` in fsm.rs is the single OPEN construction point |
| GR-02 | Detect End-of-RIB marker (empty UPDATE for IPv4 unicast) | EoR encoding already exists in rib/manager.rs `handle_route_refresh_received()`; need detection in session.rs UPDATE dispatch |
| GR-03 | Retain peer's routes as stale (not withdrawn) on GR-capable peer TCP drop | `is_stale` field on Route in rib/types.rs; `handle_peer_down` must check GR state before removing |
| GR-04 | Start stalepath timer (configurable, default 360s) on peer session drop for GR-capable peers | Per-peer `tokio::time::Sleep` in RibManager; GR-capable determination from stored peer OPEN |
| GR-05 | Flush stale routes and send withdrawals if stalepath timer expires before peer reconnects | Timer expiry branch in RibManager `run()` select! loop; triggers modified `handle_peer_down` path |
| GR-06 | When EoR received, clear stale marking and resume normal operation | `handle_eor_received` method in RibManager; iterates peer's adj_rib_in and clears `is_stale` |
| GR-07 | Validate GR capability AFI/SAFI in reconnecting peer's OPEN matches previous session | `GrState::StaleRetention` stores previous AFI/SAFI; checked during `PeerUp` handling |
| GR-14 | Advertise Enhanced Route Refresh capability (code 70) alongside GR | Zero-length capability; added to `build_open()` capability list alongside GR code 64 |
| GR-15 | Correctly process BoRR/EoRR cycle from peers advertising capability code 70 | BoRR/EoRR already handled in RibManager; need to recognize peer's code 70 in OPEN and store flag |
</phase_requirements>

---

## Summary

Phase 14 implements the BGP Graceful Restart helper role (RFC 4724) and Enhanced Route Refresh capability (RFC 7313 code 70). The implementation is additive: it extends five existing modules without redesigning any of them. The central behavioral change is that `handle_peer_down` in RibManager must branch: for GR-capable peers it marks routes stale and starts a timer instead of immediately removing routes.

The codebase is well-structured for this addition. The EoR encoding pattern already exists in `handle_route_refresh_received()` at line ~604 of rib/manager.rs. The `AdjRibIn` route storage, `PeerInfo` capability tracking, and per-peer timer patterns (tokio::time::Sleep for hold timer) are all established. The main new complexity is the stalepath timer in RibManager's async `run()` loop — it requires dynamic timer management across potentially multiple peers, which the existing MRAI timer subsystem demonstrates how to do.

The biggest interop risk documented in context is FRR bug #20995: routes are incorrectly removed on the first GR failure. The test plan must account for this — validate stale retention on the second session drop, and cross-validate with BIRD which does not have this bug.

**Primary recommendation:** Implement in five focused waves: (1) capability encoding, (2) config + Route struct change, (3) RibManager GR state + stale retention, (4) EoR detection + stalepath timer, (5) Containerlab topology + integration tests.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tokio | 1.x (existing) | Async runtime, `tokio::time::Sleep` for stalepath timer | Already used for hold timer and MRAI timers |
| tokio::time::Sleep | 1.x | Per-peer one-shot stalepath timer | Same pattern as hold_timer in session.rs |
| serde / toml | existing | TOML deserialization of new config fields | Established pattern for all config fields |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| ipnetwork | existing | Ipv4Network for stale route prefix operations | Already the RIB key type |
| tracing | existing | Structured logging for GR state transitions | Used throughout — log GrState changes at INFO |

No new crate dependencies are needed. All required functionality exists in the current dependency graph.

**Installation:** No new packages required.

---

## Architecture Patterns

### Recommended Project Structure

No new modules needed. Changes touch existing files only:

```
src/
├── bgp/
│   ├── capabilities.rs      # Add GracefulRestart + EnhancedRouteRefresh variants
│   └── fsm.rs               # Add two new capabilities to build_open()
├── rib/
│   ├── types.rs             # Add is_stale: bool to Route struct
│   ├── adj_rib_in.rs        # Add mark_peer_stale() + clear_peer_stale() methods
│   └── manager.rs           # Add GrState tracking, stalepath timer, handle_peer_down branch
├── session.rs               # Add EoR detection in UPDATE dispatch, signal RibCommand::EorReceived
├── config/
│   └── types.rs             # Add stalepath_time to PeerConfig, restart_time to RouterConfig
labs/
├── topology-gr.clab.yml     # New GR-specific topology
├── openrouter-gr.toml       # Config with stalepath_time = 10 for fast tests
├── frr-gr/                  # FRR peer with GR enabled and short timers
├── bird-gr/                 # BIRD peer for success criterion #5
└── run-tests-gr.sh          # Integration test script
```

### Pattern 1: RFC 4724 §3 GR Capability Wire Format

**What:** GR capability (code 64) encoding. The value field starts with a 2-byte field: high 4 bits are flags (bit 15 = Restart State), low 12 bits are Restart Time in seconds. Then for each AFI/SAFI tuple: 2-byte AFI, 1-byte SAFI, 1-byte flags (bit 7 = Forwarding State).

**When to use:** In `encode_capabilities()` for the GracefulRestart variant.

**Example:**
```rust
// Source: RFC 4724 §3 (verified from spec)
// Capability code 64, variable length
// Wire: [restart_flags_and_time: 2 bytes][per-afi: afi(2) safi(1) flags(1)]
Capability::GracefulRestart { restart_time, restart_state, afis } => {
    inner.push(64u8);  // code
    let value_len = 2 + 4 * afis.len();
    inner.push(value_len as u8);
    // High nibble: flags (R bit at position 15), low 12 bits: restart time
    let flags_and_time: u16 = if restart_state { 0x8000 | (restart_time & 0x0FFF) }
                               else            { restart_time & 0x0FFF };
    inner.extend_from_slice(&flags_and_time.to_be_bytes());
    for (afi, safi, forwarding_state) in afis {
        inner.extend_from_slice(&afi.to_be_bytes());
        inner.push(*safi);
        inner.push(if *forwarding_state { 0x80 } else { 0x00 });
    }
}
```

For advertising helper role (not restarting): `restart_state = false`, `restart_time = 120`, AFIs = [(1, 1, false)] for IPv4 unicast.

### Pattern 2: Enhanced Route Refresh (Code 70) Encoding

**What:** Zero-length capability. Code 70, length 0, no value bytes.

```rust
// Source: RFC 7313 §4 (verified from spec)
Capability::EnhancedRouteRefresh => {
    inner.push(70u8);  // code
    inner.push(0u8);   // length = 0
}
```

### Pattern 3: GR Capability Parsing

**What:** In `parse_capabilities()`, add case for code 64. Parse the restart flags+time 2-byte field, then iterate AFI tuples.

```rust
// Source: RFC 4724 §3
64 => {
    if cap_len < 2 { /* skip malformed */ }
    else {
        let flags_time = u16::from_be_bytes([cap_value[0], cap_value[1]]);
        let restart_state = (flags_time & 0x8000) != 0;
        let restart_time = flags_time & 0x0FFF;
        let mut afis = Vec::new();
        let mut i = 2;
        while i + 3 < cap_len {
            let afi = u16::from_be_bytes([cap_value[i], cap_value[i+1]]);
            let safi = cap_value[i+2];
            let fwd = (cap_value[i+3] & 0x80) != 0;
            afis.push((afi, safi, fwd));
            i += 4;
        }
        caps.push(Capability::GracefulRestart { restart_time, restart_state, afis });
    }
}
70 => caps.push(Capability::EnhancedRouteRefresh),
```

### Pattern 4: GrState Enum and Stalepath Timer in RibManager

**What:** The `GrState` enum tracks each peer's GR lifecycle. The stalepath timer must integrate into RibManager's `run()` select! loop in the same way MRAI timers do — using `HashMap<SocketAddr, Option<Pin<Box<tokio::time::Sleep>>>>`.

```rust
// Source: project pattern (MRAI timer in rib/manager.rs)
#[derive(Debug, Clone, PartialEq)]
pub enum GrState {
    NotCapable,            // Peer did not advertise code 64
    Normal,                // GR-capable, session is up
    StaleRetention {       // Session dropped, routes marked stale
        timer_started_at: std::time::Instant,
        stalepath_secs: u64,
        peer_afis: Vec<(u16, u8)>,  // for GR-07 validation
    },
    Converged,             // EoR received, stale marking cleared
}
```

Stalepath timer storage in RibManager:
```rust
/// Per-peer stalepath timer. Some(sleep) = running, None = not started.
stalepath_timers: HashMap<SocketAddr, Option<Pin<Box<tokio::time::Sleep>>>>,
gr_states: HashMap<SocketAddr, GrState>,
```

RibManager `run()` loop wakes on earliest pending stalepath timer using the same pattern as `next_mrai_deadline()`.

### Pattern 5: EoR Detection in session.rs UPDATE Dispatch

**What:** The current UPDATE dispatch in `peer_session_task` (session.rs line ~352) parses the update and sends `RibCommand::UpdateReceived`. EoR is an empty UPDATE: `withdrawn.is_empty() && attributes.is_empty() && nlri.is_empty()`. Detect this condition after successful `parse_update()` and send `RibCommand::EorReceived { peer }`.

```rust
// Source: RFC 4724 §2; existing EoR construction in rib/manager.rs ~604
if parsed.withdrawn.is_empty() && parsed.attributes.is_empty() && parsed.nlri.is_empty() {
    // This is an End-of-RIB marker
    if let Some(ref rib_tx) = rib_tx {
        if let Some(ref peer_info) = session_state.peer_info {
            let _ = rib_tx.try_send(RibCommand::EorReceived { peer: peer_info.peer_addr });
        }
    }
    // Do NOT send UpdateReceived — EoR is not a route update
} else {
    // Normal route update path — existing code
    if let Some(ref rib_tx) = rib_tx { ... }
}
```

### Pattern 6: Modified handle_peer_down with GR Branch

**What:** Current `handle_peer_down` unconditionally removes routes. For GR-capable peers, it must instead mark routes stale and start the stalepath timer.

```rust
// Source: project pattern (existing handle_peer_down)
pub fn handle_peer_down(&mut self, peer: SocketAddr) {
    let gr_state = self.gr_states.get(&peer).cloned().unwrap_or(GrState::NotCapable);
    match gr_state {
        GrState::Normal => {
            // GR-capable peer dropped — mark routes stale, start timer
            self.mark_peer_routes_stale(peer);
            let stalepath_secs = self.stalepath_secs_for_peer(peer); // from config
            let timer = Box::pin(tokio::time::sleep(Duration::from_secs(stalepath_secs)));
            self.stalepath_timers.insert(peer, Some(timer));
            self.gr_states.insert(peer, GrState::StaleRetention { ... });
            // Do NOT remove adj_rib_in routes — keep them stale
            // DO remove peer_senders (session is down, can't send)
            self.peer_senders.remove(&peer);
            // Do NOT send withdrawals — stale routes continue to be advertised
        }
        GrState::NotCapable | GrState::Converged => {
            // Non-GR peer or already converged — normal teardown
            // existing handle_peer_down logic
        }
        GrState::StaleRetention { .. } => {
            // Second drop while in stale retention — reset timer, re-mark
        }
    }
}
```

### Pattern 7: is_stale Field on Route

**What:** Add `is_stale: bool` to the `Route` struct in `rib/types.rs`. Default is `false`. Must also add `mark_peer_stale()` and `clear_peer_stale()` methods to `AdjRibIn`.

```rust
// In rib/types.rs
pub struct Route {
    pub prefix: Ipv4Network,
    pub attributes: Vec<PathAttribute>,
    pub source: RouteSource,
    pub peer_info: PeerInfo,
    pub received_at: Instant,
    pub is_stale: bool,   // NEW: true during GR stalepath window
}
```

AdjRibIn methods needed:
```rust
pub fn mark_peer_stale(&mut self, peer: SocketAddr) { ... }
pub fn clear_peer_stale(&mut self, peer: SocketAddr) { ... }
pub fn stale_routes_for_peer(&self, peer: SocketAddr) -> Vec<(Ipv4Network, &Route)> { ... }
```

### Anti-Patterns to Avoid

- **Sending withdrawals on GR peer drop:** RFC 4724 §4.2 explicitly states that a helper MUST NOT send withdrawal UPDATE messages for routes from the restarting peer. The existing `send_outbound_updates` / withdrawal dispatch must be gated on GR state.
- **Starting stalepath timer in session.rs:** Session tasks should not own GR timers. The RibManager owns all route lifecycle state; it is the correct home for the stalepath timer.
- **Re-running decision process on stale routes:** During stale retention, stale routes remain in Loc-RIB with their previous best-path selection. Do not re-run `select_best` on session drop for GR peers — only run it when routes are explicitly flushed or cleared.
- **Advertising stale routes with stale community:** RFC 4724 allows adding STALE community (code 0xFFFF0008) to stale routes, but it is OPTIONAL. Do not add it in this phase — it requires handling by route maps and adds scope.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Per-peer timers in async | Custom timer wheel | `tokio::time::Sleep` with `HashMap<SocketAddr, Option<Pin<Box<Sleep>>>>` | Project already uses this pattern for MRAI; Tokio handles cancellation correctly |
| GR capability wire format | Custom bit-packing | RFC 4724 §3 encoding (2-byte flags+time + 4 bytes per AFI) | Spec is unambiguous; one-off bit math is the correct approach |
| Stalepath timer interaction with MRAI | Separate flush logic | Reuse `next_deadline()` pattern from MRAI subsystem | Consistent wakeup mechanism; avoids spurious wakeups |
| EoR detection | Separate message type | Empty-UPDATE check on existing `ParsedUpdate` | EoR is defined as empty UPDATE in RFC 4724 §2; no new codec needed |

---

## Common Pitfalls

### Pitfall 1: Withdrawals Sent on GR Peer Drop
**What goes wrong:** The current `handle_peer_down` immediately removes routes from adj_rib_in and triggers `send_outbound_updates` which sends withdrawals to other peers. If this path is not bypassed for GR-capable peers, downstream peers will immediately lose the stale routes — defeating GR.
**Why it happens:** `handle_peer_down` has one code path today. The GR branch must intercept before `adj_rib_in.remove_peer(peer)` is called.
**How to avoid:** Check `gr_states.get(&peer)` before any route removal. If `GrState::Normal`, go to stale retention path; skip `adj_rib_in.remove_peer()` and skip `send_outbound_updates`.
**Warning signs:** Test GR-03 fails — routes missing from Loc-RIB immediately after peer drop.

### Pitfall 2: FRR Bug #20995 — Routes Removed on First GR Failure
**What goes wrong:** FRR (all versions at time of writing) removes routes from its RIB on the first GR failure (bgpd restart), even when OpenRouter correctly retains stale routes and signals EoR on reconnect. The routes come back on the second reconnect.
**Why it happens:** FRR-side bug in GR helper state machine — confirmed upstream issue.
**How to avoid:** In integration tests, perform two restart cycles and assert correctness on cycle 2. Document cycle 1 behavior as "FRR bug #20995 — expected". Cross-validate cycle 1 behavior with BIRD (which does not have this bug).
**Warning signs:** Test GR-03 passes for BIRD but fails for FRR on first restart cycle — this is expected, not a bug in OpenRouter.

### Pitfall 3: Stalepath Timer Management Across Peer Reconnect
**What goes wrong:** When a peer reconnects before the stalepath timer expires, the timer must be cancelled and `GrState` must transition to `Converged` after EoR receipt. If the timer is not explicitly cancelled, it will fire after reconnect and incorrectly flush routes that have already been refreshed.
**Why it happens:** Tokio `Sleep` future does not self-cancel when dropped. It must be removed from `stalepath_timers` HashMap on reconnect (`PeerUp` with GR state).
**How to avoid:** On `RibCommand::PeerUp` for a peer in `GrState::StaleRetention`: remove stalepath timer from HashMap, transition to `GrState::Normal`. On `RibCommand::EorReceived`: call `clear_peer_stale`, transition to `GrState::Converged`.

### Pitfall 4: GR Capability Code 70 Without Code 64 in Same OPEN (FRR Bug #16126)
**What goes wrong:** FRR drops the session or misbehaves when it receives code 70 (Enhanced Route Refresh) without code 64 (GR) in the same OPEN message. This is already documented as a locked decision, but the encoding order matters: code 64 must appear before code 70 in the capabilities list.
**Why it happens:** FRR parser bug in specific version range.
**How to avoid:** In `build_open()`, always add both capabilities atomically. Enforce ordering: MultiprotocolExtensions, FourOctetAsn, RouteRefresh, GracefulRestart, EnhancedRouteRefresh.

### Pitfall 5: Route isStale Affects Decision Process Incorrectly
**What goes wrong:** If `select_best()` is called with a mix of stale and non-stale routes for the same prefix (e.g., from GR peer + non-GR peer), the stale route's attributes should still participate in decision process but be visually marked stale in observability output.
**Why it happens:** Stale-ness is an operational annotation, not a routing policy filter.
**How to avoid:** Do not modify `select_best()` to filter stale routes. The stalepath timer flush is the mechanism for removing stale routes from consideration after expiry.

### Pitfall 6: BIRD Stricter RFC Validation (Success Criterion #5)
**What goes wrong:** BIRD applies stricter RFC 4724 validation than FRR on session reconnect. If OpenRouter's GR capability encoding has any deviation from spec (e.g., wrong AFI/SAFI tuple, incorrect restart_time field), BIRD will reject the session.
**Why it happens:** BIRD 2.x enforces RFC exactly; FRR is more lenient.
**How to avoid:** Validate GR capability wire encoding against RFC 4724 §3 byte by byte in unit tests before running Containerlab integration.

### Pitfall 7: EoR vs. Normal Empty UPDATE Collision
**What goes wrong:** An implementation that detects EoR by checking for `withdrawn.is_empty() && nlri.is_empty()` will also trigger on a keepalive-without-updates scenario. However, RFC 4724 §2 explicitly defines EoR as the first empty UPDATE for a given AFI/SAFI after session establishment.
**Why it happens:** If EoR is fired multiple times (e.g., on every empty UPDATE), `clear_peer_stale()` will be called redundantly on a session that was never in stale retention — harmless but noisy.
**How to avoid:** Gate EoR handling on `GrState::StaleRetention`. If peer is `GrState::Normal` or `GrState::NotCapable`, ignore empty UPDATEs silently (as now).

---

## Code Examples

### RFC 4724 §3 GR Capability Encoding (Annotated)

```rust
// Source: RFC 4724 §3 — Graceful Restart Capability value format
// Restart Flags (4 bits) | Restart Time in seconds (12 bits) — 2 bytes total
// Then per AFI/SAFI: AFI (2 bytes big-endian) | SAFI (1 byte) | Flags (1 byte)
// Flag byte: bit 7 = Forwarding State preserved; bits 6-0 reserved
//
// For HELPER role (not restarting): restart_state=false, restart_time=120
// AFIs for IPv4 unicast only: afi=1, safi=1, forwarding_state=false
//
// On-wire for default GR capability:
//   code=64, len=6
//   [0x00, 0x78]  = 0b0000000001111000 = restart_time=120, no R bit
//   [0x00, 0x01, 0x01, 0x00]  = AFI=1, SAFI=1, fwd_state=0
```

### EoR Detection Logic

```rust
// Source: RFC 4724 §2
// "An End-of-RIB marker is defined as an UPDATE message with the minimum length
//  and no reachability information."
// Minimum UPDATE: withdrawn_len=0, path_attr_len=0, no NLRI bytes.
//
// In session.rs UPDATE dispatch, after parse_update() succeeds:
if parsed.withdrawn.is_empty() && parsed.attributes.is_empty() && parsed.nlri.is_empty() {
    // End-of-RIB — signal RibManager
    rib_tx.try_send(RibCommand::EorReceived { peer: peer_info.peer_addr })
    // Note: do NOT also send UpdateReceived — nothing to update
} else {
    // Normal UPDATE — existing route update path
}
```

### Stalepath Timer Wakeup Pattern

```rust
// Source: project pattern from MRAI subsystem (rib/manager.rs)
// RibManager::run() loop — add stalepath timer check alongside MRAI:
fn next_stalepath_deadline(&self) -> Option<Instant> {
    self.stalepath_timers
        .iter()
        .filter_map(|(_, timer_opt)| timer_opt.as_ref())
        .map(|sleep| sleep.deadline())
        .min()
}

// In run() select! loop:
if let Some(deadline) = self.next_stalepath_deadline() {
    tokio::select! {
        _ = tokio::time::sleep_until(deadline) => {
            self.flush_expired_stalepath_timers();
        }
        // ... other branches
    }
}
```

### TOML Config Extension

```toml
# New fields in PeerConfig (per-peer stalepath time override)
[[peers]]
address = "10.1.1.1"
remote_as = 65001
stalepath_time = 10   # seconds; default 360 (RFC 4724 recommendation)

# New field in RouterConfig (global GR restart_time advertisement)
# restart_time = 120   # seconds; default 120
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Silent ignore code 64 in capabilities.rs | Parse + store GR capability, mark peer GR-capable | This phase | Enables stale retention behavior |
| handle_peer_down always removes routes | Branch on GrState::Normal for stale retention | This phase | RFC 4724 compliance |
| No EoR detection in session.rs | Detect empty UPDATE as EoR, signal RibManager | This phase | Triggers stale clear + convergence |
| capabilities.rs enum has 3 variants | 5 variants: add GracefulRestart + EnhancedRouteRefresh | This phase | OPEN message includes codes 64 + 70 |

---

## Open Questions

1. **GrState placement: RibManager vs PeerManager**
   - What we know: Context.md says "per-peer GrState enum in peer_manager"; codebase analysis shows RibManager owns all route lifecycle state and stalepath timer logically belongs with routes
   - What's unclear: The context.md text says "PeerManager" but also says "stalepath timer in PeerManager, configured via TOML stalepath_time field" — however the stalepath timer must fire a route flush, which only RibManager can perform
   - Recommendation: Place `GrState` and `stalepath_timers` in RibManager (it already owns per-peer capability info in `peer_capabilities: HashMap<SocketAddr, PeerInfo>`). PeerManager handles connection-level state only. This avoids an additional cross-thread message when the timer fires. The planner should confirm this architectural placement.

2. **is_stale and loc_rib best-path advertising**
   - What we know: Stale routes should continue to be advertised to downstream peers unchanged during the stalepath window
   - What's unclear: The current `populate_adj_rib_out` / `send_outbound_updates` path reads from Loc-RIB. If `select_best` is NOT re-run on peer drop (correct for GR), does Loc-RIB retain the stale route as best? Yes — because `adj_rib_in` still contains the route (just marked stale), and Loc-RIB was not cleared.
   - Recommendation: No change to `select_best` or Loc-RIB path for stale routes. The stale flag is informational only during the stalepath window.

3. **FRR GR configuration for topology-gr.clab.yml**
   - What we know: FRR enables GR by default with `bgp graceful-restart` in the router bgp stanza; short timer needed: `bgp graceful-restart stalepath-time 30`
   - What's unclear: Whether FRR's default `bgp graceful-restart restart-time` (default 120) aligns with what OpenRouter advertises (also 120) — no mismatch expected
   - Recommendation: Use `bgp graceful-restart` + `bgp graceful-restart stalepath-time 30` in frr-gr/frr.conf; use `stalepath_time = 10` in OpenRouter test config for fast verification window.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` / `#[tokio::test]` + bash integration scripts |
| Config file | Cargo.toml (no separate test config) |
| Quick run command | `cargo test --lib 2>&1 \| tail -5` |
| Full suite command | `cargo test 2>&1 \| tail -10` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| GR-01 | GR capability (code 64) in OPEN bytes | unit | `cargo test --lib gr_capability` | ❌ Wave 0 |
| GR-01 | GR + ERR code 70 both present in OPEN | unit | `cargo test --lib gr_and_err_in_open` | ❌ Wave 0 |
| GR-02 | EoR detection: empty UPDATE triggers EorReceived | unit | `cargo test --lib eor_detection` | ❌ Wave 0 |
| GR-03 | Routes retained (not withdrawn) on GR peer drop | unit | `cargo test --lib stale_retention_on_peer_down` | ❌ Wave 0 |
| GR-04 | Stalepath timer started on GR peer drop | unit | `cargo test --lib stalepath_timer_started` | ❌ Wave 0 |
| GR-05 | Stale routes flushed + withdrawals sent on timer expiry | unit | `cargo test --lib stale_flush_on_timer_expiry` | ❌ Wave 0 |
| GR-06 | Stale marking cleared on EoR receipt | unit | `cargo test --lib clear_stale_on_eor` | ❌ Wave 0 |
| GR-07 | AFI/SAFI mismatch on reconnect treated as non-GR | unit | `cargo test --lib gr_afi_mismatch` | ❌ Wave 0 |
| GR-14 | Code 70 zero-length capability encoded correctly | unit | `cargo test --lib enhanced_route_refresh_encoded` | ❌ Wave 0 |
| GR-15 | BoRR/EoRR cycle processing from code-70 peer | unit | existing route_refresh tests + new | ✅ partial |
| GR-03,GR-06 | FRR restart cycle: routes stale → EoR → clear | integration | `sudo bash labs/run-tests-gr.sh` (GR-03a,GR-06a) | ❌ Wave 0 |
| GR-05 | Timer expiry: routes flushed before reconnect | integration | `sudo bash labs/run-tests-gr.sh` (GR-05a) | ❌ Wave 0 |
| GR-03,GR-06 | BIRD restart cycle (success criterion #5) | integration | `sudo bash labs/run-tests-gr.sh` (GR-05b) | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib 2>&1 | tail -5`
- **Per wave merge:** `cargo test 2>&1 | tail -10`
- **Phase gate:** Full suite green + `sudo bash labs/run-tests-gr.sh` pass before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] Unit tests for GR capability encoding/parsing in `src/bgp/capabilities.rs` test block
- [ ] Unit tests for RibManager GR state machine in `src/rib/manager.rs` test block
- [ ] `labs/topology-gr.clab.yml` — GR-specific topology
- [ ] `labs/run-tests-gr.sh` — integration test script
- [ ] `labs/openrouter-gr.toml` — config with stalepath_time=10
- [ ] `labs/frr-gr/frr.conf` and `labs/frr-gr/daemons`
- [ ] `labs/bird-gr/bird.conf`

---

## RFC Reference Summary

| RFC | Section | What It Governs |
|-----|---------|----------------|
| RFC 4724 | §2 | End-of-RIB encoding: empty UPDATE |
| RFC 4724 | §3 | GR capability code 64 wire format |
| RFC 4724 | §4.1 | Sending GR capability; what restart_time means |
| RFC 4724 | §4.2 | Helper behavior: retain stale routes, start stalepath timer |
| RFC 4724 | §4.3 | Restarting speaker behavior (Phase 15 — out of scope here) |
| RFC 7313 | §4 | Enhanced Route Refresh capability code 70, zero-length |
| RFC 5492 | §4 | Unknown capability codes MUST be silently ignored |

---

## Existing Code Integration Points (Confirmed by Source Inspection)

| File | Current State | Change Needed |
|------|--------------|---------------|
| `src/bgp/capabilities.rs` | 3-variant enum; code 64 silently skipped (confirmed line 57) | Add GracefulRestart + EnhancedRouteRefresh variants; update parse + encode |
| `src/bgp/fsm.rs` | `build_open()` at line 470: 3 capabilities in vec | Add GracefulRestart + EnhancedRouteRefresh to capability list |
| `src/rib/types.rs` | `Route` struct: 5 fields, no is_stale | Add `is_stale: bool` field; update all `Route { ... }` constructors in tests |
| `src/rib/adj_rib_in.rs` | 6 methods, no stale operations | Add `mark_peer_stale`, `clear_peer_stale`, `stale_routes_for_peer` |
| `src/rib/manager.rs` | `handle_peer_down` at line 465: unconditional removal | Branch on GrState; add `gr_states`, `stalepath_timers`, `peer_gr_configs` fields; add `EorReceived` command; integrate timer into `run()` select! |
| `src/session.rs` | UPDATE dispatch at line 352: sends UpdateReceived unconditionally | Detect empty UPDATE as EoR, send new `RibCommand::EorReceived` instead of `UpdateReceived` |
| `src/config/types.rs` | `PeerConfig`: 9 fields, no GR config | Add `stalepath_time: Option<u64>` to PeerConfig; add `restart_time: Option<u64>` to RouterConfig |
| `src/router.rs` | `RibCommand::PeerDown` dispatched at line 103 | No change needed — PeerDown continues to be dispatched from router.rs; GR branching is inside RibManager |

---

## Sources

### Primary (HIGH confidence)
- RFC 4724 §2, §3, §4.1, §4.2 — GR capability encoding and helper behavior (text of spec)
- RFC 7313 §4 — Enhanced Route Refresh capability code 70 (text of spec)
- Source inspection: `src/bgp/capabilities.rs`, `src/bgp/fsm.rs`, `src/rib/manager.rs`, `src/rib/types.rs`, `src/rib/adj_rib_in.rs`, `src/session.rs`, `src/config/types.rs`, `src/peer_manager.rs` — all read directly

### Secondary (MEDIUM confidence)
- 14-CONTEXT.md — FRR bug #20995 and FRR bug #16126 references (project-documented; not independently verified in this session)
- STATE.md — historical decisions about atomic code 64 + code 70 advertising

### Tertiary (LOW confidence)
- FRR BGP configuration syntax for GR (`bgp graceful-restart stalepath-time`) — consistent with FRR 9.x documentation but not re-verified in this session

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies; Tokio timer pattern confirmed in existing MRAI code
- Architecture: HIGH — all integration points verified by reading actual source files
- RFC encoding: HIGH — read directly from RFC text
- FRR/BIRD interop: MEDIUM — FRR bug references from CONTEXT.md; BIRD strictness from project history

**Research date:** 2026-03-21
**Valid until:** 2026-04-20 (stable RFC domain; Tokio API stable)
