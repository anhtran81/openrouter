# Phase 19: IPv6 RIB Tables - Research

**Researched:** 2026-03-22
**Domain:** BGP RIB management, IPv6 unicast, Rust additive parallel struct pattern
**Confidence:** HIGH

## Summary

Phase 19 introduces separate per-AFI/SAFI RIB tables for IPv6 unicast: `AdjRibInV6`, `LocRibV6`, `AdjRibOutV6`. The project decision is "additive parallel V6 structs, not generics" — confirmed in STATE.md — so IPv6 tables mirror the IPv4 struct shape using `Ipv6Network` keys and a new `RouteV6` type. The 9-step decision process in `select.rs` operates on path attributes and peer metadata, none of which are address-family-specific, so `select_best` can be reused directly if `RouteV6` exposes the same attribute accessor interface.

The IPv6 EoR wire form is an UPDATE containing `MP_UNREACH_NLRI { afi: 2, safi: 1, withdrawn: [] }` — NOT an empty UPDATE (which is the IPv4 EoR). This is the most critical behavioral difference from IPv4. The session.rs EoR detection currently tests for `parsed.withdrawn.is_empty() && parsed.attributes.is_empty() && parsed.nlri.is_empty()` — this logic must be extended to also detect the MP_UNREACH_NLRI form and dispatch `EorReceived` with AFI/SAFI information. The `RibCommand::EorReceived` variant currently carries only `peer: SocketAddr` and must be extended.

Outbound IPv6 route dispatch is gated on `peer_supports_ipv6_unicast` from `PeerInfo` (already populated by Phase 18). The `_supports_ipv6` dead-code stub in `send_outbound_updates` at line 976 of manager.rs is the correct hook point. IPv6 outbound routes are encoded as `PathAttribute::MpReachNlri` — the encode path already exists in `update.rs`. The IPv4 encode path (`encode_update`) encodes `ParsedUpdate.nlri` as plain NLRI bytes; IPv6 outbound requires building a separate `MpReachNlri` attribute rather than adding entries to `nlri`.

**Primary recommendation:** Create `RouteV6` and three parallel structs (`AdjRibInV6`, `LocRibV6`, `AdjRibOutV6`) following the exact patterns of their IPv4 counterparts, then wire them into `RibManager` with AFI-dispatched handling. Do not generify existing structs.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion (pure infrastructure phase).

### Claude's Discretion
All implementation choices are at Claude's discretion. Key areas include:
- Whether to create new `RouteV6` type or generalize `Route` to be address-family-aware
- Whether to create separate `AdjRibInV6`/`LocRibV6`/`AdjRibOutV6` structs or parameterize the existing ones
- How to integrate IPv6 RIB tables into `RibManager` alongside existing IPv4 tables
- How to detect IPv6 EoR (empty MP_UNREACH_NLRI with AFI=2/SAFI=1) and dispatch EorReceived with AFI/SAFI
- How to gate IPv6 outbound dispatch on `peer_supports_ipv6_unicast` from Phase 18

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| RIB-01 | Router maintains separate Adj-RIB-In, Loc-RIB, Adj-RIB-Out tables for IPv6 unicast | Parallel struct pattern; `Ipv6Network` already available from `ipnetwork = "0.20"` |
| RIB-02 | Router runs best path selection on IPv6 routes using same 9-step decision process | `select_best` in `decision/select.rs` operates on attributes; reusable if `RouteV6` exposes same accessor methods |
| RIB-03 | Router detects IPv6 End-of-RIB via UPDATE with MP_UNREACH_NLRI {AFI=2, SAFI=1, withdrawn=[]} | `PathAttribute::MpUnreachNlri` already parsed; session.rs EoR detection must be extended; `RibCommand::EorReceived` must carry AFI/SAFI |
| RIB-04 | Router dispatches IPv6 updates to peers that negotiated AFI=2/SAFI=1 | `peer_supports_ipv6_unicast` in `PeerInfo`; `_supports_ipv6` stub already in `send_outbound_updates`; `MpReachNlri` encoding already exists |
</phase_requirements>

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| ipnetwork | 0.20 | `Ipv6Network` type for prefix keys | Already in Cargo.toml; `Ipv6Network` available same crate as `Ipv4Network` |
| std::collections::HashMap | std | Outer/inner map storage | Same pattern as `AdjRibIn` |
| std::net::Ipv6Addr | std | Next-hop representation in `RouteV6` | Already used in `PathAttribute::MpReachNlri` |

