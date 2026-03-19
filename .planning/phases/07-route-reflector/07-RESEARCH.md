# Phase 7: Route Reflector - Research

**Researched:** 2026-03-19
**Domain:** BGP Route Reflector (RFC 4456) — Rust implementation in existing OpenRouter codebase
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints from research:
- ORIGINATOR_ID: set to route originator's BGP ID when reflecting; receiver drops if == own BGP ID
- CLUSTER_LIST: RR prepends own CLUSTER_ID when reflecting; receiver drops if own CLUSTER_ID in list
- CLUSTER_ID defaults to router_id if not explicitly configured
- RR client/non-client: per-peer config flag in PeerConfig
- Reflection rules (RFC 4456 §8):
  - Route from client → reflect to all clients and non-clients
  - Route from non-client → reflect to clients only
  - Route from eBGP → reflect to all iBGP peers (clients and non-clients)
- Override iBGP split horizon from Phase 6 — RR MUST readvertise iBGP routes

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase.

### Deferred Ideas (OUT OF SCOPE)
- Multiple cluster IDs — v2
- RR client-to-client reflection disable — v2
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| RR-01 | Router operates as a route reflector (RFC 4456) | RFC 4456 §8 reflection rules; toggle via rr_client flag in PeerConfig + cluster_id in RouterConfig |
| RR-02 | Router adds ORIGINATOR_ID attribute when reflecting routes | New PathAttribute::OriginatorId(Ipv4Addr) variant; set to originating peer's bgp_id on first reflection only |
| RR-03 | Router prepends own CLUSTER_ID to CLUSTER_LIST when reflecting | New PathAttribute::ClusterList(Vec<Ipv4Addr>) variant; prepend on every reflection hop |
| RR-04 | Router drops routes where ORIGINATOR_ID matches own BGP ID (loop prevention) | Check in handle_update inbound path before adj_rib_in insertion |
| RR-05 | Router drops routes where own CLUSTER_ID is in CLUSTER_LIST (loop prevention) | Check in handle_update inbound path before adj_rib_in insertion |
| RR-06 | Router reflects routes between RR clients and non-clients correctly | Override split horizon in populate_adj_rib_out based on route source and peer role |
</phase_requirements>

---

## Summary

Phase 7 adds RFC 4456 Route Reflector support to the existing OpenRouter BGP implementation. The codebase at end of Phase 6 has a complete iBGP pipeline with split horizon enforcement in `populate_adj_rib_out()` — the primary code change is overriding that split horizon for RR-capable peers.

The implementation touches five specific areas: (1) two new `PathAttribute` enum variants (`OriginatorId`, `ClusterList`), (2) parsing those attributes in the UPDATE parser, (3) two new config fields (`rr_client: bool` in `PeerConfig`, `cluster_id: Option<Ipv4Addr>` in `RouterConfig`), (4) inbound loop-prevention checks in `handle_update`, and (5) reflection logic replacing the split-horizon check in `populate_adj_rib_out`.

RFC 4456 is fully specified and unambiguous. There are no ecosystem choices to make — this is a pure protocol implementation task against a clear RFC. The main pitfall is Cluster-ID loop prevention failing when two RRs share a cluster but have different cluster-IDs (must be explicitly configured, not defaulted to router-id individually). The Containerlab validation topology must include two FRR RR clients and verify CLUSTER_LIST on received routes.

**Primary recommendation:** Implement RR in two plans — Plan 01 covers the code changes (attributes, config, loop prevention, reflection logic, unit tests), Plan 02 covers the Containerlab topology update with two RR clients and CLUSTER_LIST verification.

---

## Standard Stack

### Core
No new crates required. All required functionality is in the existing dependency set.

| Library | Version (current) | Purpose | Why Standard |
|---------|----------|---------|--------------|
| ipnetwork | 0.20 | `Ipv4Addr` for ORIGINATOR_ID and CLUSTER_LIST values | Already in use |
| tokio | 1.x | Async task runtime, no change | Already in use |

### No New Dependencies
ORIGINATOR_ID is a 4-byte IPv4 address. CLUSTER_LIST is a sequence of 4-byte IPv4 addresses. Both are already expressible with `std::net::Ipv4Addr`. No new crates are needed.

