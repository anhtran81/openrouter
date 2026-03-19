# Phase 5: eBGP Peering - Research

**Researched:** 2026-03-19
**Domain:** eBGP outbound UPDATE pipeline — AS_PATH prepending, NEXT_HOP rewrite, RibManager→session wiring
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
All implementation choices are at Claude's discretion — pure infrastructure phase. Key constraints:
- AS_PATH prepending: own AS prepended to AS_SEQUENCE on eBGP outbound only (not iBGP)
- NEXT_HOP: set to local interface address for eBGP (peer sees our address as next-hop)
- Outbound UPDATE generation: RibManager builds outbound UPDATEs from Adj-RIB-Out and sends via PeerCommand channel to session tasks
- Session tasks encode and send outbound UPDATEs via existing BgpCodec/Framed
- Multiple peers: each eBGP session independent (already architected with actor-per-peer)
- TTL=1 for eBGP peers (default eBGP behavior)

### Claude's Discretion
All implementation choices within those constraints are at Claude's discretion.

### Deferred Ideas (OUT OF SCOPE)
- eBGP multihop (TTL > 1) — v1.x
- TCP MD5 authentication — v1.x
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| EBG-01 | Router peers with external AS neighbors | Sessions already establish; this requirement is satisfied by confirming `remote_as != local_as` is handled in the session pipeline. The `peer_policy_config()` method in `RibManager` already computes `is_ebgp = peer_cfg.remote_as != self.config.local_as`. |
| EBG-02 | Router prepends own AS to AS_PATH on eBGP advertisements | Requires new `apply_ebgp_outbound_attrs()` function that mutates a cloned Route's AS_PATH before encoding. The `AsPath` and `AsPathSegment` types in `src/bgp/attributes.rs` support this — prepend to first `AS_SEQUENCE` segment or create a new one. |
| EBG-03 | Router sets NEXT_HOP to own interface address for eBGP peers | Requires `PeerConfig` to carry a `local_address: Ipv4Addr` field (the local interface IP for this peering link), and the outbound pipeline to rewrite `PathAttribute::NextHop` before encoding. |
| EBG-04 | Router exchanges routes with multiple eBGP peers simultaneously | Actor-per-peer architecture already in place. The gap is closing the "dummy sender" in `router.rs` (Phase 4 placeholder) so that the real `cmd_tx` from PeerManager reaches RibManager. |
</phase_requirements>

---

## Summary

Phase 5 is a wiring phase, not a protocol research phase. The BGP session infrastructure (Phases 1-3), the RIB pipeline with Adj-RIB-Out (Phase 2), policy engine (Phase 3), and FIB installation (Phase 4) are all complete. The remaining work is:

1. **Close the dummy-sender gap in `router.rs`** — `Router::run()` currently sends a `dummy_tx` to RibManager on SessionEstablished. Phase 5 must replace this with the real `cmd_tx` from PeerManager so RibManager can push outbound UPDATEs to actual peer session tasks.

2. **Implement eBGP attribute transformation** — before encoding routes for an eBGP peer's Adj-RIB-Out, prepend own AS to AS_PATH and rewrite NEXT_HOP to the local interface address.

3. **Add `local_address` to `PeerConfig`** — NEXT_HOP rewrite requires knowing the local interface IP for each peering link. This is not currently in `PeerConfig`.

4. **Drive outbound UPDATE sending from RibManager** — `populate_adj_rib_out()` already builds per-peer route lists. After building them, RibManager must call `pack_updates()` and send the encoded bytes as `PeerCommand::SendUpdate(BgpMessage::Update(...))` to each peer's `cmd_tx`.

**Primary recommendation:** Two plans — Plan 01 wires the real sender pathway and implements eBGP attribute transformation with unit tests; Plan 02 validates multi-peer eBGP in Containerlab with two FRR peers.

---

## Standard Stack

### Core (existing — no new dependencies needed)

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tokio | 1.x | Async runtime, mpsc channels | Already used for actor communication |
| `src/bgp/attributes.rs` | internal | `AsPath`, `AsPathSegment`, `PathAttribute` | AS_PATH mutation and NEXT_HOP rewrite operate on these types |
| `src/bgp/update.rs` | internal | `encode_update()`, `pack_updates()` | Outbound UPDATE byte generation |
| `src/rib/manager.rs` | internal | `RibManager`, `peer_senders`, `populate_adj_rib_out()` | Central place to add eBGP transformation |
| `src/session.rs` | internal | `PeerCommand::SendUpdate(BgpMessage)` | Session task already handles this variant |
| `src/config/types.rs` | internal | `PeerConfig` | Needs `local_address` field for NEXT_HOP rewrite |