### No New Dependencies
This phase requires zero new dependencies. All types needed (`Ipv6Network`, `Ipv6Addr`, `HashMap`, `SocketAddr`) are already available.

**Version verification:** `ipnetwork 0.20` confirmed in `Cargo.toml` line 21. `Ipv6Network` is a public type in this version.

## Architecture Patterns

### Recommended Project Structure
New files to create:
```
src/rib/
├── adj_rib_in.rs        # existing IPv4
├── adj_rib_in_v6.rs     # NEW: AdjRibInV6
├── loc_rib.rs           # existing IPv4
├── loc_rib_v6.rs        # NEW: LocRibV6
├── adj_rib_out.rs       # existing IPv4
├── adj_rib_out_v6.rs    # NEW: AdjRibOutV6
├── types.rs             # existing + RouteV6
├── manager.rs           # extend with V6 fields
└── mod.rs               # add pub use V6 types
```

### Pattern 1: RouteV6 — Parallel Type Mirroring Route

**What:** A new `RouteV6` struct with `prefix: Ipv6Network` instead of `prefix: Ipv4Network`. All other fields (`attributes`, `source`, `peer_info`, `received_at`, `is_stale`) are identical to `Route`. The attribute accessor methods (`local_pref`, `med`, `as_path`, `origin`, `neighboring_as`) are duplicated exactly.

**Why not generics:** `Route<N>` would require touching all 386 existing tests and all callers. Parallel structs mean zero churn to existing IPv4 code (confirmed STATE.md decision).

**When to use:** Only for IPv6 NLRI — routes extracted from `MpReachNlri.nlri` field.

**Accessor reuse strategy:** `RouteV6` implements the same `local_pref()`, `med()`, `as_path()`, `origin()`, `neighboring_as()`, `neighboring_as()` methods — identical body, different struct. The decision `compare_routes` and `select_best` functions must be duplicated or made generic over a trait. Simplest: add a `select_best_v6(routes: &[RouteV6], ...) -> Option<&RouteV6>` that calls the same logic inline.

**Example:**
```rust
// src/rib/types.rs addition
use ipnetwork::Ipv6Network;

pub struct RouteV6 {
    pub prefix: Ipv6Network,
    pub attributes: Vec<PathAttribute>,
    pub source: RouteSource,
    pub peer_info: PeerInfo,
    pub received_at: std::time::Instant,
    pub is_stale: bool,
}
// implement same accessor methods as Route
```

### Pattern 2: AdjRibInV6 — Exact Structural Mirror

**What:** Mirror of `AdjRibIn` with `HashMap<SocketAddr, HashMap<(Ipv6Addr, u8), RouteV6>>` inner key. Same public API: `insert`, `withdraw`, `routes_for_prefix`, `peer_routes`, `remove_peer`, `mark_peer_stale`, `clear_peer_stale`, `stale_count_for_peer`, `all_routes_cloned`.

**Key difference from AdjRibIn:** Inner key uses `(Ipv6Addr, u8)` not `(Ipv4Addr, u8)`.

```rust
// src/rib/adj_rib_in_v6.rs
pub struct AdjRibInV6 {
    tables: HashMap<SocketAddr, HashMap<(Ipv6Addr, u8), RouteV6>>,
}
```

### Pattern 3: LocRibV6 — Mirror with Ipv6Network Key

```rust
// src/rib/loc_rib_v6.rs
pub struct LocRibV6 {
    table: HashMap<Ipv6Network, RouteV6>,
}
// same API: insert_best, remove, best_for_prefix, all_routes, clear
```

### Pattern 4: AdjRibOutV6 — Mirror

```rust
// src/rib/adj_rib_out_v6.rs
pub struct AdjRibOutV6 {
    tables: HashMap<SocketAddr, Vec<RouteV6>>,
}
// same API: set_routes, get_routes, remove_peer
```

