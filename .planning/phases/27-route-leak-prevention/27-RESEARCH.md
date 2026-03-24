# Phase 27: Route Leak Prevention - Research

**Researched:** 2026-03-24
**Domain:** RFC 9234 — BGP Roles and Route Leak Prevention (OTC attribute)
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — pure infrastructure phase. All implementation choices are at Claude's discretion.

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase with RFC-defined behavior. Use ROADMAP phase goal, success criteria, and codebase conventions to guide decisions.

Key STATE.md decision: OTC attribute (type 35) must NOT flow through unknown-transitive passthrough path.

### Deferred Ideas (OUT OF SCOPE)
None — infrastructure phase.
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| ROLE-01 | Router negotiates BGP Role capability (code 9) in OPEN with Provider/Customer/Peer/RS/RS-Client values | Add `BgpRole` enum + `Capability::BgpRole(BgpRole)` variant; extend `Fsm::build_open()` to include it when `PeerConfig::bgp_role` is set |
| ROLE-02 | Router sets OTC attribute (type 35) on egress to Customer/Peer/RS-Client when not already present | Add `PathAttribute::OnlyToCustomer(u32)` variant; set in `RibManager` before encoding outbound UPDATE |
| ROLE-03 | Router rejects routes with OTC on ingress from Customer/RS-Client (leak detection) | Check in `RibManager::handle_update_received` after `parse_update()`; drop with log if OTC present on ingress from those roles |
| ROLE-04 | Router sends Role Mismatch NOTIFICATION (error 2, subcode 11) on incompatible role pairs | Add `NotificationMessage::role_mismatch()` helper; check in FSM `validate_open()` (or at session layer after OPEN received) |
| ROLE-05 | Router operates in opportunistic mode by default (proceeds if peer lacks Role capability) | Default: if peer OPEN has no Role capability, proceed normally; only enforce when both sides have roles |
| ROLE-06 | Router supports per-peer strict mode that requires Role capability from peer | Add `strict_mode: bool` to `PeerConfig`; if true and peer lacks Role capability, send Role Mismatch NOTIFICATION and tear down |
</phase_requirements>

---

## Summary

Phase 27 implements RFC 9234, which defines a BGP mechanism to prevent route leaks using two tools: (1) a BGP Role capability (code 9) exchanged in OPEN messages to declare a peer's relationship, and (2) the Only-To-Customer (OTC) attribute (type 35) enforced at ingress and egress to detect and prevent leaked routes.

The codebase is well-structured for this addition. The capability system (`src/bgp/capabilities.rs`) uses a clean `Capability` enum + encode/parse pair. The attribute system (`src/bgp/attributes.rs`) uses a `PathAttribute` enum with well-known type constants in `attr_type`. The FSM (`src/bgp/fsm.rs`) builds OPEN in `build_open()` and validates it in `validate_open()`. `RibManager` (`src/rib/manager.rs`) handles ingress/egress route processing. `PeerInfo` (`src/rib/types.rs`) carries per-peer capability flags.

The key architectural constraint from STATE.md is that OTC (type 35) must NOT fall through the `Unknown { flags, type_code, value }` passthrough path in `update.rs` — it must be parsed explicitly and then suppressed or processed. This requires adding OTC handling to the `match type_code` block in `parse_update()`.

**Primary recommendation:** Follow the exact patterns established by GracefulRestart (capability) and Community (attribute) — add `BgpRole` to the `Capability` enum, add `OnlyToCustomer` to `PathAttribute`, wire role config into `PeerConfig`, and enforce OTC rules in RibManager on the ingress/egress paths.

---

## Standard Stack

### Core (all already in Cargo.toml — no new dependencies needed)
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| bitflags | 2 | AttrFlags encoding | Already used for attribute flag byte |
| thiserror | 2 | Error types | Already used throughout |
| tracing | 0.1 | Structured logging for leak detection | Already used throughout |

No new dependencies required. RFC 9234 is a pure BGP protocol implementation.

---

## Architecture Patterns

### RFC 9234 Wire Formats

**BGP Role Capability (code 9):**
```
capability code: 9
capability length: 1
value: BgpRole enum (1 byte)
  0 = Provider
  1 = RS (Route Server)
  2 = RS-Client
  3 = Customer
  4 = Peer (lateral peer)
```