No new crate dependencies are required for Phase 5. All needed types and infrastructure already exist.

**Installation:** No new packages.

---

## Architecture Patterns

### Recommended Project Structure

No new modules needed. All changes are within existing files:

```
src/
├── config/types.rs       — add local_address: Ipv4Addr to PeerConfig
├── rib/manager.rs        — add apply_ebgp_outbound_attrs(), drive outbound sends
├── router.rs             — replace dummy_tx with real cmd_tx from PeerManager
└── peer_manager.rs       — expose cmd_tx per peer for Router wiring
```

### Pattern 1: eBGP Outbound Attribute Transformation

**What:** Before inserting a route into a peer's Adj-RIB-Out (or just before encoding it for sending), apply eBGP-specific attribute rewrites:
- Prepend own AS to AS_PATH
- Rewrite NEXT_HOP to local interface address

**When to use:** Only for eBGP peers (`is_ebgp = true` in `PeerPolicyConfig`). iBGP peers get no AS_PATH prepend (Phase 6).

**Where in the pipeline:** Inside `populate_adj_rib_out()`, after `policy::apply_outbound()` returns `Some(route)` and before `peer_routes.push(out_route)`. The transformation is applied to a clone — it does not mutate the Loc-RIB.

**Example:**
```rust
// In rib/manager.rs — new function
fn apply_ebgp_outbound_attrs(
    route: Route,
    local_as: u32,
    local_address: Ipv4Addr,
) -> Route {
    let mut route = route;
    // 1. Prepend own AS to AS_PATH
    //    Find the first AS_SEQUENCE segment and prepend,
    //    or create a new AS_SEQUENCE([local_as]) at the front.
    let new_attrs: Vec<PathAttribute> = route.attributes.into_iter().map(|attr| {
        if let PathAttribute::AsPath(mut path) = attr {
            // Prepend local_as to the leading AS_SEQUENCE, or insert new segment
            if let Some(AsPathSegment::Sequence(ref mut asns)) = path.0.first_mut() {
                asns.insert(0, local_as);
            } else {
                path.0.insert(0, AsPathSegment::Sequence(vec![local_as]));
            }
            PathAttribute::AsPath(path)
        } else if let PathAttribute::NextHop(_) = attr {
            // 2. Rewrite NEXT_HOP to local interface address
            PathAttribute::NextHop(local_address)
        } else {
            attr
        }
    }).collect();
    route.attributes = new_attrs;
    route
}
```

**If AS_PATH is absent** (iBGP-originated route that arrived with no AS_PATH): add `PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![local_as])]))`. This must be handled because routes can enter Loc-RIB via iBGP peers.

### Pattern 2: Closing the Dummy Sender Gap

**What:** `router.rs` currently inserts a `dummy_tx` into RibManager on `SessionEstablished`. The real `cmd_tx` for each peer lives in `PeerManager::sessions`. The gap must be closed so RibManager can send real outbound UPDATEs.

**Approach:** Expose `PeerManager` cmd_tx per peer so `Router::run()` can pass the real sender to `RibCommand::PeerUp`. Two sub-approaches:

Option A — PeerManager sends PeerUp itself (preferred): When a session reaches Established, `peer_session_task` fires `PeerEvent::SessionEstablished`. Instead of the Router building a dummy sender, make PeerManager (which holds `sessions: HashMap<Ipv4Addr, SessionHandle>`) send `RibCommand::PeerUp` directly with the real `cmd_tx`. This requires PeerManager to handle `PeerEvent::SessionEstablished` from its own tasks and forward the real sender to RibManager.

Option B — Router receives cmd_tx in PeerEvent: Extend `PeerEvent::SessionEstablished` to carry `cmd_tx: mpsc::Sender<PeerCommand>`, set by `peer_session_task`. This requires `peer_session_task` to clone and include its own `cmd_tx` in the event.

Option A is cleaner — PeerManager already holds all the session handles and the rib_tx channel. Preferred.

### Pattern 3: Outbound UPDATE Dispatch from RibManager

