# Phase 18: Capability Negotiation - Research

**Researched:** 2026-03-22
**Domain:** BGP OPEN capability advertisement and per-peer IPv6 capability gating (RFC 4760, RFC 4724)
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — pure infrastructure phase, all implementation choices are at Claude's discretion.

### Claude's Discretion
All implementation choices are at Claude's discretion. Key areas include:
- How to conditionally include `MultiprotocolExtensions { afi: 2, safi: 1 }` in `build_open` based on peer/session config
- Where to store and check the `peer_supports_ipv6_unicast` flag (likely in session or FSM state)
- How to gate IPv6 UPDATE dispatch on the flag (likely in the UPDATE sending path)
- How to extend GR capability's `afis` vec to include `(2, 1, false)` when IPv6 is configured

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| CAP-01 | Router advertises Multiprotocol Extensions capability (AFI=2, SAFI=1) in OPEN message | `build_open()` in `src/bgp/fsm.rs:479` constructs the capability vec; adding `MultiprotocolExtensions { afi: 2, safi: 1 }` there (conditionally when IPv6 is configured) satisfies this requirement |
| CAP-02 | Router gates IPv6 UPDATE dispatch on negotiated multiprotocol capability | `PeerInfo` in `src/rib/types.rs` is the natural home for `peer_supports_ipv6_unicast: bool`; `send_outbound_updates()` in `src/rib/manager.rs:964` is the single dispatch point to gate |
| CAP-03 | Router includes IPv6 AFI/SAFI in GR capability per-AFI list when both GR and MP-BGP are configured | `build_open()` constructs `GracefulRestart { afis: vec![(1, 1, false)] }` at line 493; adding `(2, 1, false)` to afis when IPv6 is configured satisfies this requirement |
</phase_requirements>

## Summary

Phase 18 is a focused capability negotiation phase. All protocol machinery (capability encoding/parsing, OPEN building, session state) already exists and is correct for IPv4. The work is entirely additive: three places in the codebase need small modifications, and one new field needs propagating through the session-to-RIB pipeline.

The key insight is that "IPv6 configured" needs a definition. Since `PeerConfig` and `RouterConfig` are IPv4-only structs (Phase 22 will change that), the simplest correct definition for Phase 18 is a boolean flag `enable_ipv6: bool` on `PeerConfig` (or a router-global `enable_ipv6: bool` on `RouterConfig`). This allows tests to exercise both the "IPv6 enabled" and "IPv6 disabled" cases without requiring full IPv6 transport infrastructure.

The `peer_supports_ipv6_unicast` flag follows the exact same pattern as `peer_supports_gr`, `peer_supports_route_refresh`, and `peer_supports_enhanced_route_refresh` already established in `SessionState` and `PeerInfo`. The gating in `send_outbound_updates()` is straightforward: skip IPv6 routes for peers where `peer_capabilities[peer_addr].peer_supports_ipv6_unicast == false`. Since IPv6 RIBs do not exist yet (Phase 19), the gating in Phase 18 is a no-op in practice but establishes the correct guard for Phase 19 onward.

**Primary recommendation:** Add `enable_ipv6: bool` to `PeerConfig` (default `false`), wire it through `Fsm::new()` (or pass it to `build_open()`), add `peer_supports_ipv6_unicast: bool` to `PeerInfo` and `SessionState`, then add a guard in `send_outbound_updates()`.

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| Rust std | n/a | Boolean flag, Vec manipulation | Entire phase is pure Rust logic changes |
| Existing `capabilities.rs` | project-internal | `Capability` enum, `encode_capabilities`, `parse_capabilities` | Already handles code 1 (multiprotocol) and code 64 (GR); no new library needed |

### Supporting
No new dependencies required. This phase is entirely internal code modification.

**Installation:** No new packages needed.

## Architecture Patterns

### Recommended Project Structure
No new files needed. Changes span:
```
src/
├── bgp/
│   └── fsm.rs              # build_open(): add conditional IPv6 capability + GR afis tuple
├── config/
│   └── types.rs            # PeerConfig: add enable_ipv6: bool
├── rib/
│   └── types.rs            # PeerInfo: add peer_supports_ipv6_unicast: bool
│   └── manager.rs          # send_outbound_updates(): gate IPv6 routes on flag
└── session.rs              # SessionState: add peer_supports_ipv6_unicast: bool
                            # ReportSessionEstablished handler: extract + store flag
                            # peer_session_task: pass enable_ipv6 to Fsm
```