**OTC Attribute (type 35):**
```
flags: OPTIONAL | TRANSITIVE = 0xC0
type: 35
length: 4
value: 4-byte ASN (the AS that set the OTC)
```

**Role Mismatch NOTIFICATION:**
```
error code: 2 (OPEN Message Error)
error subcode: 11 (Role Mismatch)
data: empty
```

### Valid Role Pair Matrix (RFC 9234 §4)
| Local Role | Peer Role | Valid? |
|-----------|-----------|--------|
| Provider | Customer | YES |
| Customer | Provider | YES |
| Peer | Peer | YES |
| RS | RS-Client | YES |
| RS-Client | RS | YES |
| Provider | Provider | NO — Role Mismatch |
| Customer | Customer | NO — Role Mismatch |
| RS | RS | NO — Role Mismatch |
| RS-Client | RS-Client | NO — Role Mismatch |
| RS | Peer | NO — Role Mismatch |
| (any) | (absent in strict mode) | NO if strict_mode=true |

### OTC Ingress Rules (RFC 9234 §5)
| Peer Role (local view) | OTC Present on Ingress | Action |
|------------------------|----------------------|--------|
| Customer | YES | Reject route (treat-as-withdraw), log leak |
| RS-Client | YES | Reject route (treat-as-withdraw), log leak |
| Provider | YES | Accept (normal — Provider sent it downstream) |
| Peer | YES | Accept (already marked OTC by them) |

### OTC Egress Rules (RFC 9234 §5)
| Peer Role (local view) | OTC Present on Route | Action |
|------------------------|---------------------|--------|
| Customer | NO | Set OTC = local_as before advertising |
| Peer | NO | Set OTC = local_as before advertising |
| RS-Client | NO | Set OTC = local_as before advertising |
| Provider | any | Do NOT set OTC (send upstream without mark) |
| RS | any | Do NOT set OTC |

### Recommended Project Structure Changes

```
src/
├── bgp/
│   ├── capabilities.rs   # Add BgpRole enum + Capability::BgpRole(BgpRole) variant
│   ├── attributes.rs     # Add attr_type::OTC = 35, PathAttribute::OnlyToCustomer(u32)
│   ├── update.rs         # Add OTC parse branch (type 35 → OnlyToCustomer); strip OTC from Unknown path
│   └── fsm.rs            # Extend build_open() for Role cap; extend validate_open() for role mismatch
├── config/
│   └── types.rs          # Add BgpRole enum + PeerConfig::bgp_role: Option<BgpRole>, strict_mode: bool
├── rib/
│   ├── types.rs          # Add PeerInfo::peer_bgp_role: Option<BgpRole>
│   └── manager.rs        # Add OTC ingress rejection + egress insertion
└── session.rs            # Extract peer BgpRole from OPEN capabilities into PeerInfo
```

### Pattern 1: Adding a New Capability (follows GracefulRestart pattern)
```rust
// In src/bgp/capabilities.rs
// Source: existing Capability::GracefulRestart pattern in this file

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgpRole {
    Provider  = 0,
    Rs        = 1,
    RsClient  = 2,
    Customer  = 3,
    Peer      = 4,
}

// Add to Capability enum:
BgpRole(BgpRole),  // RFC 9234, code 9

// In parse_capabilities match block:
9 => {
    if cap_len == 1 {
        let role = match cap_value[0] {
            0 => BgpRole::Provider,
            1 => BgpRole::Rs,
            2 => BgpRole::RsClient,
            3 => BgpRole::Customer,
            4 => BgpRole::Peer,
            _ => { /* silently ignore unknown role values */ continue; }
        };
        caps.push(Capability::BgpRole(role));
    }
}

// In encode_capabilities match block:
Capability::BgpRole(role) => {
    inner.push(9u8);   // code
    inner.push(1u8);   // length = 1
    inner.push(*role as u8);
}
```

