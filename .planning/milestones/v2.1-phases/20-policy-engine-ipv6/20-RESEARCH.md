# Phase 20: Policy Engine IPv6 - Research

**Researched:** 2026-03-22
**Domain:** Rust BGP policy engine — IPv6 prefix lists, address-family guards, route map V6 next-hop set
**Confidence:** HIGH (all findings from direct source inspection; no external lookup required)

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion (pure infrastructure phase).

### Claude's Discretion
- Whether to create separate `prefix_list_v6.rs` or extend existing `prefix_list.rs` with Ipv6Network support
- How to represent IPv6 prefix list entries in config types (separate type or enum wrapper)
- How to implement address-family guards in route map evaluation (type-based dispatch or AF tag)
- How to add IPv6 next-hop set action to route maps
- Whether `entry_matches_route` gets a V6 variant or uses trait-based dispatch

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| POL-01 | Prefix lists can match IPv6 prefixes | New `PrefixListEntryV6` / `evaluate_prefix_list_v6` mirrors existing IPv4 logic with `Ipv6Network` |
| POL-02 | Route maps apply address-family guards (IPv4 rules skip IPv6 routes and vice versa) | `entry_matches_route_v6` function in route_map.rs; AF guard prevents `PrefixList` IPv4 clause from hitting `RouteV6` |
| POL-03 | Route maps can set/match IPv6 next-hop | New `SetAction::NextHopV6` variant rewrites `MpReachNlri.next_hop_global` in cloned `RouteV6` |
</phase_requirements>

---

## Summary

Phase 20 extends the policy engine from IPv4-only to dual-stack. The existing IPv4 policy infrastructure (`PrefixListEntry`, `evaluate_prefix_list`, `entry_matches_route`, `apply_inbound`/`apply_outbound`) is well-factored and can be mirrored directly for IPv6 without touching the IPv4 path. The project's "additive parallel V6 structs" convention (established in Phase 19) applies here too.

Three concrete gaps exist: (1) no IPv6 prefix list entry type or matching function, (2) `entry_matches_route` only accepts `Route` (IPv4), so it silently cannot be called on `RouteV6` at compile time — but the manager contains a Phase 20 TODO where `apply_inbound_v6` is meant to be called, and `populate_adj_rib_out_v6` has a "pass through without policy" comment; (3) `SetAction::NextHop` carries `Ipv4Addr` and cannot express an IPv6 next-hop.

The address-family guard requirement (POL-02) is the subtlest: it means that a `RouteMapEntry` whose `MatchClause::PrefixList` references an IPv4 prefix list must NOT match a `RouteV6` even if the route map name happens to be referenced in a V6 peer config. The safest implementation is a separate `evaluate_route_map_v6` function that, when it encounters a `MatchClause::PrefixList`, calls `evaluate_prefix_list_v6` against the IPv6 prefix-list table — and if the named list contains only IPv4 entries, the V6 route simply gets no match (false). This is type-enforced, not a runtime check.

**Primary recommendation:** Add `PrefixListEntryV6` + `evaluate_prefix_list_v6` in `prefix_list.rs`, add `MatchClause::PrefixListV6` + `SetAction::NextHopV6` in `config/types.rs`, add `evaluate_route_map_v6` in `route_map.rs`, add `apply_inbound_v6`/`apply_outbound_v6` in `policy/mod.rs`, and wire both functions into `handle_update` and `populate_adj_rib_out_v6` in `manager.rs`.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `ipnetwork` (already in Cargo.toml) | current | `Ipv6Network` for prefix matching | Same crate used for `Ipv4Network` — no new dependency |

No new crate dependencies needed. All required types (`Ipv6Network`, `Ipv6Addr`, `PathAttribute::MpReachNlri`) are already present.

**Installation:** No new packages. `ipnetwork` is already used for `Ipv4Network` and `Ipv6Network`.

---

## Architecture Patterns

### Recommended Project Structure

No new files strictly required. All changes fit within the existing policy module:

```
src/
├── config/types.rs              # add PrefixListEntryV6, PrefixListV6, MatchClause::PrefixListV6, SetAction::NextHopV6
├── policy/
│   ├── mod.rs                   # add apply_inbound_v6 / apply_outbound_v6
│   ├── prefix_list.rs           # add evaluate_prefix_list_v6 / entry_matches_v6
│   └── route_map.rs             # add evaluate_route_map_v6 / entry_matches_route_v6 / apply_set_actions_v6
└── rib/manager.rs               # wire apply_inbound_v6 at Phase 20 TODO site; wire apply_outbound_v6 in populate_adj_rib_out_v6
```

### Pattern 1: Parallel V6 Type (established convention)

**What:** Mirror `PrefixListEntry` (uses `Ipv4Network`) with a new `PrefixListEntryV6` (uses `Ipv6Network`). Same `seq`, `action`, `ge`, `le` fields; only `prefix` type changes.

**When to use:** Everywhere the IPv4 struct uses `Ipv4Network`/`Ipv4Addr`.

**Example (config/types.rs):**
```rust
// Source: mirrors PrefixListEntry exactly
#[derive(Debug, Clone, Deserialize)]
pub struct PrefixListEntryV6 {
    pub seq: u32,
    pub action: PolicyAction,
    pub prefix: Ipv6Network,
    pub ge: Option<u8>,
    pub le: Option<u8>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PrefixListV6 {
    pub name: String,
    pub entries: Vec<PrefixListEntryV6>,
}
```

RouterConfig gains a `prefix_lists_v6: Vec<PrefixListV6>` field with `#[serde(default)]`.

### Pattern 2: V6 Prefix List Matching Function

**What:** `entry_matches_v6(entry: &PrefixListEntryV6, candidate: &Ipv6Network) -> bool` mirrors `entry_matches` exactly; `Ipv6Network::contains` and `.prefix()` behave identically to the IPv4 equivalents via the `ipnetwork` crate.

**Example (prefix_list.rs):**
```rust
// Source: mirrors entry_matches with Ipv6Network
pub fn entry_matches_v6(entry: &PrefixListEntryV6, candidate: &Ipv6Network) -> bool {
    if !entry.prefix.contains(candidate.network()) {
        return false;
    }
    let plen = candidate.prefix();
    match (entry.ge, entry.le) {
        (None, None)         => plen == entry.prefix.prefix(),
        (Some(ge), None)     => plen >= ge,
        (None, Some(le))     => plen <= le,
        (Some(ge), Some(le)) => plen >= ge && plen <= le,
    }
}

pub fn evaluate_prefix_list_v6(
    entries: &[PrefixListEntryV6],
    prefix: &Ipv6Network,
) -> Option<PolicyAction> {
    let mut sorted: Vec<&PrefixListEntryV6> = entries.iter().collect();
    sorted.sort_by_key(|e| e.seq);
    for entry in sorted {
        if entry_matches_v6(entry, prefix) {
            return Some(entry.action.clone());
        }
    }
    None
}
```

### Pattern 3: Address-Family Guard in Route Map Evaluation

**What:** `evaluate_route_map_v6` takes `&RouteV6` and `&HashMap<String, Vec<PrefixListEntryV6>>` (the V6 prefix list table). When a `MatchClause::PrefixList` appears, it looks up in the V6 prefix list table. If the named list does not exist (because only an IPv4 list with that name exists), lookup returns `None` → false → route skipped. No special "AF guard" tag needed — type separation enforces it.

**Key insight for POL-02:** The guard is structural: `evaluate_prefix_list_v6` only accepts `&Ipv6Network`, so IPv4 prefix list entries (carrying `Ipv4Network`) can never be passed in. The separate `prefix_lists_v6` map in `PolicyDb` is the isolation boundary.

**Example (route_map.rs):**
```rust
fn entry_matches_route_v6(
    entry: &RouteMapEntry,
    prefix_lists_v6: &HashMap<String, Vec<PrefixListEntryV6>>,
    route: &RouteV6,
) -> bool {
    for clause in &entry.match_clauses {
        let matched = match clause {
            MatchClause::PrefixList { name } => {
                match prefix_lists_v6.get(name) {
                    Some(entries) => evaluate_prefix_list_v6(entries, &route.prefix)
                        == Some(PolicyAction::Permit),
                    None => false,  // AF guard: IPv4-only list → no match for V6 route
                }
            }
            MatchClause::Community { value } => { /* same as IPv4 */ }
            MatchClause::AsPathContains { substring } => { /* same as IPv4 */ }
            // ExtCommunity, LargeCommunity same as IPv4 — attributes are AF-agnostic
            _ => { /* ... */ }
        };
        if !matched { return false; }
    }
    true
}
```