**What:** After `populate_adj_rib_out()` builds per-peer route lists, immediately send the encoded UPDATEs to each peer's session task.

**When:** After every Loc-RIB change (same trigger as FIB sync). Called at the end of `handle_update()` and `handle_peer_down()`.

**Example:**
```rust
// In rib/manager.rs — new method
fn send_outbound_updates(&self) {
    for (peer_addr, sender) in &self.peer_senders {
        if let Some(routes) = self.adj_rib_out.get_routes(*peer_addr) {
            let route_pairs: Vec<(Ipv4Network, &Route)> = routes.iter()
                .map(|r| (r.prefix, r))
                .collect();
            let update_bufs = pack_updates(&route_pairs);
            for buf in update_bufs {
                // BgpMessage::Update wraps the raw body bytes
                let msg = BgpMessage::Update(buf);
                let _ = sender.try_send(PeerCommand::SendUpdate(msg));
            }
        }
    }
}
```

`try_send` is correct here — if the channel is full, the session task is backpressured and the update will be re-triggered on the next Loc-RIB change (acceptable at lab scale).

### Pattern 4: NEXT_HOP Local Address Source

**What:** The local interface address for a peering link is the IP address OpenRouter uses on its end of the point-to-point link to the eBGP peer. In Containerlab, this is the interface IP assigned to the veth connecting OpenRouter's container to the FRR peer's container.

**Configuration:** Add `local_address: Ipv4Addr` to `PeerConfig`. This is the address to write into NEXT_HOP for outbound eBGP advertisements to that peer.

**Example TOML:**
```toml
[[peers]]
address = "10.0.1.2"      # FRR peer's IP
remote_as = 65001
local_address = "10.0.1.1"  # OpenRouter's IP on this link — used as NEXT_HOP
inbound_route_map = "PERMIT-ALL"
outbound_route_map = "PERMIT-ALL"
```

**`serde(default)` strategy:** Make `local_address` optional (`Option<Ipv4Addr>`) with a sensible fallback. If absent, fall back to `router_id`. This keeps existing configs working and is correct for most single-interface setups where the router-id IS the interface IP.

### Anti-Patterns to Avoid

- **Mutating Loc-RIB routes in place for eBGP transformation:** eBGP attributes (AS_PATH prepend, NEXT_HOP rewrite) are outbound-only and per-peer. Mutating Loc-RIB routes would corrupt the decision process for other peers. Always clone before transforming.
- **Sending outbound UPDATEs before the session reaches Established:** `peer_senders` is only populated via `RibCommand::PeerUp`, which is sent on `SessionEstablished`. This ordering is correct — RibManager will never have a sender for a peer that has not established.
- **Applying AS_PATH prepend to iBGP peers:** The `is_ebgp` flag in `PeerPolicyConfig` gates this. Double-check: `is_ebgp = peer_cfg.remote_as != self.config.local_as`.
- **Encoding NEXT_HOP as the peer's address instead of own address:** NEXT_HOP for eBGP must be the LOCAL interface address (what the peer should route traffic TO), not the peer's address. A common confusion.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| UPDATE byte encoding | Custom serializer | `encode_update()` in `src/bgp/update.rs` | Already implemented, tested, handles all attributes including EXT_LEN |
| NLRI packing | One UPDATE per route | `pack_updates()` in `src/rib/manager.rs` | Already implemented, groups by attribute fingerprint |
| AS_PATH type manipulation | Raw byte manipulation | `AsPath`, `AsPathSegment` in `src/bgp/attributes.rs` | Typed representation; just manipulate `Vec<u32>` inside the segment |
| Outbound encoding pipeline | New codec | `BgpMessage::Update(bytes)` + `framed.send()` in session task | `PeerCommand::SendUpdate` handler already calls `framed.send()` |

---

## Common Pitfalls

### Pitfall 1: AS_PATH Prepend When AS_PATH Attribute Is Absent

**What goes wrong:** A route in Loc-RIB that arrived via iBGP (or is a locally-originated route) may have no `PathAttribute::AsPath` in its attribute list. If `apply_ebgp_outbound_attrs()` only looks for an existing `AsPath` to modify and silently skips absent ones, the outbound UPDATE goes out with no AS_PATH — a malformed UPDATE that FRR will reject with NOTIFICATION (Missing Well-Known Attribute).