---

## Architecture Patterns

### Recommended Project Structure (No Change)
Phase 7 does not add new modules. All changes are within existing files:

```
src/
├── bgp/
│   ├── attributes.rs    # Add OriginatorId, ClusterList variants + type codes
│   └── update.rs        # Add parsing for type 9 and type 10 attributes
├── rib/
│   └── manager.rs       # handle_update (loop prevention) + populate_adj_rib_out (reflection)
└── config/
    └── types.rs         # PeerConfig.rr_client + RouterConfig.cluster_id
```

### Pattern 1: New PathAttribute Variants

Add to the `PathAttribute` enum in `attributes.rs`:

```rust
// Type codes for RR attributes
pub mod attr_type {
    // existing...
    pub const ORIGINATOR_ID: u8 = 9;
    pub const CLUSTER_LIST: u8  = 10;
}

pub enum PathAttribute {
    // existing variants...
    OriginatorId(Ipv4Addr),
    ClusterList(Vec<Ipv4Addr>),
    Unknown { flags: u8, type_code: u8, value: Vec<u8> },
}
```

**Wire encoding for ORIGINATOR_ID (type 9):**
- Flags: `0x80` (OPTIONAL | non-transitive) — RFC 4456 §7
- Length: 4 bytes
- Value: 4-byte IPv4 address in network byte order

**Wire encoding for CLUSTER_LIST (type 10):**
- Flags: `0x80` (OPTIONAL | non-transitive) — RFC 4456 §7
- Length: N×4 bytes (N cluster IDs)
- Value: sequence of 4-byte IPv4 addresses, most recently added first

### Pattern 2: Config Extensions

```rust
pub struct RouterConfig {
    // existing fields...
    pub cluster_id: Option<Ipv4Addr>, // defaults to router_id if None
}

pub struct PeerConfig {
    // existing fields...
    pub rr_client: bool, // default false
}
```

TOML example:
```toml
cluster_id = "10.0.0.1"

[[peers]]
address = "10.0.0.9"
remote_as = 65000
rr_client = true
```

### Pattern 3: Inbound Loop Prevention in `handle_update`

Insert these checks before `adj_rib_in.insert()`, after the existing inbound policy check:

```rust
// RFC 4456 §8 loop prevention — only relevant when acting as RR
if self.is_route_reflector() {
    let own_cluster_id = self.effective_cluster_id();
    let own_bgp_id = self.config.router_id;

    // Drop if ORIGINATOR_ID == own BGP ID (RR-04)
    if let Some(orig_id) = get_originator_id(&route.attributes) {
        if orig_id == own_bgp_id {
            continue; // drop
        }
    }

    // Drop if own CLUSTER_ID is in CLUSTER_LIST (RR-05)
    if cluster_list_contains(&route.attributes, own_cluster_id) {
        continue; // drop
    }
}
```

Helper: `effective_cluster_id()` — returns `config.cluster_id.unwrap_or(config.router_id)`.

Helper: `is_route_reflector()` — returns true if any peer has `rr_client: true`.

### Pattern 4: Reflection Logic in `populate_adj_rib_out`

Replace the current split horizon check with RFC 4456 §8 reflection rules:

```rust
// Current Phase 6 code (to be replaced):
if !peer_policy.is_ebgp && matches!(best_route.source, RouteSource::Ibgp { .. }) {
    continue; // split horizon
}

// Phase 7 replacement:
if !peer_policy.is_ebgp {
    // iBGP peer: apply RR reflection rules
    if !should_reflect(best_route, peer_addr, &self.config) {
        continue;
    }
}
// eBGP peer: always include (no change from Phase 6)
```

```rust
fn should_reflect(route: &Route, target_peer: SocketAddr, config: &RouterConfig) -> bool {
    let target_is_client = is_rr_client(target_peer, config);

    match route.source {
        RouteSource::Ebgp { .. } => true,  // eBGP-learned: reflect to all iBGP peers
        RouteSource::Ibgp { ref peer_addr, .. } => {
            let source_is_client = is_rr_client_addr(*peer_addr, config);
            if source_is_client {
                true  // client-learned: reflect to all (clients + non-clients)
            } else {
                target_is_client  // non-client-learned: reflect to clients only
            }
        }
    }
}
```