### Pattern 5: RibManager V6 Fields

Add parallel fields to `RibManager`:
```rust
pub struct RibManager {
    // existing IPv4 fields ...
    adj_rib_in_v6: AdjRibInV6,
    loc_rib_v6: LocRibV6,
    adj_rib_out_v6: AdjRibOutV6,
}
```

Initialize in `RibManager::new()` with `::new()` calls identical to IPv4 counterparts.

### Pattern 6: IPv6 EoR Detection — AFI/SAFI-Aware RibCommand

**Current state:** `RibCommand::EorReceived { peer: SocketAddr }` carries no AFI/SAFI.

**Required change:** Add AFI/SAFI to identify which address family converged:
```rust
pub enum RibCommand {
    // existing variants ...
    EorReceived {
        peer: SocketAddr,
        afi: u16,
        safi: u8,
    },
}
```

**Session.rs detection change:** The existing IPv4 EoR detection checks `parsed.withdrawn.is_empty() && parsed.attributes.is_empty() && parsed.nlri.is_empty()`. Add a second branch:
```rust
// IPv4 EoR: empty UPDATE
let is_ipv4_eor = parsed.withdrawn.is_empty()
    && parsed.attributes.is_empty()
    && parsed.nlri.is_empty();

// IPv6 EoR: UPDATE with MP_UNREACH_NLRI {afi=2, safi=1, withdrawn=[]}
let ipv6_eor_afi_safi: Option<(u16, u8)> = parsed.attributes.iter().find_map(|a| {
    if let PathAttribute::MpUnreachNlri { afi, safi, withdrawn } = a {
        if *afi == 2 && *safi == 1 && withdrawn.is_empty()
            && parsed.withdrawn.is_empty()
            && parsed.nlri.is_empty() {
            return Some((*afi, *safi));
        }
    }
    None
});

if is_ipv4_eor {
    rib_tx.try_send(RibCommand::EorReceived { peer, afi: 1, safi: 1 });
} else if let Some((afi, safi)) = ipv6_eor_afi_safi {
    rib_tx.try_send(RibCommand::EorReceived { peer, afi, safi });
} else {
    rib_tx.try_send(RibCommand::UpdateReceived { ... });
}
```

**Impact:** All existing `EorReceived` match arms in manager.rs must add `afi: _` and `safi: _` wildcards — mechanical update.

### Pattern 7: IPv6 Inbound Dispatch in handle_update

When `RibCommand::UpdateReceived` arrives, manager.rs `handle_update` currently processes only `update.withdrawn` (Ipv4Network) and `update.nlri` (Ipv4Network). IPv6 routes are in `update.attributes` as `PathAttribute::MpReachNlri` / `PathAttribute::MpUnreachNlri`.

New logic in `handle_update`:
```rust
// After IPv4 processing, scan attributes for IPv6 MP attributes
for attr in &update.attributes {
    match attr {
        PathAttribute::MpReachNlri { afi: 2, safi: 1, next_hop_global, nlri, .. } => {
            for prefix in nlri {
                let route = RouteV6 {
                    prefix: *prefix,
                    attributes: update.attributes.clone(),
                    source: route_source.clone(),
                    peer_info: peer_info.clone(),
                    received_at: Instant::now(),
                    is_stale: false,
                };
                self.adj_rib_in_v6.insert(peer, *prefix, route);
                // Re-run V6 decision for this prefix
                let candidates = self.adj_rib_in_v6.routes_for_prefix(prefix)
                    .into_iter().map(|(_, r)| r.clone()).collect::<Vec<_>>();
                if let Some(best) = select_best_v6(&candidates, self.config.always_compare_med) {
                    self.loc_rib_v6.insert_best(*prefix, best.clone());
                }
            }
        }
        PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn } => {
            for prefix in withdrawn {
                self.adj_rib_in_v6.withdraw(peer, prefix);
                let candidates = self.adj_rib_in_v6.routes_for_prefix(prefix)
                    .into_iter().map(|(_, r)| r.clone()).collect::<Vec<_>>();
                match select_best_v6(&candidates, self.config.always_compare_med) {
                    Some(best) => self.loc_rib_v6.insert_best(*prefix, best.clone()),
                    None => self.loc_rib_v6.remove(prefix),
                }
            }
        }
        _ => {}
    }
}
```