**How to avoid:** In `apply_ebgp_outbound_attrs()`, check if AS_PATH is absent after iterating. If absent, push a new `PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![local_as])]))` to the attributes.

**Warning signs:** FRR logs "Missing mandatory attribute: AS_PATH" and sends NOTIFICATION error code 3 subcode 3.

### Pitfall 2: NEXT_HOP Rewrite: Own Address vs Peer Address Confusion

**What goes wrong:** The NEXT_HOP in eBGP advertisements must be OpenRouter's own address on the peering link — the address the peer should forward traffic towards. This is the `local_address` in `PeerConfig`. A common mistake is to set NEXT_HOP to the peer's address, or to `router_id` when the router-id is a loopback not reachable by the peer.

**How to avoid:** Use the per-peer `local_address` field (the IP OpenRouter uses on its interface towards this specific peer). In Containerlab, this is the interface IP assigned to the veth pair connecting the two containers.

**Warning signs:** FRR accepts the route but marks it "invalid" with "next-hop unreachable" in `show bgp`. Traffic is not forwarded.

### Pitfall 3: Dummy Sender vs Real Sender — Outbound UPDATEs Go Nowhere

**What goes wrong:** Phase 4 `router.rs` inserts a `dummy_tx` (an mpsc channel with no receiver, or whose receiver is immediately dropped) into RibManager via `RibCommand::PeerUp`. If Phase 5 reuses this code path without replacing the dummy sender, `try_send()` in `send_outbound_updates()` silently drops all outbound UPDATEs. Sessions appear Established, routes are in Adj-RIB-Out, but FRR never receives them.

**How to avoid:** Explicitly verify the real sender wiring in Phase 5 Plan 01. The integration test (Plan 02) will catch this — if FRR never receives routes, its `show bgp summary` will show 0 received prefixes.

**Warning signs:** Loc-RIB has routes, Adj-RIB-Out has routes, but FRR `show bgp neighbor X.X.X.X` shows 0 messages sent / 0 prefixes received.

### Pitfall 4: Race Between PeerUp and First Loc-RIB Population

**What goes wrong:** If a peer establishes and sends its initial UPDATE batch before the `PeerUp` message reaches RibManager and inserts the sender into `peer_senders`, the first `populate_adj_rib_out()` call will not include this peer (because it is not yet in `peer_senders`). The peer will miss the initial route advertisement.

**How to avoid:** After receiving `PeerUp`, always call `populate_adj_rib_out()` (and `send_outbound_updates()`) immediately. This ensures the newly-connected peer receives a full advertisement of the current Loc-RIB content as its initial table.

**Current state:** `RibCommand::PeerUp` handler in `RibManager::run()` currently only calls `self.peer_senders.insert(peer, sender)`. Phase 5 must add `self.populate_adj_rib_out()` and `self.send_outbound_updates()` to this handler.

### Pitfall 5: pack_updates With Empty NLRI List

**What goes wrong:** If `adj_rib_out.get_routes(peer)` returns an empty slice (no routes for this peer), calling `pack_updates(&[])` returns an empty vec — which is correct. However, this means no withdrawal is sent either. For the initial advertisement after `PeerUp`, this is fine. For peer-down scenarios, it means the peer does not get explicit withdrawals — it learns the peer went down via hold timer expiry. For Phase 5 (eBGP only, no explicit withdrawal sending), this is acceptable.

**Note:** Phase 5 does NOT need to implement explicit withdrawal UPDATE generation (sending a withdraw for removed routes). FRR's hold timer will handle session cleanup. Explicit withdrawals are a Phase 6 polish item.

---

## Code Examples

Verified patterns from the existing codebase:

### AS_PATH Prepend — Modifying AsPath in Place

```rust
// Source: src/bgp/attributes.rs — AsPath and AsPathSegment types
// Pattern for prepending own_as to an existing or absent AS_PATH

fn prepend_own_as(attrs: &mut Vec<PathAttribute>, own_as: u32) {
    let mut found = false;
    for attr in attrs.iter_mut() {
        if let PathAttribute::AsPath(ref mut path) = attr {
            found = true;
            // Prepend to leading AS_SEQUENCE, or insert new segment
            if let Some(AsPathSegment::Sequence(ref mut asns)) = path.0.first_mut() {
                asns.insert(0, own_as);
            } else {
                path.0.insert(0, AsPathSegment::Sequence(vec![own_as]));
            }
            break;
        }
    }
    if !found {
        attrs.push(PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![own_as])
        ])));
    }
}
```