### Pattern 2: Adding a New Path Attribute (follows Community/LargeCommunity pattern)
```rust
// In src/bgp/attributes.rs
// Source: existing attr_type constants + PathAttribute enum in this file

pub mod attr_type {
    // ... existing constants ...
    pub const OTC: u8 = 35;  // RFC 9234 Only-To-Customer
}

// Add to PathAttribute enum:
/// RFC 9234 Only-To-Customer — the ASN that first marked this route as "customer-only".
/// Flags: OPTIONAL | TRANSITIVE (0xC0). 4-byte ASN value.
OnlyToCustomer(u32),
```

### Pattern 3: OTC Type-Code Guard in update.rs parse_update()
```rust
// In update.rs parse_update() match block (around line 425)
// Source: existing match type_code block in update.rs

attr_type::OTC => {
    // RFC 9234 §4: OTC is OPTIONAL|TRANSITIVE (0xC0), 4-byte ASN value.
    // Must NOT fall through to the Unknown passthrough path.
    if value.len() == 4 {
        let asn = u32::from_be_bytes(value.try_into().unwrap());
        Some(PathAttribute::OnlyToCustomer(asn))
    } else {
        return Err(UpdateParseError::AttributeDiscard);
    }
}
```

**Why this is critical:** Without an explicit OTC branch, type 35 with flags `0xC0` (OPTIONAL|TRANSITIVE) would fall into the Unknown path, get stored with PARTIAL bit set, and be forwarded to downstream peers — violating the route-leak prevention mechanism entirely.

### Pattern 4: Role Mismatch in NOTIFICATION (follows existing NotificationMessage helpers)
```rust
// In src/bgp/messages.rs, impl NotificationMessage
// Source: existing error-code helpers in this file

/// RFC 9234 §4: Role Mismatch — error code 2 (OPEN), subcode 11.
pub fn role_mismatch() -> Self {
    Self { error_code: 2, error_subcode: 11, data: vec![] }
}
```

### Pattern 5: Role Validation in FSM
The FSM's `validate_open()` currently only checks version and hold_time. Role mismatch requires knowing the local peer's configured role, which isn't currently in `Fsm`. Two options:

**Option A (simpler):** Pass `local_role: Option<BgpRole>` into `Fsm::new()` and `validate_open()`. Add role compatibility check in validate_open.

**Option B (consistent with session.rs):** Perform role mismatch check in `session.rs` `Action::ReportSessionEstablished` handler, after examining `peer_open.capabilities` — send NOTIFICATION directly and refuse to complete. This avoids touching FSM.

**Recommendation: Option A** — validate_open() is the right place for all OPEN validation. Extend `Fsm::new()` with the local role, check compatibility in `validate_open()`. The existing `(OpenSent, BgpOpenError(n))` FSM transition already handles sending a NOTIFICATION on open error.

### Pattern 6: build_open() Role Inclusion
```rust
// In src/bgp/fsm.rs, fn build_open()
// Add bgp_role field to Fsm struct (alongside is_restarting, advertise_ipv6)
// Then in build_open():
if let Some(role) = self.bgp_role {
    caps.push(Capability::BgpRole(role));
}
```

### Pattern 7: PeerConfig Role Config (follows ttl_security pattern)
```rust
// In src/config/types.rs, PeerConfig
// Source: existing ttl_security field pattern

/// RFC 9234 BGP Role for this peer relationship.
/// None = no role configured (opportunistic mode, no OTC enforcement).
#[serde(default)]
pub bgp_role: Option<BgpRole>,  // requires BgpRole: Serialize + Deserialize

/// RFC 9234 strict mode: require peer to also send Role capability.
/// When true and peer lacks Role capability, send Role Mismatch NOTIFICATION.
#[serde(default)]
pub strict_mode: bool,
```

Note: `BgpRole` needs `#[derive(Serialize, Deserialize)]` or custom serde for TOML. Use `#[serde(rename_all = "lowercase")]` for human-readable TOML config (`provider`, `customer`, `peer`, `rs`, `rs_client`).

### Pattern 8: OTC Ingress Enforcement in RibManager
```rust
// In src/rib/manager.rs, handle UpdateReceived
// After parse_update(), before storing in AdjRibIn

fn check_otc_ingress(attrs: &[PathAttribute], peer_role: Option<BgpRole>) -> bool {
    // Returns true = reject this route (OTC leak detected)
    let has_otc = attrs.iter().any(|a| matches!(a, PathAttribute::OnlyToCustomer(_)));
    if !has_otc { return false; }
    match peer_role {
        // Customer or RS-Client sending us a route WITH OTC = route leak
        Some(BgpRole::Customer) | Some(BgpRole::RsClient) => true,
        _ => false,  // Provider/Peer/RS/None: OTC presence is acceptable
    }
}
```