### Pattern 5: Adding RR Attributes When Reflecting

When `populate_adj_rib_out` sends a route to an iBGP peer (after `should_reflect` returns true), add ORIGINATOR_ID and prepend CLUSTER_ID to CLUSTER_LIST:

```rust
fn apply_rr_outbound_attrs(
    mut route: Route,
    originator_bgp_id: Ipv4Addr, // bgp_id of route's original advertising peer
    own_cluster_id: Ipv4Addr,
) -> Route {
    // Add ORIGINATOR_ID if not already present
    if !route.attributes.iter().any(|a| matches!(a, PathAttribute::OriginatorId(_))) {
        route.attributes.push(PathAttribute::OriginatorId(originator_bgp_id));
    }
    // Prepend own CLUSTER_ID to CLUSTER_LIST
    let cluster_list = route.attributes.iter_mut()
        .find_map(|a| if let PathAttribute::ClusterList(ref mut list) = a { Some(list) } else { None });
    match cluster_list {
        Some(list) => list.insert(0, own_cluster_id),
        None => route.attributes.push(PathAttribute::ClusterList(vec![own_cluster_id])),
    }
    route
}
```

This function is called only for iBGP peers (after confirming `should_reflect` is true and `!is_ebgp`). It operates on a clone, never mutating Loc-RIB.

### RouteSource Extension

`RouteSource::Ibgp` needs to carry the source peer address for reflection decisions. Currently:

```rust
pub enum RouteSource {
    Ebgp { remote_as: u32 },
    Ibgp { remote_as: u32 },
}
```

Change to:
```rust
pub enum RouteSource {
    Ebgp { remote_as: u32 },
    Ibgp { remote_as: u32, peer_addr: Ipv4Addr },
}
```

This allows `should_reflect` to identify whether the source peer is an RR client. **Check existing callers** — `RouteSource::Ibgp { remote_as: 65000 }` is used in tests and in `session.rs` wiring. All call sites must add `peer_addr`.

### Decision Process: ORIGINATOR_ID as BGP ID Tiebreaker

RFC 4456 §8 modifies the BGP path selection algorithm: when a route has an ORIGINATOR_ID, step 8 (BGP Identifier comparison) uses ORIGINATOR_ID instead of the peer's BGP ID. The existing `step_bgp_id` in `decision/select.rs` uses `peer_info.bgp_id`. Update it:

```rust
fn step_bgp_id(a: &Route, b: &Route) -> Option<Ordering> {
    // RFC 4456 §8: use ORIGINATOR_ID if present, else BGP ID
    let id_a = effective_bgp_id(a);
    let id_b = effective_bgp_id(b);
    if id_a != id_b { Some(id_b.cmp(&id_a)) } else { None }
}

fn effective_bgp_id(route: &Route) -> u32 {
    // Use ORIGINATOR_ID if present (RFC 4456 §8)
    for attr in &route.attributes {
        if let PathAttribute::OriginatorId(id) = attr {
            return u32::from_be_bytes(id.octets());
        }
    }
    u32::from_be_bytes(route.peer_info.bgp_id.octets())
}
```

### Anti-Patterns to Avoid

- **Using `router_id` as default cluster_id without explicit config warning:** CLUSTER_ID defaults to `router_id` if `cluster_id` is absent from config. This is fine for a single RR but dangerous in a two-RR setup. Always log a warning when `cluster_id` is not explicitly configured.
- **Applying RR attributes to eBGP outbound routes:** ORIGINATOR_ID and CLUSTER_LIST are iBGP-only attributes. Strip them before sending to eBGP peers (like LOCAL_PREF is stripped in `apply_ebgp_outbound_attrs`).
- **Modifying Loc-RIB routes in place:** `apply_rr_outbound_attrs` must clone, not mutate. The reflection attributes differ per-peer (each reflection hop prepends its own CLUSTER_ID).
- **Loop prevention only on inbound:** Inbound checks (RR-04, RR-05) are sufficient per RFC 4456. No need for outbound suppression beyond the reflection rules.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| ORIGINATOR_ID wire encoding | Custom byte shuffler | Existing `parse_ipv4_addr` pattern + `attr_type::ORIGINATOR_ID` constant | Already used for NEXT_HOP (4-byte IPv4) — same wire format |
| CLUSTER_LIST wire encoding | Custom serializer | Existing `encode_update` pattern for Vec<u8> | CLUSTER_LIST is just N×4 bytes of IPv4 addrs |
| Cluster ID loop detection | Manual iteration | `cluster_list_contains(attrs, own_id)` helper | Single linear scan — no need for a set |