### Pattern 4: IPv6 Next-Hop Set Action

**What:** `SetAction::NextHopV6 { addr: Ipv6Addr }` rewrites `PathAttribute::MpReachNlri.next_hop_global` in the cloned route's attributes vector.

**Example (config/types.rs + route_map.rs):**
```rust
// In SetAction enum (config/types.rs):
NextHopV6 { addr: Ipv6Addr },

// In apply_set_actions_v6 (route_map.rs):
SetAction::NextHopV6 { addr } => {
    for attr in attrs.iter_mut() {
        if let PathAttribute::MpReachNlri { next_hop_global, .. } = attr {
            *next_hop_global = *addr;
        }
    }
}
```

Note: `SetAction::NextHop` (IPv4) applied to a `RouteV6` in `apply_set_actions_v6` is a no-op — the match arm is simply absent, completing the AF guard for set actions.

### Pattern 5: PolicyDb V6 Extension

**What:** `PolicyDb` gains a `prefix_lists_v6: HashMap<String, Vec<PrefixListEntryV6>>` field, populated from `config.prefix_lists_v6`.

```rust
pub struct PolicyDb {
    pub prefix_lists: HashMap<String, Vec<PrefixListEntry>>,        // IPv4
    pub prefix_lists_v6: HashMap<String, Vec<PrefixListEntryV6>>,   // IPv6
    pub route_maps: HashMap<String, Vec<RouteMapEntry>>,
}
```

### Pattern 6: apply_inbound_v6 / apply_outbound_v6 in policy/mod.rs

These are direct mirrors of `apply_inbound`/`apply_outbound` with `Route` replaced by `RouteV6` and `evaluate_route_map` replaced by `evaluate_route_map_v6`.

RFC 8212 applies equally to IPv6: eBGP V6 routes without an inbound route map are rejected.

### Pattern 7: Wire Points in manager.rs

**Inbound (handle_update, line 609 "Phase 20: apply_inbound_v6 policy here"):**
```rust
// Replace:
//   // Phase 20: apply_inbound_v6 policy here
//   self.adj_rib_in_v6.insert(peer, *v6_prefix, v6_route);

let v6_route = match policy::apply_inbound_v6(&v6_route, &peer_policy, &self.policy_db) {
    Some(r) => r,
    None => continue,
};
self.adj_rib_in_v6.insert(peer, *v6_prefix, v6_route);
```

**Outbound (populate_adj_rib_out_v6, line 484 "For Phase 19: pass through without policy"):**
```rust
// Replace the pass-through with:
if let Some(out_route) = policy::apply_outbound_v6(best_route, &peer_policy, &self.policy_db) {
    peer_routes.push(out_route);
}
```

Note: `peer_policy_config` currently uses `Ipv4Addr` lookup from `peer.ip()` (line 404-424). For IPv6 peers (when Phase 22 adds IPv6 transport), `peer.ip()` would be an `IpAddr::V6`. Phase 20 does not need to change `peer_policy_config` — Phase 19 IPv6 peers still connect via IPv4 transport. The `peer_policy_config` fallback for `IpAddr::V6` already returns `is_ebgp: true` (conservative), which is safe for now.

### Anti-Patterns to Avoid

- **Shared prefix list namespace across AFs:** Using a single `HashMap<String, Vec<PrefixListEntry>>` for both IPv4 and IPv6 entries (e.g., via an enum wrapper) risks the AF guard being a runtime check instead of a compile-time type separation. Use two separate maps.
- **Mutating `apply_set_actions` to handle both AF:** Passing `RouteV6.attributes` through the IPv4 `apply_set_actions` is tempting since both use `Vec<PathAttribute>`, but `SetAction::NextHop` (IPv4 Addr) would then apply to V6 routes incorrectly. Use `apply_set_actions_v6` that omits the IPv4-only arms.
- **Skipping RFC 8212 for IPv6:** The same "no outbound policy on eBGP → reject" rule must apply to V6. Do not add a V6-specific bypass.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IPv6 network containment check | Custom bit-mask logic | `Ipv6Network::contains()` from `ipnetwork` | Already used throughout; handles all edge cases |
| IPv6 prefix length extraction | Bit shift | `Ipv6Network::prefix()` | Type-safe, consistent with IPv4 path |
| IPv6 address parsing in tests | Manual byte arrays | `"2001:db8::/32".parse::<Ipv6Network>()` | Same pattern as IPv4 tests |