The `peer_role` needs to be stored in `PeerInfo` or looked up from `PeerConfig` via `peer_addr`. Since `RibManager` already uses `self.config.peers` lookups for FIB (e.g., `interface_index`), the same `self.config.peers.iter().find(|p| p.address == peer_ip)` pattern works.

However, for the *negotiated* peer role (what the peer actually sent in their OPEN), the cleanest approach is:
- Store `peer_bgp_role: Option<BgpRole>` in `PeerInfo`
- Extract from peer's OPEN capabilities in `session.rs` `ReportSessionEstablished` handler
- RibManager uses `peer_capabilities[&peer_addr].peer_bgp_role` for ingress checks

For *local* role (what we configured), use `self.config.peers.find(...)?.bgp_role`.

### Pattern 9: OTC Egress Insertion in RibManager
```rust
// In the route-encoding path before encode_update()
// Mirrors existing AS_PATH prepend and LOCAL_PREF stripping patterns

fn apply_otc_egress(attrs: &mut Vec<PathAttribute>, local_as: u32, peer_role: Option<BgpRole>) {
    let needs_otc = match peer_role {
        Some(BgpRole::Customer) | Some(BgpRole::Peer) | Some(BgpRole::RsClient) => true,
        _ => false,
    };
    if needs_otc {
        let already_has_otc = attrs.iter().any(|a| matches!(a, PathAttribute::OnlyToCustomer(_)));
        if !already_has_otc {
            attrs.push(PathAttribute::OnlyToCustomer(local_as));
        }
    }
}
```

### Anti-Patterns to Avoid

- **OTC falling through to Unknown passthrough:** Without an explicit `attr_type::OTC` match, OTC gets stored as `Unknown { flags: 0xE0, type_code: 35, value: [...] }` with PARTIAL bit added and forwarded downstream. This silently negates route-leak prevention.
- **Role checking in encode_update:** OTC must be set BEFORE encode_update() is called, not inside it. encode_update() is a pure encoder.
- **Storing BgpRole in FSM state beyond setup:** The FSM should receive role from config at construction, use it for OPEN validation, and nothing more. Role-aware routing decisions belong in RibManager.
- **Strict mode default on:** RFC 9234 §4 explicitly states opportunistic mode is the interop-safe default. Strict mode must be opt-in per peer.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Role pair validation | Custom enum-pair match | A simple `is_valid_role_pair(local, peer) -> bool` function with the 5 valid pairs | There are exactly 5 valid pairs; anything else is invalid — enumerate them once |
| OTC attribute encoding | Inline byte construction | `encode_attr_tlv` helper already in update.rs | Consistent with existing attribute encoding |
| TOML enum deserialization | Custom visitor | `#[serde(rename_all = "lowercase")]` on `BgpRole` | Standard serde pattern, already used for `PolicyAction` |

---

## Common Pitfalls

### Pitfall 1: OTC in Unknown Transitive Passthrough
**What goes wrong:** If `attr_type::OTC` (35) is not explicitly handled in `parse_update()`'s match block, it arrives with flags `0xC0` (OPTIONAL|TRANSITIVE), which causes the `_ =>` branch to store it as `PathAttribute::Unknown { flags: 0xE0, type_code: 35, value }` and forward it downstream.
**Why it happens:** The existing wildcard passthrough is intentionally designed for unknown transitive attributes (RFC 4271 §5.1.8). OTC is a known attribute that must not be forwarded.
**How to avoid:** Add `attr_type::OTC => { ... }` BEFORE the `_ =>` fallthrough arm. Also add an explicit check in `encode_attr` to serialize `PathAttribute::OnlyToCustomer`.
**Warning signs:** Integration test shows OTC present in peer's received UPDATE after originator had no OTC set.