### Pattern 8: IPv6 Outbound Dispatch (RIB-04)

`populate_adj_rib_out` must be extended (or a parallel `populate_adj_rib_out_v6` added) to build `AdjRibOutV6`. IPv6 routes are dispatched only to peers where `peer_supports_ipv6_unicast == true`.

Outbound encoding: IPv6 routes are NOT encoded in `encode_update`'s plain NLRI field. They are emitted as `PathAttribute::MpReachNlri` inside the attributes. The existing encode path in `update.rs` already handles this when the attribute appears in the attributes vec.

A practical approach for sending:
```rust
// Build UPDATE with MpReachNlri for IPv6 routes
let v6_routes = self.adj_rib_out_v6.get_routes(peer_addr);
if let Some(routes) = v6_routes {
    if !routes.is_empty() && supports_ipv6 {
        let nlri: Vec<Ipv6Network> = routes.iter().map(|r| r.prefix).collect();
        // Use next-hop from first route's MpReachNlri attribute
        // (or router's configured IPv6 address)
        let next_hop_global = extract_v6_next_hop(&routes[0]);
        let attr = PathAttribute::MpReachNlri {
            afi: 2, safi: 1,
            next_hop_global,
            next_hop_link_local: None,
            nlri,
        };
        let update = encode_update(&ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![/* origin, as_path, ... */ attr],
            nlri: vec![],
        });
        sender.try_send(PeerCommand::SendUpdate(BgpMessage::Update(update)));
    }
}
```

Note: The next-hop for outbound IPv6 requires the router's own IPv6 address. For Phase 19 (unit-testable), this can be derived from the incoming route's MpReachNlri or stored in `PeerConfig` as a future field. The simplest approach: extract next-hop from the stored `RouteV6`'s attributes (the `MpReachNlri` attribute is preserved in `route.attributes`).

### Anti-Patterns to Avoid

- **Generic Route<N>**: Would require touching all 386 existing tests. The parallel struct pattern is the project decision.
- **IPv6 routes in IPv4 RIB fields**: IPv6 prefixes must never appear in `adj_rib_in`, `loc_rib`, or `adj_rib_out`. The success criteria explicitly state no contamination.
- **IPv4 EoR detection regression**: The existing `is_eor` logic must remain intact for IPv4. The IPv6 EoR detection is an ADDITIONAL branch, not a replacement.
- **Dispatching IPv6 routes to non-IPv6 peers**: The `peer_supports_ipv6_unicast` guard must gate ALL IPv6 outbound dispatch, including withdrawals.
- **Encoding IPv6 prefixes in plain NLRI bytes**: IPv6 withdrawals go in `MP_UNREACH_NLRI` attribute, not in the 2-byte withdrawn field of the UPDATE header.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IPv6 prefix type | Custom prefix struct | `ipnetwork::Ipv6Network` | Already in Cargo.toml; handles mask normalization |
| IPv6 address type | Custom addr type | `std::net::Ipv6Addr` | std type; already used in MpReachNlri |
| Decision process | New V6-specific comparator | Reuse attribute accessor pattern from `select.rs` | Same 9 steps apply regardless of AFI |
| MP NLRI encoding | Custom wire encoding | `PathAttribute::MpReachNlri`/`MpUnreachNlri` + existing `encode_attribute` | Already implemented in `update.rs` lines 722-767 |

**Key insight:** The BGP decision process is prefix-family-agnostic at the attribute level. Only the prefix type changes; all comparison logic (LOCAL_PREF, AS_PATH length, ORIGIN, MED, eBGP vs iBGP, etc.) operates on `Vec<PathAttribute>` which is identical for both families.

## Common Pitfalls

