# Phase 3: Policy Engine - Research

**Researched:** 2026-03-19
**Domain:** BGP policy engine — prefix lists, route maps, RFC 8212 enforcement
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints from research:
- Policy engine as pure functions: no state, independently unit-testable
- Called by RIB manager — apply_inbound before Adj-RIB-In → Loc-RIB, apply_outbound before Loc-RIB → Adj-RIB-Out
- Route maps: ordered numbered entries, each with match clauses + set actions, default deny at end
- Match conditions: prefix-list, community, AS path (basic string match, not regex in v1)
- Set actions: local-pref, community (add/remove/replace), next-hop, MED
- Prefix lists: match on IP prefix with ge/le prefix-length range operators
- RFC 8212: eBGP peers MUST have explicit inbound AND outbound policy or all routes rejected
- Remove `no bgp ebgp-requires-policy` from FRR lab config after this phase

### Claude's Discretion
All implementation choices not listed above.

### Deferred Ideas (OUT OF SCOPE)
- AS path regex matching — v1.x (basic string match sufficient for v1)
- Extended communities — v2
- Large communities (RFC 8092) — v1.x
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| POL-01 | Router supports prefix list filtering (inbound and outbound) | Prefix list data model with ge/le operators documented in Architecture Patterns section |
| POL-02 | Router supports route maps with match/set clauses | Route map evaluation algorithm and data model documented in Architecture Patterns section |
| POL-03 | Router enforces RFC 8212 (no implicit eBGP route acceptance without policy) | RFC 8212 logic documented in Don't Hand-Roll and Architecture Patterns sections |
| POL-04 | Route maps can match on prefix-list, community, AS path | MatchClause enum variants documented with code examples |
| POL-05 | Route maps can set local-pref, community, next-hop, MED | SetAction enum variants documented with code examples |
</phase_requirements>

---

## Summary

Phase 3 builds the policy engine as a self-contained `policy/` module with two public pure functions: `apply_inbound(route, config) -> Option<Route>` and `apply_outbound(route, config) -> Option<Route>`. These are called by `RibManager::handle_update` and the outbound path respectively. The phase also extends `RouterConfig` and `PeerConfig` in `src/config/types.rs` with prefix list and route map definitions, and adds inbound/outbound policy references to each peer.

The core policy semantics are standard BGP: prefix lists match routes by IP prefix with optional ge/le length constraints; route maps evaluate ordered numbered entries (lowest number first), each with zero or more match clauses and zero or more set actions; an entry with all match clauses satisfied executes its set actions and either permits or denies the route; if no entry matches, the default is deny. RFC 8212 enforcement is a thin check: if a route is eBGP-sourced and the peer has no configured inbound (or outbound) policy, return `None` to reject the route.

The phase is almost entirely unit-testable in isolation — no Tokio runtime, no network. The only integration work is wiring the two function calls into the existing `RibManager` and updating the FRR lab config to remove the `no bgp ebgp-requires-policy` workaround.

**Primary recommendation:** Implement `policy/` as two files (`prefix_list.rs` + `route_map.rs`) with a thin `mod.rs` that exposes `apply_inbound`/`apply_outbound`. Add config extensions in a Wave 0 task. Wire into `RibManager` as the final task.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `ipnetwork` | 0.20 (already in Cargo.toml) | `Ipv4Network` type for prefix matching, contains/supernet logic | Already used throughout RIB; `Ipv4Network::contains()` handles prefix membership |

### No new dependencies required
The policy engine is pure Rust — prefix matching uses `ipnetwork` (already present), community and AS path matching operate on existing `PathAttribute` types (already present), and all set actions mutate `Vec<PathAttribute>` (already present). No new crates are needed.

**Installation:**
```bash
# No new dependencies — all required types are in existing Cargo.toml
```

---

## Architecture Patterns

### Recommended Module Structure

```
src/
├── policy/
│   ├── mod.rs          # pub apply_inbound, pub apply_outbound
│   ├── prefix_list.rs  # PrefixListEntry, prefix_list_match()
│   └── route_map.rs    # RouteMapEntry, MatchClause, SetAction, evaluate_route_map()
├── config/
│   └── types.rs        # Extended with PrefixList, RouteMap, PeerConfig policy refs
├── rib/
│   └── manager.rs      # Call apply_inbound/apply_outbound at the two integration points
```