### Pitfall 2: Role Mismatch Check Timing
**What goes wrong:** Checking role compatibility after the session reaches Established is too late — the session is already up, routes may have been exchanged.
**Why it happens:** `validate_open()` in the FSM is called synchronously in `(OpenSent, BgpOpen(msg))`. If role check is deferred to post-Established, the FSM path is wrong.
**How to avoid:** Add role compatibility check inside `validate_open()`. The FSM already handles `BgpOpenError(notification)` → sends NOTIFICATION + tears down. Return `Err(NotificationMessage::role_mismatch())` from `validate_open()`.
**Warning signs:** Session reaches Established state despite incompatible roles.

### Pitfall 3: Strict Mode When Peer Has No Role Cap
**What goes wrong:** Strict mode (`strict_mode = true`) requires the peer to also send Role capability. If peer lacks it, Role Mismatch NOTIFICATION must be sent. If not enforced, strict mode is silently ignored.
**Why it happens:** RFC 9234 §4 says: "If a BGP speaker supporting BGP Roles has a local role configured for the session and the Strict Mode is set, and the peer's OPEN does not contain the BGP Role capability, the BGP speaker MUST send a Role Mismatch NOTIFICATION."
**How to avoid:** In `validate_open()` (or role-check helper called from it): if `strict_mode` and peer's capabilities don't include `Capability::BgpRole(_)`, return `Err(NotificationMessage::role_mismatch())`.
**Warning signs:** Strict mode configured but session establishes with uncapable peer.

### Pitfall 4: OTC Attribute Encoding — Flags Must Be OPTIONAL|TRANSITIVE
**What goes wrong:** Setting wrong flags on OTC attribute. RFC 9234 specifies OPTIONAL|TRANSITIVE (0xC0). If PARTIAL bit is set on original OTC insertion, peers may misinterpret it.
**Why it happens:** Developer accidentally uses `AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE | AttrFlags::PARTIAL`.
**How to avoid:** `encode_attr_tlv((AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(), attr_type::OTC, &asn_bytes)`. Only `OPTIONAL | TRANSITIVE` — never `PARTIAL` when we're the setter.
**Warning signs:** Wireshark shows OTC with flags `0xE0` instead of `0xC0`.