---

## Common Pitfalls

### Pitfall 1: Two RRs with Different CLUSTER_IDs — Double Reflection Loop (Pitfall 5 from PITFALLS.md)

**What goes wrong:** If two RRs serve the same cluster but have different CLUSTER_IDs (because each defaults to its own `router_id`), they do not recognize each other's CLUSTER_LIST entries. Routes are double-reflected: RR-A reflects to RR-B, RR-B does not see its own CLUSTER_ID in the list, reflects back to all clients. Client RIBs double in size.

**Why it happens:** `cluster_id` not explicitly configured in TOML — both RRs use their `router_id` as cluster_id. The loop-prevention check (`own_cluster_id in CLUSTER_LIST`) fails because the IDs differ.

**How to avoid:** Always configure `cluster_id` explicitly. Log a warning at startup when `cluster_id` falls back to `router_id`. The Containerlab test topology MUST use two FRR nodes with the same `bgp cluster-id` value.

**Warning signs:** Route count on RR clients doubles when a second RR is added. CLUSTER_LIST on client-received routes contains two different IDs.

### Pitfall 2: iBGP Split Horizon Not Fully Overridden

**What goes wrong:** The Phase 6 split horizon check is `if !peer_policy.is_ebgp && matches!(best_route.source, RouteSource::Ibgp { .. }) { continue; }`. Simply removing this check would pass all iBGP routes to all iBGP peers — correct for RR clients but wrong for non-clients. Non-clients must only receive routes that were learned from clients (RFC 4456 §8).

**How to avoid:** Replace the split horizon check wholesale with `should_reflect()` that implements the three-case RFC 4456 §8 matrix. Do not patch the existing check.

### Pitfall 3: ORIGINATOR_ID Set on Re-Reflection

**What goes wrong:** If ORIGINATOR_ID is already present (set by the first RR in the path), a subsequent RR must NOT overwrite it. RFC 4456 §8: "If the route has no ORIGINATOR_ID attribute, the originating RR MUST create an ORIGINATOR_ID attribute, setting it to the ROUTER_ID of the originator."

**How to avoid:** `apply_rr_outbound_attrs` checks for existing `OriginatorId` before adding. Only add if absent.

### Pitfall 4: ORIGINATOR_ID and CLUSTER_LIST Sent to eBGP Peers

**What goes wrong:** These are iBGP-internal attributes (OPTIONAL | non-transitive). Sending them to eBGP peers leaks internal topology information and may confuse the peer.

**How to avoid:** Strip `OriginatorId` and `ClusterList` in `apply_ebgp_outbound_attrs`, similar to how `LocalPref` is stripped.

### Pitfall 5: RouteSource::Ibgp Missing peer_addr — Reflection Source Unknown

**What goes wrong:** `should_reflect` needs to determine whether the route came from an RR client or non-client. The current `RouteSource::Ibgp { remote_as: u32 }` does not carry the peer address. Without it, `should_reflect` cannot look up `rr_client` in the config.

**How to avoid:** Extend `RouteSource::Ibgp` to include `peer_addr: Ipv4Addr`. Update all existing call sites (tests in `manager.rs`, `session.rs` wiring, existing RIB tests).

### Pitfall 6: Decision Process Not Updated for ORIGINATOR_ID

**What goes wrong:** RFC 4456 §8 says: when comparing routes for best path, if a route has ORIGINATOR_ID, use that instead of the BGP peer's identifier in step 8. Without this change, the wrong route may be selected when multiple reflected copies of the same prefix arrive.