### Pattern 1: Prefix List Data Model

**What:** A prefix list is a named, ordered list of entries. Each entry specifies a permit/deny action, a base network, and optional ge/le (greater-than-or-equal / less-than-or-equal) prefix-length constraints. The entry matches a route prefix if: (a) the route prefix is contained within (or equal to) the entry's base network, AND (b) the route prefix length satisfies the ge/le range.

**When to use:** Used as a match condition in route maps, or standalone as a simple inbound/outbound filter.

**Semantics of ge/le:**
- `ge N` means: route prefix-length >= N
- `le N` means: route prefix-length <= N
- If both present: route prefix-length must be in `[ge, le]`
- If neither present: route prefix-length must equal the entry's prefix-length exactly
- The route prefix must also be a subnet of the entry's base network

**Example: FRR-style prefix list:**
```
ip prefix-list MY-LIST seq 10 permit 10.0.0.0/8 ge 16 le 24
ip prefix-list MY-LIST seq 20 deny any
```
Matches any prefix that is a subnet of 10.0.0.0/8 with prefix-length in [16, 24].

```rust
// src/policy/prefix_list.rs

#[derive(Debug, Clone, Deserialize)]
pub struct PrefixListEntry {
    pub seq: u32,
    pub action: PolicyAction,   // Permit | Deny
    pub prefix: Ipv4Network,    // base network (e.g., 10.0.0.0/8)
    pub ge: Option<u8>,         // minimum prefix length (inclusive)
    pub le: Option<u8>,         // maximum prefix length (inclusive)
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub enum PolicyAction { Permit, Deny }

/// Returns true if `candidate` matches this prefix list entry.
pub fn entry_matches(entry: &PrefixListEntry, candidate: &Ipv4Network) -> bool {
    // 1. candidate must be a subnet of entry.prefix
    if !entry.prefix.contains(candidate.network()) {
        return false;
    }
    let plen = candidate.prefix();
    // 2. check ge/le range
    match (entry.ge, entry.le) {
        (None, None)         => plen == entry.prefix.prefix(),
        (Some(ge), None)     => plen >= ge,
        (None, Some(le))     => plen <= le,
        (Some(ge), Some(le)) => plen >= ge && plen <= le,
    }
}

/// Evaluate an ordered list of entries against a prefix.
/// Returns Some(Permit), Some(Deny), or None (implicit deny — no match).
pub fn evaluate_prefix_list(entries: &[PrefixListEntry], prefix: &Ipv4Network) -> Option<PolicyAction> {
    let mut sorted: Vec<&PrefixListEntry> = entries.iter().collect();
    sorted.sort_by_key(|e| e.seq);
    for entry in sorted {
        if entry_matches(entry, prefix) {
            return Some(entry.action.clone());
        }
    }
    None  // implicit deny at end
}
```

### Pattern 2: Route Map Data Model

**What:** A route map is a named, ordered list of entries. Each entry has a sequence number, a permit/deny action, zero or more match clauses, and zero or more set actions. Evaluation proceeds in sequence-number order. The first entry where all match clauses are satisfied is the "hit." If the entry's action is Permit, set actions are applied and the route is allowed; if Deny, the route is dropped. If no entry matches, the route is dropped (implicit deny).

**Match clauses (v1):**
- Match by prefix-list name (evaluates against the named prefix list)
- Match by community value (route must carry the specified community)
- Match by AS path string (basic substring match against the serialized AS path — not regex in v1)

**Set actions (v1):**
- Set LOCAL_PREF to a value
- Set/add/remove/replace community values
- Set NEXT_HOP to an address
- Set MED to a value

```rust
// src/policy/route_map.rs

#[derive(Debug, Clone, Deserialize)]
pub enum MatchClause {
    PrefixList(String),         // name of the prefix list to match against
    Community(u32),             // route must carry this community value
    AsPathContains(String),     // AS path contains this string (basic, non-regex)
}

#[derive(Debug, Clone, Deserialize)]
pub enum SetAction {
    LocalPref(u32),
    NextHop(Ipv4Addr),
    Med(u32),
    CommunityAdd(Vec<u32>),
    CommunityRemove(Vec<u32>),
    CommunityReplace(Vec<u32>),
}

#[derive(Debug, Clone, Deserialize)]
pub struct RouteMapEntry {
    pub seq: u32,
    pub action: PolicyAction,       // Permit | Deny
    pub match_clauses: Vec<MatchClause>,
    pub set_actions: Vec<SetAction>,
}
```