**Key insight:** The `ipnetwork` crate exposes `Ipv6Network` with the same API surface as `Ipv4Network` — `contains()`, `prefix()`, `network()`. The IPv6 matching logic is structurally identical to IPv4; only type annotations change.

---

## Common Pitfalls

### Pitfall 1: IPv4 prefix list silently matching IPv6 routes
**What goes wrong:** If `entry_matches_route_v6` consults the IPv4 `prefix_lists` map instead of `prefix_lists_v6`, an IPv4 prefix list entry could match against the `route.prefix` field which is now `Ipv6Network` — causing a type error at compile time in Rust. This is actually caught at compile time in the type-safe design.
**Why it happens:** Accidentally passing `&self.policy_db.prefix_lists` instead of `&self.policy_db.prefix_lists_v6` to `evaluate_route_map_v6`.
**How to avoid:** `evaluate_route_map_v6` signature must accept `&HashMap<String, Vec<PrefixListEntryV6>>` — compiler enforces correct call site.
**Warning signs:** Compiler error "expected `PrefixListEntry`, found `PrefixListEntryV6`" if wrong map passed — this is a good thing.

### Pitfall 2: SetAction::NextHop (IPv4) applied to IPv6 route
**What goes wrong:** If `apply_set_actions` (IPv4 version) is called on `RouteV6.attributes`, the `SetAction::NextHop { addr: Ipv4Addr }` arm would add `PathAttribute::NextHop(addr)` to a V6 route, polluting it with an IPv4 next-hop attribute.
**Why it happens:** `RouteV6.attributes` is `Vec<PathAttribute>` — same type as `Route.attributes` — so the IPv4 `apply_set_actions` compiles against V6 routes.
**How to avoid:** Always use `apply_set_actions_v6` for V6 routes. This function does not include the `SetAction::NextHop` arm.

### Pitfall 3: peer_policy_config IPv6 peer address fallback
**What goes wrong:** `peer_policy_config` extracts `Ipv4Addr` from `peer.ip()` and returns conservative defaults for non-IPv4 peers (line 406-410). In Phase 20, all V6 peers still connect over IPv4 transport (Phase 22 adds IPv6 TCP), so this is currently safe. But inbound policy lookup must call `peer_policy_config(peer)` where `peer` is still an IPv4 `SocketAddr`.
**Why it happens:** The `handle_update` call site at line 547 already has `let peer_policy = self.peer_policy_config(peer)` which works correctly. The gap is only in `populate_adj_rib_out_v6` which currently does not call `peer_policy_config` at all.
**How to avoid:** Add `let peer_policy = self.peer_policy_config(peer_addr)` at the top of the per-peer loop in `populate_adj_rib_out_v6`, mirroring `populate_adj_rib_out`.

### Pitfall 4: Forgetting ge/le semantics for IPv6 prefix lengths
**What goes wrong:** IPv6 prefix lengths go up to 128 (not 32). The `ge` and `le` fields are `Option<u8>` which can hold 0–255, so no overflow issue. But a test using `le: Some(32)` would behave unexpectedly — it would only match prefixes with length ≤ 32.
**Why it happens:** Copy-paste from IPv4 tests without adjusting prefix length ranges.
**How to avoid:** IPv6 test cases must use meaningful values: `ge: Some(32), le: Some(48)` for typical IPv6 filtering, and `le: Some(128)` for "match any IPv6 prefix" scenarios.