### Pattern 1: Config-Conditional Capability Insertion in build_open()
**What:** `build_open()` currently constructs a hardcoded `Vec<Capability>`. The IPv6 capability and IPv6 GR AFI tuple must be added conditionally when the peer/session is configured for IPv6.
**When to use:** Always — this is the only OPEN builder.
**Example:**
```rust
// In build_open(), after adding the GR capability:
// src/bgp/fsm.rs:479
fn build_open(&self) -> OpenMessage {
    let mut caps = vec![
        Capability::MultiprotocolExtensions { afi: 1, safi: 1 }, // IPv4 Unicast
        Capability::FourOctetAsn(self.local_as),
        Capability::RouteRefresh,
        Capability::GracefulRestart {
            restart_time: 120,
            restart_state: self.is_restarting,
            notification: true,
            afis: {
                let mut afis = vec![(1u16, 1u8, false)]; // IPv4 unicast
                if self.advertise_ipv6 {
                    afis.push((2u16, 1u8, false)); // IPv6 unicast (CAP-03)
                }
                afis
            },
        },
        Capability::EnhancedRouteRefresh,
    ];
    if self.advertise_ipv6 {
        // Insert at position 1 (after IPv4 MP) so capability order is AFI-sequential
        caps.insert(1, Capability::MultiprotocolExtensions { afi: 2, safi: 1 }); // CAP-01
    }
    OpenMessage::new(self.local_as, ..., caps)
}
```

The `advertise_ipv6: bool` field needs to be added to `Fsm` and set from `PeerConfig::enable_ipv6`. `Fsm::new()` gains one boolean parameter.

### Pattern 2: Flag Extraction in ReportSessionEstablished Handler
**What:** `session.rs` already extracts `peer_supports_gr`, `peer_supports_route_refresh`, etc. from `peer_open.capabilities`. Add `peer_supports_ipv6_unicast` extraction using the same iterator pattern.
**When to use:** In `execute_actions()`, `Action::ReportSessionEstablished` arm, `session.rs:166`.
**Example:**
```rust
// session.rs — inside Action::ReportSessionEstablished arm
let peer_supports_ipv6_unicast = peer_open.capabilities.iter().any(|c| {
    matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 })
});
session_state.peer_supports_ipv6_unicast = peer_supports_ipv6_unicast;
// ... and include in PeerInfo:
session_state.peer_info = Some(PeerInfo {
    // ... existing fields ...
    peer_supports_ipv6_unicast,
});
```

### Pattern 3: Gating in send_outbound_updates()
**What:** In `rib/manager.rs:send_outbound_updates()`, before dispatching IPv6 routes to a peer, check `peer_capabilities[peer_addr].peer_supports_ipv6_unicast`. Since IPv6 RIBs don't exist yet (Phase 19), this guard is a no-op for now but MUST be wired so Phase 19 can depend on it.
**When to use:** In the per-peer dispatch loop inside `send_outbound_updates()`.
**Example:**
```rust
// In send_outbound_updates(), per-peer loop
let supports_ipv6 = self.peer_capabilities
    .get(&peer_addr)
    .map(|pi| pi.peer_supports_ipv6_unicast)
    .unwrap_or(false);

// Future IPv6 route dispatch will check `supports_ipv6` before sending.
// Phase 18: no IPv6 routes exist yet, so this flag is informational only.
// Phase 19+ will add: if !supports_ipv6 { skip_ipv6_routes; }
```

### Pattern 4: GR AFI List Extension (CAP-03)
**What:** `GracefulRestart { afis }` in `build_open()` currently hardcodes `vec![(1, 1, false)]`. When `advertise_ipv6 == true`, push `(2, 1, false)`.
**When to use:** Inside `build_open()`, same condition as CAP-01.
**Example:**
```rust
// Shown inline in Pattern 1 above — afis vec built conditionally.
// Wire format for (AFI=2, SAFI=1, forwarding=false):
// [0x00, 0x02, 0x01, 0x00]  — 4 bytes per RFC 4724
```