**Route map evaluation algorithm:**
1. Sort entries by `seq` ascending
2. For each entry: evaluate all match clauses — all must pass (logical AND)
3. On first matching entry:
   - If action is Deny → return None (route rejected)
   - If action is Permit → apply all set actions to a clone of the route, return Some(modified_route)
4. If no entry matched → return None (implicit deny)

```rust
// Conceptual signature in src/policy/route_map.rs
pub fn evaluate_route_map(
    map: &[RouteMapEntry],
    prefix_lists: &HashMap<String, Vec<PrefixListEntry>>,
    route: &Route,
) -> Option<Route>
```

### Pattern 3: RFC 8212 Enforcement

**What:** RFC 8212 mandates that eBGP routes are silently rejected if the peer has no explicit inbound policy configured. Similarly, outbound routes to an eBGP peer are blocked if no outbound policy is configured. This is the default behavior in FRR.

**Implementation:** In `apply_inbound`, check whether the route is from an eBGP peer AND the peer has no configured inbound route-map name. If so, return `None`. Same check in `apply_outbound` for outbound direction.

```rust
// src/policy/mod.rs

pub fn apply_inbound(route: &Route, peer_policy: &PeerPolicyConfig, policy_db: &PolicyDb) -> Option<Route> {
    // RFC 8212: eBGP routes require explicit inbound policy
    if route.source.is_ebgp() && peer_policy.inbound_route_map.is_none() {
        return None;
    }
    // Evaluate inbound route map if present
    match &peer_policy.inbound_route_map {
        None => Some(route.clone()),  // iBGP with no policy → pass through
        Some(map_name) => {
            let map = policy_db.route_maps.get(map_name)?;
            evaluate_route_map(map, &policy_db.prefix_lists, route)
        }
    }
}

pub fn apply_outbound(route: &Route, peer_policy: &PeerPolicyConfig, is_ebgp: bool, policy_db: &PolicyDb) -> Option<Route> {
    // RFC 8212: eBGP outbound requires explicit policy
    if is_ebgp && peer_policy.outbound_route_map.is_none() {
        return None;
    }
    match &peer_policy.outbound_route_map {
        None => Some(route.clone()),
        Some(map_name) => {
            let map = policy_db.route_maps.get(map_name)?;
            evaluate_route_map(map, &policy_db.prefix_lists, route)
        }
    }
}
```

### Pattern 4: Config Extension

**What:** Extend existing `RouterConfig` and `PeerConfig` in `src/config/types.rs` with policy definitions. Add a `PolicyDb` helper struct that the RibManager can hold for fast lookup.

```rust
// Extension to src/config/types.rs

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PrefixList {
    pub name: String,
    pub entries: Vec<PrefixListEntry>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RouteMap {
    pub name: String,
    pub entries: Vec<RouteMapEntry>,
}

// Add to RouterConfig:
pub prefix_lists: Vec<PrefixList>,
pub route_maps: Vec<RouteMap>,

// Add to PeerConfig:
pub inbound_route_map: Option<String>,   // name of route map
pub outbound_route_map: Option<String>,  // name of route map
```

**PolicyDb** (a helper type in `policy/mod.rs` for O(1) lookup):
```rust
pub struct PolicyDb {
    pub prefix_lists: HashMap<String, Vec<PrefixListEntry>>,
    pub route_maps: HashMap<String, Vec<RouteMapEntry>>,
}

impl PolicyDb {
    pub fn from_config(config: &RouterConfig) -> Self { ... }
}
```

### Pattern 5: RibManager Integration Points

**What:** Two call sites in the existing `RibManager::handle_update` and the outbound UPDATE path.