### Pitfall 5: TOML deserialization of Ipv6Network
**What goes wrong:** `ipnetwork::Ipv6Network` implements `FromStr` but the `Deserialize` impl may require a specific format. The existing `Ipv4Network` TOML deserialization in `PrefixListEntry` works because `ipnetwork` implements serde `Deserialize` with the `serde` feature.
**Why it happens:** Potentially missing serde feature flag.
**How to avoid:** Check `Cargo.toml` — `ipnetwork` is likely already listed with `features = ["serde"]` since `Ipv4Network` deserialization already works. Verify the same feature covers `Ipv6Network` (it does — both types are in the same crate feature).

---

## Code Examples

Verified patterns from direct source inspection:

### Existing IPv4 Prefix List Match (prefix_list.rs:5)
```rust
pub fn entry_matches(entry: &PrefixListEntry, candidate: &Ipv4Network) -> bool {
    if !entry.prefix.contains(candidate.network()) {
        return false;
    }
    let plen = candidate.prefix();
    match (entry.ge, entry.le) {
        (None, None)         => plen == entry.prefix.prefix(),
        (Some(ge), None)     => plen >= ge,
        (None, Some(le))     => plen <= le,
        (Some(ge), Some(le)) => plen >= ge && plen <= le,
    }
}
```
Mirror this exactly with `Ipv6Network` for `entry_matches_v6`.

### Existing Phase 20 TODO Wire Point (manager.rs:609)
```rust
// Phase 20: apply_inbound_v6 policy here
self.adj_rib_in_v6.insert(peer, *v6_prefix, v6_route);
```
Replace this comment with the actual `apply_inbound_v6` call before the insert.

### Existing V6 Outbound Pass-Through (manager.rs:484)
```rust
// For Phase 19: pass through all LocRibV6 routes without policy (Phase 20 adds policy).
for (_prefix, best_route) in self.loc_rib_v6.all_routes() {
    if best_route.peer_info.peer_addr == peer_addr {
        continue;
    }
    peer_routes.push(best_route.clone());
}
```
Replace the unconditional push with an `apply_outbound_v6` call.

### MpReachNlri Next-Hop Rewrite Pattern
```rust
// Rewrite next_hop_global in-place on the cloned attributes vec:
for attr in attrs.iter_mut() {
    if let PathAttribute::MpReachNlri { next_hop_global, .. } = attr {
        *next_hop_global = *addr;
    }
}
```
This is the only correct way to set an IPv6 next-hop — `MpReachNlri` is the carrier, not a standalone `NextHop` attribute (which is IPv4-only per RFC 4760 §5).

### RouterConfig V6 Prefix List Field (config/types.rs pattern)
```rust
#[serde(default)]
pub prefix_lists_v6: Vec<PrefixListV6>,
```
No migration needed — `#[serde(default)]` means all existing TOML configs without this field continue to deserialize correctly.

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| IPv4-only PrefixListEntry | Parallel PrefixListEntryV6 | Phase 20 | No generics complexity; IPv4 test suite (433 tests) stays untouched |
| No V6 policy in manager | apply_inbound_v6 at line 609 TODO site | Phase 20 | V6 routes get RFC 8212 enforcement |
| V6 pass-through in populate_adj_rib_out_v6 | apply_outbound_v6 call | Phase 20 | V6 outbound filtering enabled |

---

## Open Questions

1. **Should `MatchClause::PrefixList` be reused for both IPv4 and IPv6, distinguished by lookup table, or should there be `MatchClause::PrefixListV6`?**
   - What we know: A single `MatchClause::PrefixList { name }` used in both IPv4 and V6 route map evaluation is simpler for operators — one name references whichever AF is relevant to the route being evaluated.
   - What's unclear: Whether a future operator scenario needs a single route map entry to simultaneously match IPv4 and IPv6 routes with different prefix lists of the same name.
   - Recommendation: Reuse `MatchClause::PrefixList { name }` for both AFs. The AF guard is enforced by which function is called (`evaluate_route_map` vs `evaluate_route_map_v6`) and which prefix list table is consulted. Operators configure separate prefix lists with distinct names (e.g., "FILTER-V4" vs "FILTER-V6").