### Anti-Patterns to Avoid
- **Putting `advertise_ipv6` on `RouterConfig` only (not `PeerConfig`):** Per-peer IPv6 is the correct granularity for Phase 22 transport; start per-peer now.
- **Extracting `peer_supports_ipv6_unicast` in the FSM:** The FSM is pure and doesn't track session state beyond the OPEN exchange. Keep extraction in `session.rs` in the `ReportSessionEstablished` handler, exactly like `peer_supports_gr`.
- **Hardcoding "IPv6 = true for all peers":** The gating test (CAP-02) requires a peer WITHOUT the capability to receive NO IPv6 routes. The flag must be false by default.
- **Pattern-matching afi/safi with named struct fields in `any()`:** Rust pattern matching on struct variants requires exact syntax — use `matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 })`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| AFI=2/SAFI=1 wire encoding | Custom byte serializer | Existing `encode_capabilities()` in `capabilities.rs` | Already handles `MultiprotocolExtensions { afi, safi }` — code 1, 4-byte value |
| GR AFI tuple encoding | Custom byte writer | Existing `GracefulRestart { afis: Vec<(u16, u8, bool)> }` encoding in `encode_capabilities()` | Each tuple encodes as `[afi_hi, afi_lo, safi, forwarding_flags]` — already correct |
| Parsing peer's IPv6 capability | Custom parser | Existing `parse_capabilities()` | Code 1 with AFI=2 already falls into the `MultiprotocolExtensions` arm |

**Key insight:** All wire protocol work for capabilities was completed in prior phases. This phase is pure control-flow: conditional insertion and flag extraction.

## Common Pitfalls

### Pitfall 1: Rust Struct Pattern Matching in `matches!` with Literal Field Values
**What goes wrong:** `matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 })` requires integer literal patterns in the struct; this works in Rust but is easy to mix up with named bindings.
**Why it happens:** Unfamiliarity with Rust struct patterns that include literal guards.
**How to avoid:** Use the literal form directly: `matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 })`. This compiles and matches correctly. Alternatively: `if let Capability::MultiprotocolExtensions { afi: 2, safi: 1 } = c`.
**Warning signs:** Compiler error "expected pattern, found integer literal" — means you're using `afi == 2` syntax inside a pattern instead of `afi: 2`.

### Pitfall 2: Forgetting to Add Field to PeerInfo
**What goes wrong:** `peer_supports_ipv6_unicast` is extracted in `SessionState` but not forwarded to `PeerInfo`, so `RibManager::peer_capabilities` never sees the flag.
**Why it happens:** `SessionState` and `PeerInfo` are parallel structs — both need updating.
**How to avoid:** Follow the existing pattern: `peer_supports_gr` appears in both `SessionState` (line 255) and `PeerInfo` (line 32 of `rib/types.rs`).
**Warning signs:** Test for CAP-02 gating passes for session-level check but fails at the RIB dispatch level.