### Pitfall 1: IPv6 EoR is NOT an Empty UPDATE
**What goes wrong:** Checking `parsed.withdrawn.is_empty() && parsed.attributes.is_empty() && parsed.nlri.is_empty()` for IPv6 EoR will always miss it. IPv6 EoR is `UPDATE { attributes: [MP_UNREACH_NLRI { afi=2, safi=1, withdrawn=[] }] }` — it HAS an attribute.
**Why it happens:** RFC 4724 §2 defines IPv4 EoR as an empty UPDATE. RFC 4724 §2 extended by RFC 4760 defines IPv6 EoR as `MP_UNREACH_NLRI` with empty withdrawn list.
**How to avoid:** Inspect `parsed.attributes` for `MpUnreachNlri { afi: 2, safi: 1, withdrawn }` where `withdrawn.is_empty()`. Only dispatch EoR if no other NLRI is present in the UPDATE.
**Warning signs:** Test `ipv6_eor_dispatches_eor_received` consistently fails because `is_eor` check returns false for the MP_UNREACH form.

### Pitfall 2: Existing EorReceived Match Arms Break on Struct Change
**What goes wrong:** Adding `afi` and `safi` fields to `RibCommand::EorReceived` will cause compile errors at every existing `EorReceived { peer }` match arm in manager.rs (at least 3 sites) and in tests.
**Why it happens:** Rust requires exhaustive struct patterns.
**How to avoid:** Use `..` wildcard pattern or add fields with defaults. Plan the manager.rs refactor as a single commit that updates all match arms atomically.
**Warning signs:** `cargo build` produces "missing field `afi`" errors after variant change.

### Pitfall 3: IPv6 Routes Contaminating Adj-RIB-In (RIB-01 Isolation)
**What goes wrong:** Processing `MpReachNlri` nlri entries through the IPv4 `adj_rib_in.insert` path would fail at compile time (Ipv6Network != Ipv4Network), but logic bugs could route them elsewhere.
**Why it happens:** If `handle_update` doesn't scan attributes, IPv6 routes are silently dropped. If it does scan but calls wrong RIB, isolation breaks.
**How to avoid:** The AFI dispatch (`afi: 2, safi: 1` match arm) is the only place V6 routes enter the V6 RIB. Test: after sending IPv6 UPDATE to a peer session, `adj_rib_in.routes_for_prefix(&v4_prefix)` must remain empty.

### Pitfall 4: GR Stale Handling for V6 RIB
**What goes wrong:** `handle_eor_received` currently calls `self.adj_rib_in.clear_peer_stale(peer)`. When IPv6 EoR arrives (AFI=2/SAFI=1), it should clear `adj_rib_in_v6`, not `adj_rib_in`.
**Why it happens:** The existing handler has no AFI awareness.
**How to avoid:** Use the new `afi`/`safi` fields in `EorReceived` to dispatch to the correct table. When `afi=1`, clear IPv4 stale; when `afi=2`, clear IPv6 stale.
**Warning signs:** IPv6 GR stale routes remain after EoR, or IPv4 stale routes are incorrectly cleared by IPv6 EoR.

### Pitfall 5: Decision Process Duplication vs Trait Approach
**What goes wrong:** Copying `compare_routes` logic verbatim into a `compare_routes_v6` function creates two copies to maintain.
**Why it happens:** `Route` and `RouteV6` are separate types; `select_best` is typed to `&[Route]`.
**How to avoid:** Define a small trait (e.g., `BgpRoute`) with the accessor methods, implement for both `Route` and `RouteV6`, then make `compare_routes` generic over `T: BgpRoute`. This is contained to `decision/select.rs` and `rib/types.rs` — not a sweeping change. Alternative: keep two separate functions if trait complexity is undesirable.

## Code Examples

Verified patterns from existing code:

### IPv6 EoR Detection (session.rs extension)
```rust
// Source: src/bgp/attributes.rs lines 115-119, src/session.rs lines 397-399
let is_ipv4_eor = parsed.withdrawn.is_empty()
    && parsed.attributes.is_empty()
    && parsed.nlri.is_empty();

let ipv6_eor = parsed.withdrawn.is_empty()
    && parsed.nlri.is_empty()
    && parsed.attributes.iter().any(|a| matches!(
        a,
        PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn }
        if withdrawn.is_empty()
    ));
```