**Inbound integration (in `handle_update`):**
```rust
// After building the Route from the parsed update, before inserting into Adj-RIB-In:
let peer_policy = self.config.peer_policy(peer);
let route = match policy::apply_inbound(&route, &peer_policy, &self.policy_db) {
    Some(r) => r,
    None => continue,  // route rejected by policy or RFC 8212
};
self.adj_rib_in.insert(peer, *prefix, route);
```

**Outbound integration:**
The outbound path currently has no formal Apply-to-Adj-RIB-Out step in Phase 2 (the `AdjRibOut` exists but populating it from Loc-RIB is not yet wired). This phase adds that step:
```rust
// When deciding what to send to a peer (populating Adj-RIB-Out):
for (prefix, best_route) in self.loc_rib.all_routes() {
    let is_ebgp = peer_is_ebgp(peer, &self.config);
    if let Some(out_route) = policy::apply_outbound(&best_route, &peer_policy, is_ebgp, &self.policy_db) {
        self.adj_rib_out.insert(peer, prefix, out_route);
    }
}
```

Note: The current `handle_update` in `manager.rs` does not pass `RouterConfig` to the manager. The `RibManager` struct will need a `config: RouterConfig` and `policy_db: PolicyDb` field, or the config can be passed per-call. Adding it as a struct field is cleaner and matches how the manager already tracks `peer_senders`.

### Anti-Patterns to Avoid

- **Mutable policy state in the engine:** Policy is pure. No caches, no state inside the `apply_inbound`/`apply_outbound` functions. If `PolicyDb` is needed for fast lookups, build it from config at startup, not inside the per-route functions.
- **Applying set actions in-place on the original Route:** Always clone before mutating. The original Route in Adj-RIB-In is the unmodified received route (for soft reconfiguration replay in Phase 8). Apply set actions to a clone.
- **Silently passing through eBGP routes when policy is missing:** RFC 8212 violation. Must return None if eBGP and no policy configured.
- **Using HashMap for route map entry ordering:** Route map entries are ordered by seq number. Always sort by seq before evaluation; don't rely on insertion order.
- **String-based community matching with raw integer display:** Communities are `u32` values. The standard notation `AA:BB` is cosmetic. Store and compare as `u32`. The `PathAttribute::Community(Vec<u32>)` type already uses `u32`.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IP prefix containment check | Custom bitwise comparison | `Ipv4Network::contains(addr)` from `ipnetwork` | Already in Cargo.toml; handles all edge cases including host routes |
| Prefix length range check | Separate CIDR tree | Simple `u8` comparison on `Ipv4Network::prefix()` | The ge/le range is just two integer comparisons |
| Community value parsing | Custom `AA:BB` parser | Parse at config load time into `u32` via `(hi as u32) << 16 | lo as u32` | Store and compare as u32 throughout; only display format needs cosmetic conversion |
| Route attribute mutation | Mutating `Vec<PathAttribute>` in-place with complex indexing | Clone `Vec<PathAttribute>`, then iterate and replace/add/remove | Clean, testable, no borrow checker fights |

**Key insight:** The policy engine data model is simple enough that the correctness challenge is semantic (RFC compliance) not mechanical (algorithms or data structures). The risk is in edge cases: ge/le semantics when neither is present, implicit deny at route map end, RFC 8212 applying only to eBGP (not iBGP), and set action ordering (all actions in an entry apply, not first-match).

---

## Common Pitfalls

### Pitfall 1: ge/le Semantics When Neither Is Present
**What goes wrong:** When a prefix list entry has neither `ge` nor `le`, it should match only prefixes with the exact same prefix length as the entry's base network — not any subnet. A common mistake is treating "no ge/le" as "match any subnet of this network."
**Why it happens:** The ge/le constraint is added on top of the base network containment check. Without ge/le it is easy to conclude "if it's contained in the base, it matches."
**How to avoid:** Explicit branch: if neither ge nor le is present, require `candidate.prefix() == entry.prefix.prefix()`.
**Warning signs:** Unit test matching `10.1.0.0/24` against `ip prefix-list permit 10.0.0.0/8` passing when it should fail.