### Pitfall 5: BgpRole Stored in Two Places
**What goes wrong:** Local configured role (`PeerConfig::bgp_role`) and peer-negotiated role (`peer_open.capabilities` parsed Role) can diverge. Confusing them leads to wrong enforcement.
**Why it happens:** "My role" is what I advertise (from config); "peer's role" is what they sent. OTC egress logic uses MY configured local role (what I'm sending as). OTC ingress rejection uses the PEER'S actual role (what they said they are).
**How to avoid:** Be explicit — for egress, use `local_peer_config.bgp_role`; for ingress rejection, use `peer_info.peer_bgp_role` (the role they advertised).
**Warning signs:** Ingress rejection fires on routes from Provider peers (only Customer/RS-Client should trigger ingress rejection).

---

## Code Examples

### Example 1: Adding OTC type constant
```rust
// src/bgp/attributes.rs — add to attr_type module
pub const OTC: u8 = 35; // RFC 9234 Only-To-Customer
```

### Example 2: Capability encoding round-trip pattern
The existing test for `GracefulRestart` in `capabilities.rs` is the template:
```rust
#[test]
fn bgp_role_capability_encode_decode() {
    let caps = vec![Capability::BgpRole(BgpRole::Customer)];
    let encoded = encode_capabilities(&caps);
    // Expect: [2, 3, 9, 1, 3]
    // param_type=2, param_len=3, cap_code=9, cap_len=1, role=Customer(3)
    assert_eq!(encoded, vec![2u8, 3, 9, 1, 3]);
    let decoded = parse_capabilities(&encoded).unwrap();
    assert_eq!(decoded, vec![Capability::BgpRole(BgpRole::Customer)]);
}
```

### Example 3: OTC attribute encode
```rust
// src/bgp/update.rs — in encode_attr()
PathAttribute::OnlyToCustomer(asn) => {
    encode_attr_tlv(
        (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
        attr_type::OTC,
        &asn.to_be_bytes(),
    )
}
```

### Example 4: Role pair validity table
```rust
// In a new src/bgp/roles.rs or inline in capabilities.rs
pub fn is_compatible_role_pair(local: BgpRole, peer: BgpRole) -> bool {
    matches!(
        (local, peer),
        (BgpRole::Provider, BgpRole::Customer)
        | (BgpRole::Customer, BgpRole::Provider)
        | (BgpRole::Peer, BgpRole::Peer)
        | (BgpRole::Rs, BgpRole::RsClient)
        | (BgpRole::RsClient, BgpRole::Rs)
    )
}
```

### Example 5: Fsm field extension pattern
```rust
// In src/bgp/fsm.rs, struct Fsm — follows is_restarting + advertise_ipv6 pattern
pub struct Fsm {
    // ... existing fields ...
    is_restarting: bool,
    advertise_ipv6: bool,
    bgp_role: Option<crate::config::types::BgpRole>,   // NEW
    strict_mode: bool,                                   // NEW
}

impl Fsm {
    pub fn new(
        local_as: u32,
        local_bgp_id: Ipv4Addr,
        configured_hold_time: Duration,
        peer_addr: SocketAddr,
        is_restarting: bool,
        advertise_ipv6: bool,
        bgp_role: Option<crate::config::types::BgpRole>,  // NEW
        strict_mode: bool,                                  // NEW
    ) -> Self { ... }
}
```

All callers of `Fsm::new()` in `peer_manager.rs` and tests must be updated with the two new parameters.

### Example 6: FRR interop test topology (Plan 27-03)
```
  AS 65000 (Provider)        AS 65001 (Customer)
  openrouter [role=provider] <-> FRR [neighbor X role customer]
```
FRR config for neighbor role:
```
neighbor 10.0.0.1 role customer
```
Verification: FRR `show bgp neighbor` shows `BGP Role: customer` and `Remote Role: provider`.

---

## State of the Art

| Old Approach | Current Approach | RFC | Impact |
|--------------|------------------|-----|--------|
| Manual route-map AS_PATH filtering to prevent leaks | OTC attribute enforced automatically at speaker level | RFC 9234 (2022) | Deterministic; no per-prefix policy needed |
| No standard role signaling | BGP Role capability in OPEN (code 9) | RFC 9234 §3 | Mutual agreement on topology relationship |
| Route leak detection post-hoc (via monitoring) | Real-time ingress rejection with log | RFC 9234 §5 | Leaks fail at ingress, never reach Loc-RIB |

**Deployment note:** As of 2024, FRR supports BGP Roles (`neighbor X role provider/customer/peer/rs/rs-client`). This is the primary interop target.

---

## Open Questions

1. **OTC in IPv6 UPDATE (MP_REACH_NLRI)**
   - What we know: OTC is a path attribute in the UPDATE, independent of AFI/SAFI. It applies to both IPv4 and IPv6 NLRI in the same UPDATE.
   - What's unclear: The codebase has parallel IPv4/IPv6 RIB paths. Does egress OTC insertion need to be applied in the V6 adjrib-out path too?
   - Recommendation: Yes — OTC enforcement applies regardless of AFI. The RibManager's V6 `advertise_to_peers_v6` path must also apply OTC egress insertion.

2. **OTC strip on Loc-RIB storage vs. pass-through**
   - What we know: RFC 9234 §5 says the OTC attribute must not be removed from a route when forwarding (it should be preserved). Ingress rejection means the route never enters Loc-RIB at all.
   - What's unclear: Should OTC be stripped from routes stored in Loc-RIB, or preserved?
   - Recommendation: Preserve OTC in Loc-RIB. Only apply OTC *addition* on egress (when it's absent). Never strip OTC from existing routes.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (#[test] + #[tokio::test]) |
| Config file | Cargo.toml (no separate config) |
| Quick run command | `cargo test bgp_role` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| ROLE-01 | BgpRole capability encodes/decodes round-trip | unit | `cargo test bgp_role_capability` | ❌ Wave 0 |
| ROLE-01 | OPEN includes BgpRole when configured | unit | `cargo test open_includes_bgp_role` | ❌ Wave 0 |
| ROLE-01 | OPEN omits BgpRole when not configured | unit | `cargo test open_omits_bgp_role` | ❌ Wave 0 |
| ROLE-02 | OTC attribute set on egress to Customer | unit | `cargo test otc_set_egress_customer` | ❌ Wave 0 |
| ROLE-02 | OTC attribute set on egress to Peer | unit | `cargo test otc_set_egress_peer` | ❌ Wave 0 |
| ROLE-02 | OTC not set on egress to Provider | unit | `cargo test otc_not_set_egress_provider` | ❌ Wave 0 |
| ROLE-02 | OTC not doubled when already present | unit | `cargo test otc_not_duplicated` | ❌ Wave 0 |
| ROLE-03 | Ingress route with OTC from Customer rejected | unit | `cargo test otc_ingress_rejected_from_customer` | ❌ Wave 0 |
| ROLE-03 | Ingress route with OTC from RS-Client rejected | unit | `cargo test otc_ingress_rejected_from_rs_client` | ❌ Wave 0 |
| ROLE-03 | Ingress route with OTC from Provider accepted | unit | `cargo test otc_ingress_accepted_from_provider` | ❌ Wave 0 |
| ROLE-04 | Role Mismatch NOTIFICATION encodes correctly | unit | `cargo test role_mismatch_notification` | ❌ Wave 0 |
| ROLE-04 | Provider-Provider pair triggers mismatch | unit | `cargo test incompatible_role_pair_provider_provider` | ❌ Wave 0 |
| ROLE-04 | Provider-Customer pair accepted | unit | `cargo test compatible_role_pair_provider_customer` | ❌ Wave 0 |
| ROLE-05 | Session proceeds when peer has no Role cap (opportunistic) | unit | `cargo test opportunistic_mode_no_peer_role` | ❌ Wave 0 |
| ROLE-06 | Strict mode rejects peer without Role cap | unit | `cargo test strict_mode_rejects_no_peer_role` | ❌ Wave 0 |
| ROLE-06 | Strict mode accepts peer with matching Role cap | unit | `cargo test strict_mode_accepts_peer_with_role` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test bgp_role` (capability + attribute tests)
- **Per wave merge:** `cargo test` (full suite)
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/bgp/capabilities.rs` — add `bgp_role_capability_encode_decode` test
- [ ] `src/bgp/attributes.rs` — add OTC type constant test
- [ ] `src/bgp/update.rs` — add OTC parse/encode test + guard against Unknown passthrough
- [ ] `src/bgp/messages.rs` — add `role_mismatch_notification` unit test
- [ ] `src/bgp/fsm.rs` — add role validation tests (compatible/incompatible pairs, strict mode)
- [ ] `src/rib/manager.rs` — add OTC ingress/egress enforcement tests

*(All test cases above are new; existing test infrastructure covers surrounding functionality.)*

---

## Sources

### Primary (HIGH confidence)
- RFC 9234 (2022) — "Route Leak Prevention and Detection Using Roles in UPDATE and OPEN Messages" — canonical wire format and behavioral specification
- `/home/anh/projects/openrouter/src/bgp/capabilities.rs` — existing capability enum + encode/parse pattern
- `/home/anh/projects/openrouter/src/bgp/attributes.rs` — existing attr_type constants + PathAttribute enum
- `/home/anh/projects/openrouter/src/bgp/update.rs` — existing Unknown passthrough logic (confirmed OTC must be intercepted here)
- `/home/anh/projects/openrouter/src/bgp/fsm.rs` — build_open() and validate_open() patterns
- `/home/anh/projects/openrouter/src/rib/manager.rs` — ingress/egress route processing patterns
- `/home/anh/projects/openrouter/src/rib/types.rs` — PeerInfo struct (new field goes here)
- `/home/anh/projects/openrouter/src/config/types.rs` — PeerConfig (new fields: bgp_role, strict_mode)
- `/home/anh/projects/openrouter/src/session.rs` — PeerInfo construction pattern (ReportSessionEstablished handler)

### Secondary (MEDIUM confidence)
- FRR BGP Role documentation (FRR 9.x+): `neighbor X role {provider|customer|peer|rs|rs-client}` — interop target for Plan 27-03

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies; all patterns are direct extensions of existing code
- Architecture: HIGH — wire formats from RFC 9234 are unambiguous; codebase patterns are clear
- Pitfalls: HIGH — OTC Unknown passthrough trap directly observed in codebase update.rs wildcard arm

**Research date:** 2026-03-24
**Valid until:** 2026-05-24 (RFC-defined, stable)