### NEXT_HOP Rewrite

```rust
// Source: src/bgp/attributes.rs — PathAttribute::NextHop(Ipv4Addr)
// Pattern for rewriting NEXT_HOP to local interface address

fn rewrite_next_hop(attrs: &mut Vec<PathAttribute>, local_addr: Ipv4Addr) {
    let mut found = false;
    for attr in attrs.iter_mut() {
        if let PathAttribute::NextHop(ref mut nh) = attr {
            *nh = local_addr;
            found = true;
            break;
        }
    }
    if !found {
        attrs.push(PathAttribute::NextHop(local_addr));
    }
}
```

### PeerCommand::SendUpdate — Existing Handler in session.rs

```rust
// Source: src/session.rs line 482-484
// Already implemented — session task handles this variant:
Some(PeerCommand::SendUpdate(msg)) => {
    framed.send(msg).await.ok();
}
```

### RibCommand::PeerUp — Existing Handler in rib/manager.rs

```rust
// Source: src/rib/manager.rs lines 101-103
// Must be extended to trigger populate + send after insert:
RibCommand::PeerUp { peer, sender } => {
    self.peer_senders.insert(peer, sender);
    // Phase 5 adds:
    self.populate_adj_rib_out();
    self.send_outbound_updates();
}
```

### Router.rs — Real Sender Wiring (replacing dummy)

