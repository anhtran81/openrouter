# Phase 6: iBGP Peering - Research

**Researched:** 2026-03-19
**Domain:** iBGP attribute processing, split horizon, next-hop-self, LOCAL_PREF propagation in Rust/Tokio BGP implementation
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- iBGP identified by: `remote_as == local_as` (already detectable via RouteSource)
- No AS_PATH prepend for iBGP outbound (Phase 5's eBGP gate already handles the eBGP path; iBGP must simply NOT enter that path)
- LOCAL_PREF: set to 100 when eBGP route enters Loc-RIB if not present; propagate existing value for iBGP-learned routes
- Next-hop-self: when advertising eBGP-learned routes to iBGP peers, rewrite NEXT_HOP to own address
- iBGP split horizon: do NOT readvertise iBGP-learned routes to other iBGP peers (without route reflector — Phase 7 adds that)

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase.

### Deferred Ideas (OUT OF SCOPE)
- iBGP full mesh (Phase 7 route reflector eliminates this need)
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| IBG-01 | Router peers with internal AS neighbors | `remote_as == local_as` detection already exists in `session.rs` via `peer_is_ibgp`; `RouteSource::Ibgp` already flows through RIB pipeline; iBGP pass-through for policy already works; only Containerlab topology with iBGP peer missing |
| IBG-02 | Router does not prepend AS_PATH for iBGP advertisements | `populate_adj_rib_out` already has an eBGP branch with `apply_ebgp_outbound_attrs`; the iBGP branch currently does `out_route` passthrough — no AS_PATH modification. This is already correct; just needs a dedicated `apply_ibgp_outbound_attrs` function to apply next-hop-self and LOCAL_PREF strip |
| IBG-03 | Router implements next-hop-self for iBGP peers | The `else` branch in `populate_adj_rib_out` (line 149) passes `out_route` unmodified for iBGP; need to add NEXT_HOP rewrite using `local_address_for_peer` for eBGP-learned routes advertised to iBGP peers |
| IBG-04 | Router propagates LOCAL_PREF within the AS | Inbound: set LOCAL_PREF=100 on eBGP-received routes before Loc-RIB entry (not yet done — current code uses `route.local_pref()` in decision process which returns 100 for eBGP but doesn't add the attribute to the route itself); outbound: include LOCAL_PREF in iBGP advertisements; strip LOCAL_PREF before eBGP advertisements (RFC 4271 §5.1.5) |
</phase_requirements>

---

## Summary

Phase 6 implements four iBGP-specific route processing behaviours on top of the already-working Phase 5 eBGP pipeline. The codebase is in excellent shape: `RouteSource::Ibgp` already exists and flows through the entire pipeline, iBGP inbound pass-through is already enforced in the policy engine, and `peer_is_ibgp` is already set in `SessionState`. The four remaining gaps are all in `manager.rs`:

1. **AS_PATH not modified for iBGP outbound** — already technically correct (the iBGP branch skips `apply_ebgp_outbound_attrs`), but needs a dedicated `apply_ibgp_outbound_attrs` function for explicitness and to carry items 3 and 4.
2. **Next-hop-self** — the iBGP outbound path must rewrite NEXT_HOP to the local interface address when the route was originally eBGP-learned. The `local_address_for_peer` helper already resolves per-peer local address.
3. **LOCAL_PREF inbound normalization** — eBGP-learned routes must have `LOCAL_PREF=100` added to their attribute list as they enter Loc-RIB, so iBGP peers receive the attribute explicitly.
4. **iBGP split horizon** — `populate_adj_rib_out` must skip routes whose `RouteSource` is `Ibgp` when building the outbound set for iBGP peers.

The Containerlab topology plan already has `frr-3` (AS 65000, 10.0.0.9, link 10.0.0.8/30) and customer prefix `10.102.0.0/24` pre-assigned for Phase 6. The Phase 5 topology file must be extended with a third link and a new FRR config for the iBGP peer.

**Primary recommendation:** Implement `apply_ibgp_outbound_attrs` mirroring `apply_ebgp_outbound_attrs`, add LOCAL_PREF normalization at the Adj-RIB-In insertion point, add iBGP split horizon in `populate_adj_rib_out`, then add a new `labs/frr-3/` FRR config with iBGP peering.

---

## Standard Stack

### Core (no changes from Phase 5)
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tokio | 1.x | Async runtime | Already in use |
| ipnetwork | 0.20 | Ipv4Network keys | Already in use |
| tracing | 0.1 | Structured logging | Already in use |

No new dependencies are required for Phase 6. All iBGP processing is pure attribute manipulation on existing types.

**Installation:** No new packages needed.

---

## Architecture Patterns

### Existing Pattern: `apply_ebgp_outbound_attrs` (source of truth)

Located in `src/rib/manager.rs` lines 317-350. This is the exact pattern to mirror for iBGP:
- Takes a `Route` by value (operates on clone — never mutates Loc-RIB)
- Iterates `route.attributes.iter_mut()`, matching on attribute variants
- Falls back to inserting the attribute if not found
- Is a free function (directly unit-testable without constructing `RibManager`)

The iBGP variant, `apply_ibgp_outbound_attrs`, follows the same structure but:
- Does NOT modify AS_PATH (IBG-02)
- Rewrites NEXT_HOP to local interface address only for eBGP-learned routes (IBG-03)
- Strips LOCAL_PREF if somehow present (defensive — it must be set correctly at inbound)
- Does NOT add AS_PATH or create it

### Pattern: LOCAL_PREF Inbound Normalization

RFC 4271 §5.1.5: LOCAL_PREF is well-known discretionary and only sent to iBGP peers. When a route arrives from an eBGP peer, it must NOT carry LOCAL_PREF from the wire (FRR will not send it on eBGP sessions anyway), and the local router must assign LOCAL_PREF=100 (the conventional default) before the route enters Loc-RIB so that iBGP peers receive the value explicitly.

The correct insertion point is in `handle_update` after inbound policy is applied and before `adj_rib_in.insert()`. The `RouteSource` is already available at that point.

```rust
// Source: RFC 4271 §5.1.5 + existing handle_update in manager.rs
// After apply_inbound, before adj_rib_in.insert:
let route = normalize_local_pref(route);
```

```rust
/// For eBGP-received routes: ensure LOCAL_PREF=100 is in the attribute list.
/// For iBGP-received routes: propagate existing LOCAL_PREF as-is.
/// RFC 4271 §5.1.5 — LOCAL_PREF is only meaningful within the AS.
fn normalize_local_pref(mut route: Route) -> Route {
    if route.source.is_ebgp() {
        // Remove any LOCAL_PREF a misbehaving eBGP peer might have sent
        route.attributes.retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
        // Add LOCAL_PREF=100 so iBGP peers receive it explicitly
        route.attributes.push(PathAttribute::LocalPref(100));
    }
    // iBGP routes: pass through — LOCAL_PREF already present from originating router
    route
}
```

### Pattern: iBGP Split Horizon in `populate_adj_rib_out`

The existing `populate_adj_rib_out` iterates `loc_rib.all_routes()` for each peer. For iBGP peers, routes whose source is `RouteSource::Ibgp` must be skipped entirely:

```rust
// Source: RFC 4271 §9.1.3, iBGP split horizon rule
// In populate_adj_rib_out, inside the per-route loop:
if !peer_policy.is_ebgp && best_route.source == RouteSource::Ibgp { .. } {
    continue; // iBGP split horizon: do not readvertise iBGP-learned routes to iBGP peers
}
```

Note: `RouteSource` needs `PartialEq` for the `Ibgp { .. }` pattern — it already derives `PartialEq`. Use `matches!` macro for pattern matching without binding the `remote_as` field.

### Pattern: `apply_ibgp_outbound_attrs`

```rust
/// Apply iBGP outbound attribute transformations:
///   1. Do NOT modify AS_PATH (IBG-02).
///   2. Rewrite NEXT_HOP to local interface address for eBGP-learned routes (IBG-03 / next-hop-self).
///      For iBGP-learned routes, NEXT_HOP is preserved (the eBGP router's address — but this
///      should not occur due to split horizon).
///   3. LOCAL_PREF is already normalized on the route — no change needed here.
///   4. Strip LOCAL_PREF before sending to eBGP peers (handled in apply_ebgp_outbound_attrs
///      path — iBGP outbound must NOT strip LOCAL_PREF).
fn apply_ibgp_outbound_attrs(
    mut route: Route,
    local_address: Ipv4Addr,
) -> Route {
    // Rewrite NEXT_HOP to own address (next-hop-self)
    let mut nh_found = false;
    for attr in route.attributes.iter_mut() {
        if let PathAttribute::NextHop(ref mut nh) = attr {
            nh_found = true;
            *nh = local_address;
        }
    }
    if !nh_found {
        route.attributes.push(PathAttribute::NextHop(local_address));
    }
    route
}
```

### Pattern: LOCAL_PREF stripping for eBGP outbound

RFC 4271 §5.1.5 requires that LOCAL_PREF MUST NOT be sent to eBGP peers. The existing `apply_ebgp_outbound_attrs` does not currently strip it. This must be added in Phase 6 as a defensive measure (FRR tolerates it but OpenBGPD and BIRD may not):

```rust
// In apply_ebgp_outbound_attrs, add before returning:
route.attributes.retain(|a| !matches!(a, PathAttribute::LocalPref(_)));
```

### Recommended Project Structure (no changes)

The iBGP logic lives entirely in `src/rib/manager.rs` alongside the existing `apply_ebgp_outbound_attrs`. No new modules are needed.

### Anti-Patterns to Avoid

- **Conditional next-hop-self based on a config flag:** The CONTEXT.md decision is that next-hop-self is mandatory for iBGP. Do NOT add a `next_hop_self: bool` field to `PeerConfig` — just always apply it for iBGP peers. Phase 7 (route reflector) will refine if needed.
- **Modifying AS_PATH in the iBGP branch:** The iBGP path must not touch AS_PATH at all. The eBGP branch already handles prepend. The iBGP branch must explicitly avoid it.
- **Comparing `route.source` with `==` for the iBGP struct variant:** Use `matches!(route.source, RouteSource::Ibgp { .. })` to avoid needing to bind `remote_as`.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| LOCAL_PREF value for decision process | Custom accessor | `Route::local_pref()` already in `src/rib/types.rs` | Returns 100 for eBGP, uses attribute for iBGP — already correct |
| iBGP peer detection | Re-check remote_as | `peer_policy_config()` already returns `is_ebgp: false` for iBGP peers | `remote_as != local_as` check already in `peer_policy_config` |
| Local address resolution | Duplicate lookup | `local_address_for_peer()` already in `manager.rs` | Resolves `PeerConfig.local_address` with router_id fallback |

---

## Common Pitfalls

### Pitfall 1: iBGP Routes Not Installed in FIB (Blackholing)

**What goes wrong:** iBGP session shows Established, routes appear in Loc-RIB, but FIB shows nothing. Pings fail silently.

**Why it happens:** Without next-hop-self, iBGP-learned routes carry the eBGP peer's original NEXT_HOP (e.g., `10.0.0.1` which is only reachable from the eBGP link). The iBGP client router has no route to that next-hop, so `build_fib_snapshot` excludes it due to the `connected_prefixes` reachability check.

**How to avoid:** Apply next-hop-self unconditionally in `apply_ibgp_outbound_attrs`. After implementation, validate FIB installation by checking `build_fib_snapshot` returns routes with the local interface address as next-hop (which is within `connected_prefixes`).

**Warning signs:** FibCommand::Sync with empty snapshot despite routes in Loc-RIB; `tracing::warn!` about "next-hop not reachable via any connected prefix."

### Pitfall 2: LOCAL_PREF Present in eBGP Advertisement

**What goes wrong:** OpenRouter sends LOCAL_PREF in an UPDATE to an eBGP peer. FRR tolerates this but BIRD and OpenBGPD reject it. Future eBGP interop tests may fail.

**Why it happens:** After adding LOCAL_PREF normalization at inbound, Loc-RIB routes will carry LocalPref(100). `apply_ebgp_outbound_attrs` does not currently strip it.

**How to avoid:** Add `route.attributes.retain(|a| !matches!(a, PathAttribute::LocalPref(_)))` to `apply_ebgp_outbound_attrs`. This is a one-line fix, but it must be done alongside the LOCAL_PREF normalization.

**Warning signs:** FRR logs showing unexpected LOCAL_PREF attribute received from iBGP neighbor (FRR usually treats this as a soft error, not session reset).

### Pitfall 3: iBGP Split Horizon Not Applied — Route Readvertised to iBGP Peer

**What goes wrong:** A route learned from iBGP peer A is readvertised to iBGP peer B (without route reflector). This creates incorrect routing — the BGP loop prevention relies on AS_PATH, which is unchanged in iBGP, so iBGP split horizon is the only loop prevention mechanism in a non-RR topology.

**Why it happens:** The current `populate_adj_rib_out` iBGP branch does not check `route.source`. Without the split horizon filter, all Loc-RIB routes go to all peers.

**How to avoid:** Check `matches!(best_route.source, RouteSource::Ibgp { .. })` in the per-route loop and skip for iBGP peers.

**Warning signs:** An iBGP peer receiving routes with an AS_PATH that has not been modified by OpenRouter (iBGP doesn't prepend) but the route originated from another iBGP peer's advertisement.

### Pitfall 4: `PeerConfig.local_address` Not Set for iBGP Peer

**What goes wrong:** `local_address_for_peer()` falls back to `router_id` (192.168.0.1) instead of the interface address (10.0.0.10). The next-hop rewritten to 192.168.0.1 will not be reachable by the iBGP peer unless loopback routing is configured.

**How to avoid:** Set `local_address = "10.0.0.10"` in the iBGP peer config in `openrouter.toml`. This is the same pattern already used for eBGP peers (frr-1 uses `local_address = "10.0.0.2"`, frr-2 uses `local_address = "10.0.0.6"`).

### Pitfall 5: Containerlab Topology — iBGP Peer Uses Same AS but FRR Needs `neighbor ... update-source`

**What goes wrong:** FRR's iBGP neighbor statement by default expects the TCP connection to arrive from the neighbor's address. In the Containerlab topology, frr-3 at 10.0.0.9 will connect to OpenRouter at 10.0.0.10 — no loopback peering, so `update-source` is not needed. But if you try to use loopback addresses for the iBGP session (common in production), `ebgp-multihop` is irrelevant (same AS) but `update-source lo` IS required.

**How to avoid:** Use interface IP peering for Phase 6 (consistent with Phase 5 pattern: no loopback complexity). Frr-3 connects to OpenRouter at 10.0.0.10.

---

## Code Examples

### Verified Pattern: normalize_local_pref placement in handle_update

```rust
// Source: src/rib/manager.rs handle_update method — insertion point
// After apply_inbound policy, before adj_rib_in.insert:
let route = match policy::apply_inbound(&route, &peer_policy, &self.policy_db) {
    Some(r) => r,
    None => continue,
};
// NEW: normalize LOCAL_PREF before insertion
let route = normalize_local_pref(route);
self.adj_rib_in.insert(peer, *prefix, route);
```

### Verified Pattern: iBGP split horizon in populate_adj_rib_out

```rust
// Source: src/rib/manager.rs populate_adj_rib_out — per-route loop
for (_prefix, best_route) in self.loc_rib.all_routes() {
    // iBGP split horizon: do not readvertise iBGP-learned routes to iBGP peers
    if !peer_policy.is_ebgp && matches!(best_route.source, RouteSource::Ibgp { .. }) {
        continue;
    }
    if let Some(out_route) = policy::apply_outbound(best_route, &peer_policy, &self.policy_db) {
        let out_route = if peer_policy.is_ebgp {
            let local_address = self.local_address_for_peer(peer_addr);
            apply_ebgp_outbound_attrs(out_route, self.config.local_as, local_address)
        } else {
            // NEW: iBGP outbound — next-hop-self, no AS_PATH modification
            let local_address = self.local_address_for_peer(peer_addr);
            apply_ibgp_outbound_attrs(out_route, local_address)
        };
        peer_routes.push(out_route);
    }
}
```

### Verified Pattern: FRR iBGP config for frr-3

```
! frr-3: AS 65000 (same AS as openrouter), 10.0.0.9
! openrouter: AS 65000, 10.0.0.10
router bgp 65000
  bgp router-id 192.168.0.13
  neighbor 10.0.0.10 remote-as 65000
  neighbor 10.0.0.10 timers 10 30
  neighbor 10.0.0.10 timers connect 5
  !
  address-family ipv4 unicast
    network 10.102.0.0/24
    neighbor 10.0.0.10 route-map PERMIT-ALL in
    neighbor 10.0.0.10 route-map PERMIT-ALL out
  exit-address-family
```

No `no bgp ebgp-requires-policy` needed — that is an eBGP restriction. iBGP sessions are not subject to RFC 8212 enforcement.

### Verified Pattern: openrouter.toml iBGP peer entry

```toml
[[peers]]
address = "10.0.0.9"
remote_as = 65000          # same AS → iBGP
hold_time = 90
local_address = "10.0.0.10"  # required for next-hop-self to work correctly
# No inbound_route_map / outbound_route_map needed (iBGP pass-through)
```

### Verified Pattern: Containerlab topology extension (Phase 6 topology)

```yaml
# Extend labs/topology.clab.yml from Phase 5:
nodes:
  frr-3:
    kind: linux
    image: frrouting/frr:v9.1.0
    binds:
      - ./frr-3/frr.conf:/etc/frr/frr.conf:ro
      - ./frr-3/daemons:/etc/frr/daemons:ro

links:
  - endpoints: ["openrouter:eth3", "frr-3:eth1"]   # 10.0.0.8/30 link
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| iBGP full mesh required | Route reflectors (RFC 4456) eliminate full mesh | RFC 4456 (1996, updated 2006) | Phase 7 adds RR; Phase 6 implements iBGP without full mesh by relying on split horizon |
| next-hop-self as optional config knob | next-hop-self as mandatory iBGP feature | Project decision | Avoids silent FIB blackholing (Pitfall 4 from PITFALLS.md) |

**Current code state summary:**

| Behavior | Already Implemented | Missing |
|----------|--------------------|---------|
| iBGP peer detection (`remote_as == local_as`) | Yes — `session.rs:147`, `RouteSource::Ibgp` | — |
| iBGP inbound policy pass-through | Yes — `policy.rs` RFC 8212 exempts iBGP | — |
| LOCAL_PREF in decision process | Yes — `Route::local_pref()` in `types.rs` | LOCAL_PREF=100 not written to route attributes on eBGP inbound |
| No AS_PATH prepend for iBGP outbound | Yes — iBGP `else` branch skips `apply_ebgp_outbound_attrs` | Needs explicit `apply_ibgp_outbound_attrs` |
| Next-hop-self | No | Write NEXT_HOP rewrite in `apply_ibgp_outbound_attrs` |
| iBGP split horizon | No | Check `route.source` in `populate_adj_rib_out` |
| LOCAL_PREF attribute set on eBGP-learned routes | No | `normalize_local_pref` function + call in `handle_update` |
| LOCAL_PREF stripped from eBGP outbound | No | Add `retain` in `apply_ebgp_outbound_attrs` |

---

## Open Questions

1. **`next_hop_self` config field vs always-on**
   - What we know: CONTEXT.md says "next-hop-self: when advertising eBGP-learned routes to iBGP peers"
   - What's unclear: Should next-hop-self be unconditional (all iBGP outbound routes) or conditional on route source being eBGP?
   - Recommendation: Apply unconditionally to all iBGP outbound routes. After split horizon, the only routes in iBGP Adj-RIB-Out should be eBGP-originated anyway. Simplifies the code.

2. **LOCAL_PREF strip timing for eBGP outbound**
   - What we know: RFC 4271 §5.1.5 says LOCAL_PREF MUST NOT be sent to eBGP peers
   - What's unclear: The current `apply_ebgp_outbound_attrs` doesn't strip it; adding `retain` modifies the existing function
   - Recommendation: Add the strip to `apply_ebgp_outbound_attrs` in Phase 6 alongside the normalization. The existing tests for `apply_ebgp_outbound_attrs` don't test for LOCAL_PREF absence, so new tests must cover this.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test + `#[test]` / `#[tokio::test]` |
| Config file | No config file — `cargo test --lib` |
| Quick run command | `~/.cargo/bin/cargo test --lib 2>&1 \| tail -5` |
| Full suite command | `~/.cargo/bin/cargo test --lib` |

**Current baseline:** 188 tests passing (0 failing).

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| IBG-01 | iBGP session established (remote_as == local_as) | unit | `cargo test --lib rib::manager::tests::handle_update_ibgp_no_policy_passes_through` | Already passing |
| IBG-02 | No AS_PATH prepend for iBGP outbound | unit | `cargo test --lib rib::manager::tests::ibgp_outbound_no_as_path_modification` | Wave 0 |
| IBG-02 | `apply_ibgp_outbound_attrs` does not touch AS_PATH | unit | `cargo test --lib rib::manager::tests::apply_ibgp_outbound_attrs_preserves_as_path` | Wave 0 |
| IBG-03 | next-hop-self rewrites NEXT_HOP for iBGP outbound | unit | `cargo test --lib rib::manager::tests::apply_ibgp_outbound_attrs_rewrites_next_hop` | Wave 0 |
| IBG-03 | iBGP routes installed in FIB with reachable next-hop | unit | `cargo test --lib rib::manager::tests::ibgp_route_fib_snapshot_uses_local_address` | Wave 0 |
| IBG-04 | eBGP-learned routes get LOCAL_PREF=100 in attributes | unit | `cargo test --lib rib::manager::tests::normalize_local_pref_ebgp_adds_100` | Wave 0 |
| IBG-04 | iBGP-learned routes propagate existing LOCAL_PREF | unit | `cargo test --lib rib::manager::tests::normalize_local_pref_ibgp_preserves_value` | Wave 0 |
| IBG-04 | LOCAL_PREF present in iBGP outbound UPDATE | unit | `cargo test --lib rib::manager::tests::ibgp_outbound_includes_local_pref` | Wave 0 |
| IBG-04 | LOCAL_PREF absent from eBGP outbound UPDATE | unit | `cargo test --lib rib::manager::tests::ebgp_outbound_strips_local_pref` | Wave 0 |
| IBG-01 | iBGP split horizon: iBGP-learned not readvertised to iBGP peers | unit | `cargo test --lib rib::manager::tests::ibgp_split_horizon_not_readvertised` | Wave 0 |
| IBG-01 | iBGP-learned routes ARE readvertised to eBGP peers | unit | `cargo test --lib rib::manager::tests::ibgp_learned_readvertised_to_ebgp_peer` | Wave 0 |

### Sampling Rate
- **Per task commit:** `~/.cargo/bin/cargo test --lib 2>&1 | tail -5`
- **Per wave merge:** `~/.cargo/bin/cargo test --lib`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
All new tests (marked "Wave 0") are new test functions within the existing `#[cfg(test)]` block in `src/rib/manager.rs`. No new test files, no new framework install, no new config files needed.

- [ ] `apply_ibgp_outbound_attrs_preserves_as_path` — IBG-02
- [ ] `apply_ibgp_outbound_attrs_rewrites_next_hop` — IBG-03
- [ ] `apply_ibgp_outbound_attrs_adds_next_hop_when_absent` — IBG-03
- [ ] `normalize_local_pref_ebgp_adds_100` — IBG-04
- [ ] `normalize_local_pref_ebgp_removes_existing_local_pref` — IBG-04
- [ ] `normalize_local_pref_ibgp_preserves_value` — IBG-04
- [ ] `normalize_local_pref_ibgp_default_100_when_absent` — IBG-04
- [ ] `ibgp_outbound_includes_local_pref` — IBG-04 (via `populate_adj_rib_out`)
- [ ] `ebgp_outbound_strips_local_pref` — IBG-04 (via `apply_ebgp_outbound_attrs`)
- [ ] `ibgp_split_horizon_not_readvertised` — IBG-01 split horizon
- [ ] `ibgp_learned_readvertised_to_ebgp_peer` — IBG-01 (positive case)
- [ ] `ibgp_route_fib_snapshot_uses_local_address` — IBG-03 FIB end-to-end
- [ ] `ibgp_outbound_no_as_path_modification` — IBG-02 end-to-end via `populate_adj_rib_out`

---

## Sources

### Primary (HIGH confidence)
- RFC 4271 §5.1.5 — LOCAL_PREF attribute: MUST only be used within an AS, MUST NOT be sent to eBGP peers: https://www.rfc-editor.org/rfc/rfc4271#section-5.1.5
- RFC 4271 §9.1.3 — Phase 3: Route Dissemination, iBGP split horizon rule: https://www.rfc-editor.org/rfc/rfc4271#section-9.1.3
- RFC 4271 §9.2 — Update-Send Process, including next-hop handling: https://www.rfc-editor.org/rfc/rfc4271#section-9.2
- `src/rib/manager.rs` — `apply_ebgp_outbound_attrs`, `populate_adj_rib_out`, `local_address_for_peer` — direct code inspection
- `src/rib/types.rs` — `RouteSource::Ibgp`, `Route::local_pref()`, `Route::next_hop()` — direct code inspection
- `src/bgp/attributes.rs` — `PathAttribute::LocalPref`, `PathAttribute::NextHop` — direct code inspection
- `src/config/types.rs` — `PeerConfig.local_address`, `RouterConfig` — direct code inspection
- `labs/topology-plan.md` — frr-3 IP/AS assignments for Phase 6 (10.0.0.8/30, AS 65000, customer 10.102.0.0/24)

### Secondary (MEDIUM confidence)
- FRR BGP documentation — iBGP peering, next-hop-self, LOCAL_PREF defaults: https://docs.frrouting.org/en/latest/bgp.html
- Project PITFALLS.md Pitfall 4 — iBGP next-hop not resolved, next-hop-self mandatory

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies; pure attribute manipulation in existing types
- Architecture: HIGH — all four behaviors map to specific existing functions in `manager.rs`; code paths fully traced
- Pitfalls: HIGH — verified against existing codebase (FIB snapshot reachability check, `local_address_for_peer` fallback behavior)

**Research date:** 2026-03-19
**Valid until:** 2026-06-19 (stable RFC domain; code patterns stable until Route Reflector phase changes Adj-RIB-Out logic)