### Pitfall 2: Route Map Implicit Deny Applied to iBGP Routes
**What goes wrong:** If an iBGP peer has no route map configured, the route should pass through (implicit permit for iBGP). But if RFC 8212 logic is incorrectly applied to iBGP peers, iBGP routes get rejected.
**Why it happens:** RFC 8212 applies only to eBGP. The guard condition in `apply_inbound` must check `route.source.is_ebgp()` before applying the "no policy → reject" rule.
**How to avoid:** Separate the RFC 8212 check (eBGP-only) from the route map evaluation (applies when a route map is configured for any peer type).
**Warning signs:** iBGP routes disappearing from Loc-RIB after Phase 3 is integrated.

### Pitfall 3: Set Actions Mutate the Wrong Object
**What goes wrong:** Set actions are applied to the Route that ends up in Adj-RIB-Out (or passed to the decision process for inbound routes). If set actions are applied to the Route stored in Adj-RIB-In, the unmodified received route is lost, breaking soft reconfiguration replay in Phase 8.
**Why it happens:** It is tempting to apply set actions in-place to avoid a clone.
**How to avoid:** The pattern is `let modified = apply_inbound(&original, ...)?;` where `apply_inbound` returns an `Option<Route>` (cloned and modified). The original stays in Adj-RIB-In.
**Warning signs:** `apply_inbound` taking `&mut Route` instead of `&Route`.

### Pitfall 4: Community Set Actions — Add vs. Replace Confusion
**What goes wrong:** "Set community X" in FRR's route map syntax replaces ALL existing communities. "Set community X additive" adds to existing communities. If CommunityReplace and CommunityAdd are conflated, tests will pass with routes that have no communities but fail with routes carrying existing communities.
**Why it happens:** The distinction is in the additive keyword, easy to miss in the config model.
**How to avoid:** Three distinct `SetAction` variants: `CommunityAdd`, `CommunityRemove`, `CommunityReplace`. Tests must cover the "route already has communities" case for all three.
**Warning signs:** No unit test for CommunityAdd with a route that already has community values.

### Pitfall 5: RibManager Does Not Hold Config Reference
**What goes wrong:** The current `RibManager` struct (Phase 2) has no `config` field. Policy evaluation requires looking up the peer's route map name (from `PeerConfig`) and resolving route map entries (from `RouterConfig`). Adding this lookup at call time requires passing config through multiple layers.
**Why it happens:** Phase 2 had no need for config beyond what PeerInfo carries.
**How to avoid:** Add `config: RouterConfig` and `policy_db: PolicyDb` fields to `RibManager` at construction time. The `PolicyDb` is derived from config at startup. When config changes (Phase 8), rebuild `PolicyDb` and replace the field.
**Warning signs:** `handle_update` having a long parameter list to thread config through.

### Pitfall 6: Outbound Policy Not Wired (Loc-RIB → Adj-RIB-Out Population)
**What goes wrong:** Phase 2 left Adj-RIB-Out population incomplete (the `pack_updates` function exists but Adj-RIB-Out is not systematically filled from Loc-RIB). RFC 8212 outbound enforcement requires a defined outbound pipeline. If this isn't wired, eBGP outbound rejection is untestable.
**Why it happens:** Phase 2 focused on the inbound pipeline. Outbound packing was implemented but not plumbed into the manager's decision cycle.
**How to avoid:** Phase 3 must complete the Loc-RIB → apply_outbound → Adj-RIB-Out pipeline as part of its integration task.
**Warning signs:** `adj_rib_out` fields in `RibManager` never written by the new policy code.

---

## Code Examples