### Pitfall 3: Ordering of Capabilities in OPEN
**What goes wrong:** Placing `MultiprotocolExtensions { afi: 2, safi: 1 }` after `GracefulRestart` breaks FRR interoperability (FRR bug #16126 requires code 64 before code 70 — see existing comment in `build_open()`).
**Why it happens:** Appending to end of caps vec without considering position constraints.
**How to avoid:** Insert the IPv6 multiprotocol capability at position 1 (after IPv4 MP), so the order is: `[MP-IPv4, MP-IPv6, FourOctetAsn, RouteRefresh, GR, EnhancedRouteRefresh]`. GR (code 64) still precedes EnhancedRouteRefresh (code 70).
**Warning signs:** FRR session establishes but no routes exchanged — symptom of capability ordering bug.

### Pitfall 4: CAP-03 Wire Byte Count in GR Capability
**What goes wrong:** Adding `(2, 1, false)` to `afis` increases GR capability length from 6 to 10 bytes. The `value_len = 2 + 4 * afis.len()` calculation in `encode_capabilities()` handles this automatically — do NOT hardcode the length.
**Why it happens:** If someone copies/pastes the GR encoding and hardcodes the length byte.
**How to avoid:** The existing `encode_capabilities()` already computes `let value_len = 2 + 4 * afis.len()` dynamically. Just push to the `afis` vec; encoding is correct automatically.
**Warning signs:** OPEN message truncated or malformed — peer sends NOTIFICATION with error code 2.

### Pitfall 5: `Fsm::new()` Signature Change Breaks All Call Sites
**What goes wrong:** Adding `advertise_ipv6: bool` to `Fsm::new()` breaks `peer_session_task()` in `session.rs` and all FSM test helpers (`make_fsm()`, `make_fsm_with_hold()`).
**Why it happens:** `Fsm::new()` is called in multiple places.
**How to avoid:** Update all call sites. In `peer_session_task()`, pass `config.enable_ipv6` (or default `false` if field not yet on `PeerConfig`). In test helpers, pass `false` as default.
**Warning signs:** Compile error: "expected N arguments, found N-1".

## Code Examples

Verified patterns from existing codebase:

### Existing Capability Extraction Pattern (from session.rs:174)
```rust
// Source: src/session.rs lines 174-180
let peer_is_4byte = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::FourOctetAsn(_)));
let peer_supports_route_refresh = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::RouteRefresh));
let peer_supports_gr = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::GracefulRestart { .. }));
let peer_supports_enhanced_route_refresh = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::EnhancedRouteRefresh));
```
New field follows the identical pattern:
```rust
let peer_supports_ipv6_unicast = peer_open.capabilities.iter()
    .any(|c| matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 }));
```

### Existing GR AFI Encoding (from capabilities.rs:130)
```rust
// Source: src/bgp/capabilities.rs lines 130-143
Capability::GracefulRestart { restart_time, restart_state, notification, afis } => {
    inner.push(64u8); // code
    let value_len = 2 + 4 * afis.len();  // DYNAMIC — grows with each AFI tuple
    inner.push(value_len as u8);
    // ... flags_and_time ...
    for (afi, safi, forwarding) in afis {
        inner.extend_from_slice(&afi.to_be_bytes());
        inner.push(*safi);
        inner.push(if *forwarding { 0x80 } else { 0x00 });
    }
}
```
Adding `(2, 1, false)` to `afis` is all that is needed for CAP-03.

### Existing build_open() (from fsm.rs:479)
```rust
// Source: src/bgp/fsm.rs lines 479-503
fn build_open(&self) -> OpenMessage {
    use crate::bgp::capabilities::Capability;
    use crate::bgp::messages::OpenMessage;
    OpenMessage::new(
        self.local_as,
        self.configured_hold_time.as_secs() as u16,
        self.local_bgp_id,
        vec![
            Capability::MultiprotocolExtensions { afi: 1, safi: 1 },
            Capability::FourOctetAsn(self.local_as),
            Capability::RouteRefresh,
            Capability::GracefulRestart {
                restart_time: 120,
                restart_state: self.is_restarting,
                notification: true,
                afis: vec![(1, 1, false)],  // <-- also add (2, 1, false) when advertise_ipv6
            },
            Capability::EnhancedRouteRefresh,
        ],
    )
}
```

### PeerInfo struct (from rib/types.rs:21)
```rust
// Source: src/rib/types.rs lines 21-33
pub struct PeerInfo {
    pub peer_addr: SocketAddr,
    pub bgp_id: Ipv4Addr,
    pub remote_as: u32,
    pub peer_is_4byte: bool,
    pub peer_supports_route_refresh: bool,
    pub peer_supports_gr: bool,
    pub peer_supports_enhanced_route_refresh: bool,
    // ADD: pub peer_supports_ipv6_unicast: bool,
}
```

### SessionState struct (from session.rs:247)
```rust
// Source: src/session.rs lines 247-256
struct SessionState {
    local_as: u32,
    peer_is_ibgp: bool,
    peer_info: Option<PeerInfo>,
    remote_as: u32,
    last_notification: Option<NotificationMessage>,
    peer_supports_gr: bool,
    // ADD: peer_supports_ipv6_unicast: bool,
}
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| IPv4-only OPEN | IPv4 + conditional IPv6 capability | Phase 18 | Peer discovers router supports AFI=2/SAFI=1 |
| No per-peer IPv6 flag | `peer_supports_ipv6_unicast` in `PeerInfo` | Phase 18 | Enables RIB-level gating for Phase 19 |
| GR afis = `[(1,1,false)]` only | GR afis includes `(2,1,false)` when IPv6 enabled | Phase 18 | Correct RFC 4724 multi-AFI GR advertisement |

**Deprecated/outdated:**
- Nothing is removed; this is purely additive.

## Open Questions

1. **Where should `enable_ipv6` live: `PeerConfig` or `RouterConfig`?**
   - What we know: Phase 22 will change `PeerConfig::address` from `Ipv4Addr` to `IpAddr`, implying per-peer IPv6 transport. `RouterConfig` already has global knobs (`always_compare_med`, `cluster_id`).
   - What's unclear: Should IPv6 MP-BGP be per-peer or router-global for v2.1?
   - Recommendation: Add to `PeerConfig` for per-peer control — matches Phase 22 direction and allows mixed-family peering (one peer IPv4-only, another dual-stack).

2. **Should `advertise_ipv6` be on `Fsm` or passed directly to `build_open()`?**
   - What we know: `Fsm` currently has `is_restarting: bool` set at construction. The same pattern applies.
   - What's unclear: `build_open()` is called from two state transitions (Connect and Active) — both call `self.build_open()`, so the field must be on `self`.
   - Recommendation: Add `advertise_ipv6: bool` to `Fsm` struct, set in `Fsm::new()`.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` (cargo test) |
| Config file | Cargo.toml (standard) |
| Quick run command | `cargo test -p openrouter bgp::capabilities` |
| Full suite command | `cargo test -p openrouter` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CAP-01 | `build_open()` for IPv6-enabled peer includes `MultiprotocolExtensions { afi: 2, safi: 1 }` | unit | `cargo test -p openrouter bgp::fsm::tests::build_open_ipv6_includes_mp_ext` | ❌ Wave 0 |
| CAP-01 | `build_open()` for IPv4-only peer does NOT include IPv6 MP capability | unit | `cargo test -p openrouter bgp::fsm::tests::build_open_ipv4_only_no_ipv6_cap` | ❌ Wave 0 |
| CAP-02 | `peer_supports_ipv6_unicast` is true when peer OPEN contains AFI=2/SAFI=1 | unit | `cargo test -p openrouter session::tests::peer_supports_ipv6_set_from_open` | ❌ Wave 0 |
| CAP-02 | `peer_supports_ipv6_unicast` is false when peer OPEN lacks AFI=2/SAFI=1 | unit | `cargo test -p openrouter session::tests::peer_supports_ipv6_absent_from_open` | ❌ Wave 0 |
| CAP-03 | `build_open()` GR capability afis includes `(2, 1, false)` when IPv6 enabled | unit | `cargo test -p openrouter bgp::fsm::tests::build_open_ipv6_gr_includes_ipv6_afi` | ❌ Wave 0 |
| CAP-03 | `build_open()` GR capability afis excludes `(2, 1, false)` when IPv6 disabled | unit | `cargo test -p openrouter bgp::fsm::tests::build_open_ipv4_only_gr_no_ipv6_afi` | ❌ Wave 0 |
| CAP-02 | `encode_capabilities` round-trip for GR with two AFI tuples encodes correctly | unit | `cargo test -p openrouter bgp::capabilities::tests::gr_two_afi_tuples_encode_decode` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test -p openrouter bgp::capabilities bgp::fsm`
- **Per wave merge:** `cargo test -p openrouter`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
All tests in the table above are new. They belong in the existing `#[cfg(test)]` modules:
- [ ] CAP-01 tests → `src/bgp/fsm.rs` `mod tests` (alongside existing `build_open`-adjacent tests)
- [ ] CAP-02 tests → `src/session.rs` or a new `src/session_tests.rs` (session.rs currently has no test module)
- [ ] CAP-03 tests → `src/bgp/fsm.rs` `mod tests` (GR capability inspection tests)
- [ ] CAP-02 gating test → `src/rib/manager.rs` `mod tests` (if manager has a test module) or integration test in `tests/`

*(No new test framework setup needed — standard `#[test]` throughout project.)*

## Sources

### Primary (HIGH confidence)
- Direct code inspection of `src/bgp/capabilities.rs` — parse_capabilities, encode_capabilities, Capability enum
- Direct code inspection of `src/bgp/fsm.rs` — build_open(), Fsm struct, state machine
- Direct code inspection of `src/session.rs` — SessionState, execute_actions ReportSessionEstablished arm
- Direct code inspection of `src/rib/types.rs` — PeerInfo struct
- Direct code inspection of `src/rib/manager.rs` — send_outbound_updates(), peer_capabilities HashMap
- Direct code inspection of `src/config/types.rs` — PeerConfig, RouterConfig

### Secondary (MEDIUM confidence)
- RFC 4760 §3: Multiprotocol capability wire format (AFI 2 bytes + reserved 1 byte + SAFI 1 byte, code 1) — confirmed by existing parse/encode in capabilities.rs
- RFC 4724 §3: GR capability AFI tuple wire format (4 bytes per tuple) — confirmed by existing encode_capabilities GR arm

### Tertiary (LOW confidence)
- None needed — all claims grounded in direct code inspection.

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new libraries, all existing code inspected
- Architecture: HIGH — all modification points identified in source, patterns established by existing code
- Pitfalls: HIGH — derived from direct code reading, not inference

**Research date:** 2026-03-22
**Valid until:** Stable — pure Rust code, no external dependencies changing