2. **Does `apply_outbound_v6` need eBGP attribute rewriting (AS_PATH prepend, next-hop-self)?**
   - What we know: The IPv4 `populate_adj_rib_out` calls `apply_ebgp_outbound_attrs` after `apply_outbound`. In Phase 19, V6 outbound skips this entirely.
   - What's unclear: Whether Phase 20 should add `apply_ebgp_outbound_attrs` for V6 or leave it for a later phase.
   - Recommendation: Phase 20 scope is policy filtering only (POL-01 through POL-03). Skip eBGP attribute rewriting for V6 in this phase — that is a Phase 22+ concern. The `populate_adj_rib_out_v6` outbound path is already doing minimal processing in Phase 19.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`#[test]`, `cargo test --lib`) |
| Config file | none — inline `#[cfg(test)]` modules |
| Quick run command | `cargo test --lib -q 2>&1 \| tail -5` |
| Full suite command | `cargo test --lib 2>&1 \| tail -5` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| POL-01 | IPv6 prefix list entry matches IPv6 CIDR with ge/le | unit | `cargo test --lib prefix_list::tests -q` | Wave 0 — new tests in prefix_list.rs |
| POL-01 | IPv6 prefix list does NOT match IPv4 route (type separation) | unit | `cargo test --lib prefix_list::tests -q` | Wave 0 |
| POL-02 | Route map with IPv4 PrefixList clause evaluates false for RouteV6 (AF guard) | unit | `cargo test --lib route_map::tests -q` | Wave 0 — new tests in route_map.rs |
| POL-02 | apply_inbound_v6 wired in handle_update via integration test | unit | `cargo test --lib ipv6_pipeline_tests -q` | Wave 0 — extend existing ipv6_pipeline_tests mod |
| POL-03 | SetAction::NextHopV6 rewrites MpReachNlri.next_hop_global in cloned RouteV6 | unit | `cargo test --lib route_map::tests -q` | Wave 0 |
| POL-03 | SetAction::NextHopV6 does not affect IPv4 Route | unit | `cargo test --lib route_map::tests -q` | Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib -q 2>&1 | tail -5`
- **Per wave merge:** `cargo test --lib 2>&1 | tail -5`
- **Phase gate:** Full suite green before `/gsd:verify-work` — all 433 existing tests must remain green

### Wave 0 Gaps
- [ ] New test functions in `src/policy/prefix_list.rs` `#[cfg(test)]` — covers POL-01
- [ ] New test functions in `src/policy/route_map.rs` `#[cfg(test)]` — covers POL-02, POL-03
- [ ] New test functions in `src/rib/manager.rs` `ipv6_pipeline_tests` mod — covers POL-02 inbound V6 policy wiring

*(No new files needed — all tests are inline in existing modules per project convention)*

---

## Sources

### Primary (HIGH confidence)
- Direct source inspection: `src/policy/prefix_list.rs` — existing `entry_matches` / `evaluate_prefix_list` pattern
- Direct source inspection: `src/policy/route_map.rs` — existing `entry_matches_route` / `evaluate_route_map` / `apply_set_actions` pattern
- Direct source inspection: `src/config/types.rs` — existing `PrefixListEntry`, `MatchClause`, `SetAction` types
- Direct source inspection: `src/rib/types.rs` — `RouteV6` definition with `Ipv6Network` prefix and `Vec<PathAttribute>` attributes
- Direct source inspection: `src/rib/manager.rs` lines 468-494, 596-654 — Phase 20 TODO comment, V6 outbound pass-through, `peer_policy_config` IPv6 fallback
- Direct source inspection: `src/policy/mod.rs` — `PolicyDb`, `apply_inbound`, `apply_outbound` pattern
- Direct source inspection: `src/bgp/attributes.rs` — `PathAttribute::MpReachNlri` carries `next_hop_global: Ipv6Addr`

### Secondary (MEDIUM confidence)
- `.planning/STATE.md` project decisions: "Additive parallel V6 structs, not generics" — confirmed by RouteV6 in types.rs
- `.planning/CONTEXT.md` for phase 20 — implementation choices confirmed as discretion

### Tertiary (LOW confidence)
- None

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new deps; all types already in codebase
- Architecture: HIGH — mirrors existing patterns directly; Phase 20 TODO site confirmed in source
- Pitfalls: HIGH — identified from type structure and manager.rs code paths

**Research date:** 2026-03-22
**Valid until:** 2026-04-22 (stable — internal codebase only)