```rust
// Source: src/router.rs lines 57-61
// Current Phase 4 code (dummy):
let (dummy_tx, _dummy_rx) = mpsc::channel::<PeerCommand>(1);
let _ = rib_tx.try_send(RibCommand::PeerUp { peer: peer_addr, sender: dummy_tx });

// Phase 5 fix: PeerManager must expose cmd_tx for the session.
// Option: PeerManager handles SessionEstablished internally and sends PeerUp
// with real cmd_tx to RibManager directly.
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Dummy sender for RibManager PeerUp | Real cmd_tx from PeerManager | Phase 5 | Enables outbound UPDATE delivery |
| Adj-RIB-Out populated but never sent | Encoded UPDATEs dispatched to peer tasks | Phase 5 | Completes the BGP speaker pipeline |
| No eBGP attribute transformation | AS_PATH prepend + NEXT_HOP rewrite on outbound | Phase 5 | RFC 4271 §9.1.3 compliance |

---

## Open Questions

1. **Real sender wiring strategy — Option A vs B**
   - What we know: Phase 4 used a dummy sender. PeerManager holds `sessions: HashMap<Ipv4Addr, SessionHandle>` with `cmd_tx`. Router only sees `PeerEvent`.
   - What's unclear: Should PeerManager handle the RibCommand::PeerUp dispatch itself (needs rib_tx access, already has it via `with_rib()`), or should `peer_session_task` include its cmd_tx in `PeerEvent::SessionEstablished`?
   - Recommendation: Option A — PeerManager's `handle_peer_event()` handles `SessionEstablished` and sends `RibCommand::PeerUp` with the real `cmd_tx` from `self.sessions`. This is the cleanest separation and requires minimal changes to the session task. **PeerManager already has `rib_tx` via `with_rib()`.**

2. **`local_address` required vs optional in PeerConfig**
   - What we know: NEXT_HOP rewrite requires a local interface address. `router_id` is a fallback but may be wrong if the router has multiple interfaces.
   - Recommendation: Add `local_address: Option<Ipv4Addr>` with `serde(default)`. Fallback to `router_id` when absent, with a `tracing::warn!` if the fallback is used. This keeps backward compatibility.

3. **Withdrawal sending — Phase 5 or defer?**
   - What we know: When a route is removed from Loc-RIB, peers should receive a withdrawal UPDATE. Phase 4 never sent outbound UPDATEs at all.
   - Recommendation: Implement basic withdrawal sending in Phase 5 to make the eBGP session fully correct. Store a "previously advertised" snapshot per peer in RibManager and diff it on each Adj-RIB-Out rebuild to generate withdrawals. This is the same reconcile pattern used by FibSyncTask.

---

## Validation Architecture

### Test Framework

| Property | Value |
|----------|-------|
| Framework | Rust built-in test harness (cargo test) |
| Config file | none — `cargo test --lib` |
| Quick run command | `cargo test --lib 2>/dev/null` |
| Full suite command | `cargo test 2>/dev/null` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| EBG-01 | Peer with remote_as != local_as is treated as eBGP | unit | `cargo test --lib rib::manager -- ebgp` | ✅ (existing tests cover is_ebgp detection) |
| EBG-02 | AS_PATH has own AS prepended on eBGP outbound | unit | `cargo test --lib rib::manager -- as_path_prepend` | ❌ Wave 0 |
| EBG-02 | AS_PATH absent → created with own AS | unit | `cargo test --lib rib::manager -- as_path_created` | ❌ Wave 0 |
| EBG-03 | NEXT_HOP rewritten to local_address for eBGP peer | unit | `cargo test --lib rib::manager -- next_hop_rewrite` | ❌ Wave 0 |
| EBG-03 | NEXT_HOP absent → added with local_address | unit | `cargo test --lib rib::manager -- next_hop_added` | ❌ Wave 0 |
| EBG-04 | Two eBGP peers receive independent outbound UPDATEs | unit | `cargo test --lib rib::manager -- multi_peer_outbound` | ❌ Wave 0 |
| EBG-04 | Peer isolation: peer_down for peer A does not disrupt peer B's senders | unit | `cargo test --lib rib::manager -- peer_isolation` | ✅ (existing handle_peer_down_with_two_peers test) |
| EBG-01..04 | Full eBGP session with FRR in Containerlab | integration/manual | Containerlab lab script | ❌ Wave 0 (lab files) |

### Sampling Rate

- **Per task commit:** `cargo test --lib 2>/dev/null`
- **Per wave merge:** `cargo test 2>/dev/null`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps

- [ ] Unit tests for `apply_ebgp_outbound_attrs()`: AS_PATH prepend (existing path, absent path), NEXT_HOP rewrite (existing, absent)
- [ ] Unit test for `send_outbound_updates()` wiring: mock peer_senders, verify PeerCommand::SendUpdate is sent
- [ ] Unit test for `RibCommand::PeerUp` handler triggering `populate_adj_rib_out()` + `send_outbound_updates()`
- [ ] Containerlab lab topology files: two FRR peers (AS 65001, AS 65002) + OpenRouter (AS 65000) — extends `labs/topology-plan.md` scheme
- [ ] FRR configs for two-peer eBGP lab (frr-1.conf, frr-2.conf with PERMIT-ALL inbound/outbound)

---

## Sources

### Primary (HIGH confidence)

- RFC 4271 §9.1.3 — Phase UPDATE-SEND Process: AS_PATH prepend and NEXT_HOP processing for eBGP: https://www.rfc-editor.org/rfc/rfc4271#section-9.1.3
- `src/session.rs` — PeerCommand::SendUpdate already handled at line 482
- `src/rib/manager.rs` — populate_adj_rib_out(), peer_senders map, pack_updates()
- `src/bgp/attributes.rs` — AsPath, AsPathSegment, PathAttribute types
- `src/bgp/update.rs` — encode_update(), encode_attribute()
- `src/config/types.rs` — PeerConfig struct (missing local_address)
- `src/router.rs` — dummy sender at lines 57-61 (the gap to fix)

### Secondary (MEDIUM confidence)

- RFC 4271 §5.1.3 — NEXT_HOP attribute: for eBGP, NEXT_HOP is set to the IP address of the BGP speaker that sent the UPDATE: https://www.rfc-editor.org/rfc/rfc4271#section-5.1.3
- RFC 4271 §5.1.2 — AS_PATH attribute: eBGP speaker prepends own AS to AS_SEQUENCE: https://www.rfc-editor.org/rfc/rfc4271#section-5.1.2
- Containerlab FRR reference topology (multi-peer eBGP patterns): https://github.com/martimy/clab-bgp-frr

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new crates; all relevant types and functions are already in the codebase and have been read directly
- Architecture: HIGH — gap analysis based on direct reading of router.rs, rib/manager.rs, session.rs; the dummy sender issue is explicit in router.rs lines 50-61 comments
- Pitfalls: HIGH — derived from RFC 4271 mandatory attribute rules and direct code inspection of attribute handling

**Research date:** 2026-03-19
**Valid until:** Stable until Phase 5 implementation changes the files examined
