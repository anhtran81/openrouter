# Phase 15: GR Restarting Speaker and NOTIFICATION GR - Context

**Gathered:** 2026-03-21
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase implements the GR restarting speaker role (RFC 4724) and NOTIFICATION-based Graceful Restart (RFC 8538). OpenRouter will set the R bit on restart, defer route selection until GR-capable peers send EoR or the Selection Deferral Timer fires, send EoR after initial route advertisement, and handle NOTIFICATION messages from GR peers as graceful events unless Hard Reset is signaled.

</domain>

<decisions>
## Implementation Decisions

### Restarting Speaker State Management
- Detect restart via persistent state file (`/tmp/openrouter-gr-state`) written on clean shutdown; presence on startup means we are restarting
- Global Selection Deferral Timer in `router.rs` — defer best-path selection until all GR-capable peers send EoR or timer fires
- Selection Deferral Timer default: 360 seconds (configurable via `selection_deferral_time` in config)
- Send EoR (empty UPDATE) to all peers after completing initial route advertisement to each peer following restart

### NOTIFICATION-based Graceful Restart (RFC 8538)
- Send CEASE NOTIFICATION with subcode 6 (Hard Reset) for non-graceful shutdowns; other CEASE subcodes treated as graceful for GR-capable peers
- Receiving NOTIFICATION from a GR-capable peer: retain stale routes (same as TCP drop) unless Hard Reset subcode 6 is present
- Advertise Hard Reset capability alongside GR capability in OPEN (zero-length capability, signals RFC 8538 support)
- Non-GR peers sending NOTIFICATION: treat as session down with immediate route withdrawal (existing behavior unchanged)

### Testing Strategy
- Test OpenRouter restart by stopping and restarting the OpenRouter container in Containerlab; verify R bit in reconnect OPEN, route deferral, EoR sent
- Test NOTIFICATION GR by configuring FRR to send CEASE NOTIFICATION; verify OpenRouter retains stale routes
- Extend existing `topology-gr.clab.yml` with additional test cases in `run-tests-gr.sh`
- Selection Deferral Timer test with short timer (10s), verify non-GR peers don't receive routes until timer fires or all GR peers send EoR

### Claude's Discretion
No items deferred to Claude's discretion — all questions answered directly.

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `Capability::GracefulRestart { restart_time, restart_state, .. }` — `restart_state` (R bit) already parsed and encoded (Phase 14)
- `build_open()` in `src/bgp/fsm.rs` — currently hardcodes `restart_state: false`; change to `true` when restarting
- `GrState` enum in `src/rib/manager.rs` — helper state machine from Phase 14
- `handle_eor_received` in `src/rib/manager.rs` — EoR handling for helper role
- End-of-RIB construction in `src/rib/manager.rs` — empty UPDATE pattern
- `NotificationMessage` in `src/bgp/messages.rs` — NOTIFICATION encoding/decoding
- `Event::NotifyMsg(notif)` in `src/bgp/fsm.rs` — NOTIFICATION event handling

### Established Patterns
- Timers: `std::time::Instant` deadlines checked in select! loop (stalepath timer pattern from Phase 14)
- Config: serde `#[serde(default)]` for optional fields
- State: per-peer tracking in RibManager via `peer_capabilities` HashMap

### Integration Points
- `router.rs` — Selection Deferral Timer, restart detection, EoR generation after initial advertisement
- `bgp/fsm.rs` — `build_open()` to set R bit conditionally; NOTIFICATION handling to distinguish Hard Reset
- `session.rs` — NOTIFICATION dispatch to distinguish graceful vs hard reset
- `rib/manager.rs` — handle NOTIFICATION-based stale retention; track which peers have sent EoR for deferral
- `bgp/messages.rs` — Hard Reset subcode constant
- `config/types.rs` — `selection_deferral_time` field

</code_context>

<specifics>
## Specific Ideas

- The R bit in GR capability must only be set during restart — normal startup should advertise `restart_state: false` (helper-only)
- Hard Reset (subcode 6) is defined in RFC 8538 — ensure the CEASE error code (6) and Hard Reset subcode (6) are correctly distinguished
- EoR must be sent to ALL peers, not just GR-capable ones — per RFC 4724 §3

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