### Prefix List Evaluation
```rust
// Source: derived from RFC 1997 + FRR prefix-list semantics
// Matches: 10.1.0.0/24, 10.2.0.0/24 (subnets of 10.0.0.0/8 with len in [16,24])
// Does NOT match: 10.0.0.0/8 (len 8 < ge 16), 10.0.0.1/32 (len 32 > le 24)
fn entry_matches(entry: &PrefixListEntry, candidate: &Ipv4Network) -> bool {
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

### Route Map Entry Evaluation
```rust
// Source: standard BGP route map semantics (FRR, BIRD, Cisco IOS all agree)
fn evaluate_entry(
    entry: &RouteMapEntry,
    prefix_lists: &HashMap<String, Vec<PrefixListEntry>>,
    route: &Route,
) -> Option<bool> {  // Some(true) = matched, Some(false) = no match, None = error
    for clause in &entry.match_clauses {
        let matched = match clause {
            MatchClause::PrefixList(name) => {
                let entries = prefix_lists.get(name)?;
                evaluate_prefix_list(entries, &route.prefix) == Some(PolicyAction::Permit)
            }
            MatchClause::Community(val) => {
                route.attributes.iter().any(|attr| {
                    matches!(attr, PathAttribute::Community(cvs) if cvs.contains(val))
                })
            }
            MatchClause::AsPathContains(s) => {
                // Basic substring match on the AS path's string representation
                route.as_path().map(|p| format!("{:?}", p).contains(s.as_str())).unwrap_or(false)
            }
        };
        if !matched { return Some(false); }
    }
    Some(true)
}
```

### Community Set Actions
```rust
// Source: FRR route map "set community" semantics
fn apply_community_action(attrs: &mut Vec<PathAttribute>, action: &SetAction) {
    match action {
        SetAction::CommunityReplace(vals) => {
            attrs.retain(|a| !matches!(a, PathAttribute::Community(_)));
            attrs.push(PathAttribute::Community(vals.clone()));
        }
        SetAction::CommunityAdd(vals) => {
            if let Some(PathAttribute::Community(existing)) = attrs.iter_mut()
                .find(|a| matches!(a, PathAttribute::Community(_)))
            {
                for v in vals { if !existing.contains(v) { existing.push(*v); } }
            } else {
                attrs.push(PathAttribute::Community(vals.clone()));
            }
        }
        SetAction::CommunityRemove(vals) => {
            if let Some(PathAttribute::Community(existing)) = attrs.iter_mut()
                .find(|a| matches!(a, PathAttribute::Community(_)))
            {
                existing.retain(|v| !vals.contains(v));
            }
        }
        _ => {}
    }
}
```

### RibManager Config Integration
```rust
// Extension to RibManager::new()
pub struct RibManager {
    adj_rib_in: AdjRibIn,
    loc_rib: LocRib,
    adj_rib_out: AdjRibOut,
    rx: mpsc::Receiver<RibCommand>,
    peer_senders: HashMap<SocketAddr, mpsc::Sender<crate::session::PeerCommand>>,
    config: RouterConfig,       // NEW: needed for policy evaluation
    policy_db: PolicyDb,        // NEW: indexed policy structures
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Implicit eBGP route acceptance | Explicit policy required (RFC 8212) | 2017 (RFC 8212) | FRR enforces by default; implementation must comply |
| Route maps as sequential if/then chains | Ordered numbered entries, first-match, default-deny | Established standard since IOS 10.x | Defines the evaluation algorithm exactly |
| AS path regex in v1 | Basic string match in v1, regex deferred | Project decision | Reduces scope; basic match covers most real use cases |

**Current standard (relevant to this phase):**
- FRR route map syntax is the de facto reference implementation for open-source BGP policy
- BIRD uses "filters" (a small programming language) — more powerful but incompatible syntax; not relevant here
- GoBGP uses import/export policies with similar route map semantics

---

## Open Questions

1. **Outbound Adj-RIB-Out population trigger**
   - What we know: The `AdjRibOut` struct exists; `pack_updates` is implemented. But there is no code in `RibManager` that systematically repopulates Adj-RIB-Out when Loc-RIB changes.
   - What's unclear: Should Adj-RIB-Out be repopulated on every Loc-RIB change (expensive, correct), or batched (complex)? For Phase 3 at lab scale, per-change is acceptable.
   - Recommendation: Repopulate the target peer's Adj-RIB-Out after every Loc-RIB update, in the same `handle_update` call. Optimization deferred.

2. **Where does the policy_db live relative to RibManager?**
   - What we know: `RibManager` is a Tokio actor that owns RIB state. Adding `config` and `policy_db` as struct fields is straightforward.
   - What's unclear: When config changes (Phase 8 NETCONF), how does `policy_db` get rebuilt? A `RibCommand::ConfigUpdated` variant (or simply rebuilding at startup) covers v1.
   - Recommendation: Add as struct fields for now. Phase 8 will add a `RibCommand::ConfigUpdated` variant.

3. **AS path matching: string representation**
   - What we know: `AsPath` is `Vec<AsPathSegment>`. For basic substring match, converting to a space-delimited string of ASNs is the simplest approach.
   - What's unclear: The exact string format is not standardized across implementations.
   - Recommendation: For v1, serialize AS_SEQUENCE as space-separated ASNs, ignore AS_SET for matching purposes, and document this limitation. Regex + proper serialization is a v1.x enhancement.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in test (`cargo test`) |
| Config file | none — standard Rust test attributes |
| Quick run command | `cargo test --lib policy` |
| Full suite command | `cargo test --lib` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| POL-01 | Prefix list permits/denies based on ge/le range | unit | `cargo test --lib policy::prefix_list` | Wave 0 |
| POL-01 | Prefix list with no ge/le matches exact prefix length only | unit | `cargo test --lib policy::prefix_list` | Wave 0 |
| POL-01 | Prefix list evaluated inbound and outbound | unit | `cargo test --lib policy` | Wave 0 |
| POL-02 | Route map: first match wins, sets applied | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-02 | Route map: default deny when no entry matches | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-02 | Route map: deny entry drops route | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-03 | RFC 8212: eBGP route rejected without inbound policy | unit | `cargo test --lib policy` | Wave 0 |
| POL-03 | RFC 8212: iBGP route passes through without policy | unit | `cargo test --lib policy` | Wave 0 |
| POL-03 | RFC 8212: eBGP outbound rejected without outbound policy | unit | `cargo test --lib policy` | Wave 0 |
| POL-04 | Match by prefix-list | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-04 | Match by community value | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-04 | Match by AS path substring | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-05 | Set LOCAL_PREF | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-05 | Set NEXT_HOP | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-05 | Set MED | unit | `cargo test --lib policy::route_map` | Wave 0 |
| POL-05 | Set community (add/remove/replace) | unit | `cargo test --lib policy::route_map` | Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib policy`
- **Per wave merge:** `cargo test --lib`
- **Phase gate:** Full suite green before phase complete

### Wave 0 Gaps
- [ ] `src/policy/mod.rs` — module entry point, apply_inbound/apply_outbound
- [ ] `src/policy/prefix_list.rs` — PrefixListEntry, entry_matches, evaluate_prefix_list
- [ ] `src/policy/route_map.rs` — MatchClause, SetAction, RouteMapEntry, evaluate_route_map
- [ ] `src/lib.rs` — add `pub mod policy;`
- [ ] Config type extensions in `src/config/types.rs` — PrefixList, RouteMap, PeerConfig policy fields
- [ ] `RibManager` struct extension — config and policy_db fields

*(No new test infrastructure needed — existing `cargo test --lib` covers all of the above.)*

---

## Sources

### Primary (HIGH confidence)
- RFC 4271 §9 — Route processing, RIB pipeline (outbound path): https://www.rfc-editor.org/rfc/rfc4271
- RFC 8212 — Default External BGP Route Propagation Behavior Without Policies: https://datatracker.ietf.org/doc/html/rfc8212
- RFC 1997 — BGP Communities Attribute: https://www.rfc-editor.org/rfc/rfc1997
- FRR BGP documentation (prefix-list, route-map command reference): https://docs.frrouting.org/en/latest/bgp.html#route-map
- Existing codebase: `src/bgp/attributes.rs`, `src/rib/types.rs`, `src/rib/manager.rs`, `src/config/types.rs`

### Secondary (MEDIUM confidence)
- FRR source: `bgpd/bgp_filter.c` (prefix list implementation) — conceptual reference for ge/le semantics
- Project SUMMARY.md — confirmed policy engine as pure functions pattern
- Project PITFALLS.md — RFC 8212 and policy engine pitfalls documented

### Tertiary (LOW confidence)
- None — all findings are backed by primary sources (RFCs + existing codebase)

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies; all types and patterns are in the existing codebase
- Architecture: HIGH — pure function pattern is a locked decision; data models derived directly from RFC semantics and FRR reference
- Pitfalls: HIGH — verified against RFC text and existing code inspection (no ge/le ambiguity, iBGP vs eBGP distinction, clone discipline)

**Research date:** 2026-03-19
**Valid until:** 2026-06-19 (stable domain — RFC 8212, prefix lists, and route maps are not fast-moving)