### Extracting IPv6 Routes from MpReachNlri (manager.rs handle_update)
```rust
// Source: src/bgp/attributes.rs lines 105-112
for attr in &update.attributes {
    if let PathAttribute::MpReachNlri { afi: 2, safi: 1, nlri, .. } = attr {
        for prefix in nlri {
            // insert into adj_rib_in_v6
        }
    }
}
```

### IPv6 Outbound Encoding (existing in update.rs lines 722-750)
```rust
// The PathAttribute::MpReachNlri encode arm already handles afi/safi/next_hop/nlri
// To emit IPv6 routes, build a ParsedUpdate with MpReachNlri in attributes:
let parsed = ParsedUpdate {
    withdrawn: vec![],
    attributes: vec![PathAttribute::MpReachNlri {
        afi: 2, safi: 1,
        next_hop_global,
        next_hop_link_local: None,
        nlri: v6_prefixes,
    }],
    nlri: vec![],
};
let bytes = encode_update(&parsed);
```

### AdjRibInV6 Inner Key Pattern (mirroring AdjRibIn)
```rust
// Source: src/rib/adj_rib_in.rs lines 11, 20-23
// AdjRibIn uses (Ipv4Addr, u8) as inner key from Ipv4Network
// AdjRibInV6 mirrors with (Ipv6Addr, u8) from Ipv6Network:
let key = (prefix.network(), prefix.prefix()); // Ipv6Network → (Ipv6Addr, u8)
peer_table.insert(key, route);
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Single RIB for all AFIs | Per-AFI/SAFI RIB tables | RFC 4760 (2007) | Required for correct MP-BGP |
| Empty UPDATE as universal EoR | Empty UPDATE (AFI=1) + MP_UNREACH_NLRI (AFI=2+) | RFC 4724 + RFC 4760 | IPv6 EoR MUST use MP_UNREACH form |
| Global Route type | Per-project additive parallel structs | Project decision (STATE.md) | Zero churn to 386 existing tests |

**Not deprecated:** The 9-step decision process (RFC 4271 §9.1.2) applies identically to IPv6. No new tiebreakers are needed.

## Open Questions

1. **Next-hop for IPv6 outbound advertisements**
   - What we know: `apply_ebgp_outbound_attrs` rewrites IPv4 next-hop to local address. IPv6 outbound needs the router's own IPv6 address.
   - What's unclear: `PeerConfig` currently has `address: Ipv4Addr` and `local_address: Option<Ipv4Addr>`. No IPv6 local address field exists yet.
   - Recommendation: For Phase 19 (unit testing only — no live session), preserve the incoming route's `MpReachNlri` next-hop field as-is. Full next-hop rewrite for IPv6 eBGP outbound is Phase 22 scope (dual-stack transport). Document this limitation clearly in outbound dispatch code.

2. **GR stale retention for V6 (cross-phase concern)**
   - What we know: `handle_peer_down_gr` calls `adj_rib_in.mark_peer_stale`. A GR peer with IPv6 capability would also need `adj_rib_in_v6.mark_peer_stale`.
   - What's unclear: Phase 19 success criteria don't mention GR interaction for IPv6.
   - Recommendation: Add `mark_peer_stale` / `clear_peer_stale` / `remove_peer` calls for V6 RIB wherever the IPv4 calls appear. Mirror behavior exactly. This is mechanical and does not require new test coverage beyond what EoR tests already verify.

3. **Policy application for IPv6 routes**
   - What we know: `policy::apply_inbound` takes a `&Route` (IPv4). Phase 20 adds IPv6 policy (POL-01, POL-02).
   - Recommendation: In Phase 19, skip policy for IPv6 routes (accept all). Add a `// Phase 20: apply_inbound_v6 here` comment at the accept point.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`#[test]`, `#[tokio::test]`) |