**How to avoid:** Update `step_bgp_id` in `decision/select.rs` to call `effective_bgp_id()` that prefers `ORIGINATOR_ID` when present.

---

## Code Examples

### Parsing ORIGINATOR_ID (type 9)

```rust
// Source: RFC 4456 §7, same wire format as NEXT_HOP (4-byte IPv4)
attr_type::ORIGINATOR_ID => {
    if value.len() != 4 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let addr = Ipv4Addr::new(value[0], value[1], value[2], value[3]);
    Ok(PathAttribute::OriginatorId(addr))
}
```

**Error handling:** ORIGINATOR_ID is OPTIONAL | non-transitive. Malformed → `AttributeDiscard` per RFC 7606. Do NOT session-reset.

### Parsing CLUSTER_LIST (type 10)

```rust
// Source: RFC 4456 §7 — sequence of 4-byte cluster IDs
attr_type::CLUSTER_LIST => {
    if value.len() % 4 != 0 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let mut ids = Vec::with_capacity(value.len() / 4);
    for chunk in value.chunks(4) {
        ids.push(Ipv4Addr::new(chunk[0], chunk[1], chunk[2], chunk[3]));
    }
    Ok(PathAttribute::ClusterList(ids))
}
```

**Error handling:** CLUSTER_LIST is OPTIONAL | non-transitive. Malformed → `AttributeDiscard`. Non-multiple-of-4 length is the only malformation case.

### Encoding ORIGINATOR_ID and CLUSTER_LIST for outbound UPDATE

The existing `encode_update` in `update.rs` must encode these two new variants. Follow the existing pattern for optional attributes:

```rust
PathAttribute::OriginatorId(addr) => {
    // flags: OPTIONAL (0x80), non-transitive; length: 4
    out.extend_from_slice(&[0x80, attr_type::ORIGINATOR_ID, 4]);
    out.extend_from_slice(&addr.octets());
}
PathAttribute::ClusterList(ids) => {
    let len = (ids.len() * 4) as u8; // safe at lab scale (< 64 cluster hops)
    out.extend_from_slice(&[0x80, attr_type::CLUSTER_LIST, len]);
    for id in ids {
        out.extend_from_slice(&id.octets());
    }
}
```

Note: if `ids.len() * 4 > 255`, use `EXT_LEN` flag (0x10) and 2-byte length. At lab scale this is never triggered but should be handled defensively.

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| iBGP full mesh (all peers connected to all) | Route reflector (RFC 4456) eliminates O(n²) peerings | 1996 (RFC 1966), updated 2006 (RFC 4456) | Scales iBGP to large ASes |
| RFC 1966 (draft) | RFC 4456 (current standard, 2006) | 2006 | RFC 1966 obsoleted; use RFC 4456 |

**Not deprecated:** RFC 4456 is current. No newer RFC supersedes the core RR mechanism for IPv4 unicast.

---

## Open Questions

1. **Two-RR Containerlab topology: use frr-3 as RR client, add frr-4 as second client, or use two FRR nodes as co-RRs?**
   - What we know: ROADMAP.md says "two RRs sharing same cluster-id" is the test requirement
   - What's unclear: Phase 6 already has frr-1 (eBGP), frr-2 (eBGP), frr-3 (iBGP). Adding a second RR client means either repurposing frr-3 or adding frr-4.
   - Recommendation: Repurpose frr-3 as RR client + add frr-4 as second RR client in a new `openrouter-phase7` topology. OpenRouter acts as the single RR (not two co-RRs). The CLUSTER_LIST verification test confirms frr-4 sees frr-3's routes with CLUSTER_LIST set. A two-co-RR test can be done entirely in FRR with `bgp cluster-id` matching to verify loop prevention.

2. **Existing tests with `RouteSource::Ibgp { remote_as: 65000 }`**
   - What we know: Extending `RouteSource::Ibgp` to add `peer_addr` breaks all existing pattern matches
   - What's unclear: Count of affected test sites (rough estimate: ~15 in `manager.rs` tests, a few in `rib/types.rs`, `session.rs`)
   - Recommendation: Add `peer_addr` field with a sensible default for tests (use `Ipv4Addr::UNSPECIFIED` or the peer socket address). Use a test helper `ibgp_source(addr)` to avoid repetition.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test (`cargo test`) |