| Config file | none — inline module tests |
| Quick run command | `cargo test --lib rib::` |
| Full suite command | `cargo test --lib` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| RIB-01 | IPv6 routes in `AdjRibInV6` do not appear in `AdjRibIn` | unit | `cargo test --lib rib::adj_rib_in_v6` | ❌ Wave 0 |
| RIB-01 | IPv6 routes in `LocRibV6` do not appear in `LocRib` | unit | `cargo test --lib rib::loc_rib_v6` | ❌ Wave 0 |
| RIB-01 | 386 existing IPv4 tests continue to pass after V6 additions | regression | `cargo test --lib` | existing |
| RIB-02 | `LocRibV6` selects best IPv6 path by 9-step process | unit | `cargo test --lib rib::manager::tests::ipv6_best_path` | ❌ Wave 0 |
| RIB-02 | `LocRibV6` updates when competing peer re-advertises | unit | `cargo test --lib rib::manager::tests::ipv6_competing_routes` | ❌ Wave 0 |
| RIB-03 | IPv6 EoR (empty MpUnreachNlri) dispatches `EorReceived{afi:2,safi:1}` | unit | `cargo test --lib rib::manager::tests::ipv6_eor_dispatches` | ❌ Wave 0 |
| RIB-03 | IPv4 EoR (empty UPDATE) still dispatches correctly | regression | `cargo test --lib rib::manager::tests` | existing |
| RIB-04 | IPv6 routes only sent to peers with `peer_supports_ipv6_unicast=true` | unit | `cargo test --lib rib::manager::tests::ipv6_outbound_gating` | ❌ Wave 0 |
| RIB-04 | No IPv6 routes dispatched to IPv4-only peers | unit | `cargo test --lib rib::manager::tests::ipv6_no_dispatch_ipv4_peer` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib rib::`
- **Per wave merge:** `cargo test --lib`
- **Phase gate:** Full suite (386 + new tests) green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/rib/adj_rib_in_v6.rs` — unit tests for `AdjRibInV6` CRUD operations (covers RIB-01)
- [ ] `src/rib/loc_rib_v6.rs` — unit tests for `LocRibV6` best-path storage (covers RIB-01)
- [ ] `src/rib/adj_rib_out_v6.rs` — unit tests for `AdjRibOutV6` set/get/remove (covers RIB-01)
- [ ] `src/rib/manager.rs` — new test functions for V6 dispatch, EoR, outbound gating (covers RIB-02, RIB-03, RIB-04)
- [ ] `src/decision/select.rs` — `select_best_v6` or trait-based generalization (covers RIB-02)

No new framework install needed — existing `cargo test` infrastructure covers all requirements.

## Sources

### Primary (HIGH confidence)
- Direct code inspection: `src/rib/adj_rib_in.rs`, `src/rib/loc_rib.rs`, `src/rib/adj_rib_out.rs`, `src/rib/types.rs` — struct shapes and API surfaces
- Direct code inspection: `src/rib/manager.rs` lines 32-111, 417-563, 736-762, 964-980 — RibCommand variants, handle_update, handle_eor_received, outbound dispatch
- Direct code inspection: `src/decision/select.rs` — 9-step decision process; all steps operate on `Vec<PathAttribute>`
- Direct code inspection: `src/bgp/attributes.rs` lines 105-119 — `PathAttribute::MpReachNlri` and `MpUnreachNlri` types
- Direct code inspection: `src/bgp/update.rs` lines 722-767 — existing MP attribute encode path
- Direct code inspection: `src/session.rs` lines 395-415 — current EoR detection and dispatch
- Project STATE.md — "Additive parallel V6 structs, not generics" confirmed project decision
- `Cargo.toml` line 21 — `ipnetwork = "0.20"` confirmed; `Ipv6Network` available

### Secondary (MEDIUM confidence)
- RFC 4724 §2: IPv4 EoR = empty UPDATE; IPv6 EoR = MP_UNREACH_NLRI with AFI=2/SAFI=1, empty withdrawn
- RFC 4760 §4: MP_UNREACH_NLRI wire format and semantics

### Tertiary (LOW confidence)
None.

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all types verified in Cargo.toml and existing source
- Architecture: HIGH — parallel struct pattern confirmed as project decision; all integration points located in code
- Pitfalls: HIGH — EoR detection logic verified by reading actual session.rs; GR interaction verified by reading manager.rs

**Research date:** 2026-03-22
**Valid until:** 2026-04-22 (stable Rust + bgp codebase; no external dependencies changing)