| Config file | none — inline `#[test]` and `#[tokio::test]` |
| Quick run command | `cargo test --lib 2>&1 \| tail -5` |
| Full suite command | `cargo test 2>&1 \| tail -20` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| RR-01 | OpenRouter operates as RR (reflection occurs) | unit | `cargo test --lib rr` | ❌ Wave 0 |
| RR-02 | ORIGINATOR_ID added on first reflection; not overwritten on re-reflection | unit | `cargo test --lib originator_id` | ❌ Wave 0 |
| RR-03 | CLUSTER_LIST prepended with own cluster_id on each reflection | unit | `cargo test --lib cluster_list` | ❌ Wave 0 |
| RR-04 | Route dropped if ORIGINATOR_ID == own BGP ID | unit | `cargo test --lib loop_prevention_originator` | ❌ Wave 0 |
| RR-05 | Route dropped if own CLUSTER_ID in CLUSTER_LIST | unit | `cargo test --lib loop_prevention_cluster` | ❌ Wave 0 |
| RR-06 | Reflection rules: client→all, non-client→clients only, eBGP→all | unit | `cargo test --lib reflection_rules` | ❌ Wave 0 |

All test functions are new — added in Plan 01. Existing test infrastructure (`#[test]` in `manager.rs`, `attributes.rs`, `decision/select.rs`) is the correct pattern to follow.

### Sampling Rate
- **Per task commit:** `cargo test --lib 2>&1 | tail -5`
- **Per wave merge:** `cargo test 2>&1 | tail -20`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] Tests for RR-01 through RR-06 in `src/rib/manager.rs` (new test functions in existing `mod tests`)
- [ ] Tests for UPDATE parsing of type 9 and type 10 attributes in `src/bgp/update.rs`
- [ ] Tests for `step_bgp_id` using ORIGINATOR_ID in `src/decision/select.rs`
- [ ] Tests for ORIGINATOR_ID/CLUSTER_LIST stripping in `apply_ebgp_outbound_attrs`

*(No new test files needed — all tests go into existing `mod tests` blocks in the files being modified)*

---

## Sources

### Primary (HIGH confidence)
- RFC 4456 — BGP Route Reflection: An Alternative to Full Mesh Internal BGP (iBGP): https://www.rfc-editor.org/rfc/rfc4456.html
  - §7: ORIGINATOR_ID and CLUSTER_LIST attribute definitions (type codes, flags, wire format)
  - §8: Reflection rules (the three-case matrix: client, non-client, eBGP)
  - §8: ORIGINATOR_ID/CLUSTER_LIST loop prevention checks
  - §8: Decision process modification (ORIGINATOR_ID replaces BGP ID in step 8)
- RFC 7606 — Revised Error Handling for BGP UPDATE Messages: https://www.rfc-editor.org/rfc/rfc7606
  - AttributeDiscard is correct error handling for malformed ORIGINATOR_ID and CLUSTER_LIST (OPTIONAL | non-transitive)
- Existing codebase: `src/bgp/attributes.rs`, `src/bgp/update.rs`, `src/rib/manager.rs`, `src/config/types.rs`, `src/rib/types.rs`, `src/decision/select.rs`

### Secondary (MEDIUM confidence)
- ipSpace.net — BGP Route Reflector Cluster ID myths: https://blog.ipspace.net/2022/02/bgp-rr-cluster-myths/
  - Two-RR same cluster-id requirement; what happens with mismatched cluster-IDs documented
- PITFALLS.md — Pitfall 5: Route Reflector Cluster-ID Not Set — Double-Reflection Loop

### Tertiary (LOW confidence)
- None

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new crates; all work is in existing modules
- Architecture: HIGH — RFC 4456 is unambiguous; code changes are well-scoped additions to `manager.rs` and `attributes.rs`
- Pitfalls: HIGH — Pitfall 5 from PITFALLS.md is the main risk; RFC 4456 §8 exactly specifies all other behaviors

**Research date:** 2026-03-19
**Valid until:** Stable — RFC 4456 is a 2006 standard; no fast-moving ecosystem components
