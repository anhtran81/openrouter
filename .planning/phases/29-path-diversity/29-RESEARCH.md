# Phase 29: Path Diversity - Research

**Researched:** 2026-03-27
**Domain:** RFC 7911 Add-Path — capability negotiation, multi-path NLRI encoding/decoding, per-session path ID allocation
**Confidence:** HIGH

## Summary

Phase 29 implements RFC 7911 (Advertisement of Multiple Paths in BGP). The three plans mirror the three functional layers of Add-Path: (1) capability codec in the OPEN exchange, (2) Adj-RIB-In storage change to hold multiple routes per prefix from a single peer, and (3) Adj-RIB-Out multi-path advertisement with local path ID assignment.

The codebase follows a strict additive parallel pattern for IPv4 and IPv6 — every struct, method, and test that touches IPv4 has a V6 counterpart. All three plans must implement both address families in lockstep. Capability negotiation is per-session and per-AFI/SAFI: a single OPEN message may grant send permission for IPv4 but not IPv6, or receive-only vs. send-only.

The most structurally significant change is in `adj_rib_in.rs`: the inner map currently stores `HashMap<(Ipv4Addr, u8), Route>` — one route per (peer, prefix). With Add-Path, a single peer can advertise multiple routes for the same prefix, each distinguished by a 4-byte path ID. The key changes to `HashMap<(Ipv4Addr, u8, u32), Route>` (addr, prefix_len, path_id). Withdrawal messages from Add-Path peers carry the path ID to identify which specific path to remove. A path_id=0 withdrawal removes all paths for that prefix from that peer (non-Add-Path interop).

**Primary recommendation:** Implement plans in order 29-01 → 29-02 → 29-03. Each plan is a clean compile-test boundary with no partial state.

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None explicit — pure infrastructure phase.

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase with RFC-defined behavior. Use ROADMAP phase goal, success criteria, and codebase conventions to guide decisions.

Key STATE.md decisions:
- Add-Path path IDs are per-session not global; Loc-RIB key must include peer_addr
- GR stale-route tracking (gr_state.rs) must extend stale key to include path_id; not in architecture research — confirm scope

### Deferred Ideas (OUT OF SCOPE)
None — infrastructure phase.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| APATH-01 | Router negotiates Add-Path capability (code 69) per-AFI/SAFI with send/receive/both modes | Plan 29-01: Capability::AddPath variant in capabilities.rs, FSM build_open() extension, NegotiatedAddPath per-session struct |
| APATH-02 | Router encodes 4-byte path identifier prepended to NLRI when sending to Add-Path-capable peers | Plan 29-03: AdjRibOut multi-path send, encode_nlri_with_path_id() in update.rs |
| APATH-03 | Router decodes path-ID-prefixed NLRI from Add-Path-capable peers | Plan 29-01/02: parse_nlri_list_with_path_id() in update.rs, threaded through ParsedUpdate |
| APATH-04 | Router allocates path IDs per (peer, AFI, SAFI) — not reusing upstream path IDs | Plan 29-02: PathIdAllocator in new rib/path_id.rs |
| APATH-05 | Router always includes best path in the advertised path set | Plan 29-03: best-path guarantee in populate_adj_rib_out() |
| APATH-06 | Router stores multiple paths per prefix in Adj-RIB-In from Add-Path peers | Plan 29-02: AdjRibIn key change to (addr, prefix_len, path_id) |
</phase_requirements>

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| (no new dependencies) | — | RFC 7911 is pure codec + in-memory data structure work | All needed types already in codebase |

No new crate dependencies are needed. Add-Path requires no external libraries — it is codec logic in `bgp/`, data structure changes in `rib/`, and wiring in `rib/manager.rs`.

### Installation
No `cargo add` needed.

---

## Architecture Patterns

### RFC 7911 Wire Format Reference

**Add-Path Capability (code 69):**
```
Capability Code: 69 (0x45)
Capability Length: 4 * N (N = AFI/SAFI tuples)
Per tuple (4 bytes):
  AFI:    2 bytes big-endian
  SAFI:   1 byte
  Send/Receive:  1 byte
    1 = receive (peer sends us multiple paths)
    2 = send (we send peer multiple paths)
    3 = both
```

**Add-Path NLRI encoding (UPDATE body, NLRI section):**
```
Normal NLRI:    [prefix_len(1)] [addr_bytes(ceil(prefix_len/8))]
Add-Path NLRI:  [path_id(4 BE)] [prefix_len(1)] [addr_bytes(ceil(prefix_len/8))]
```

The path_id is NOT a path attribute — it is prepended to each NLRI entry in the NLRI section and in MP_REACH_NLRI for IPv6. Withdrawn routes from an Add-Path peer also carry the 4-byte path_id prefix (RFC 7911 §3).

**Negotiation semantics:**
- Local `receive` capability + peer `send` capability → we decode path IDs from inbound UPDATEs
- Local `send` capability + peer `receive` capability → we encode path IDs in outbound UPDATEs
- Negotiated direction is per-AFI/SAFI; IPv4 and IPv6 can differ
- If peer does not include AFI/SAFI tuple in their Add-Path capability, no Add-Path for that family

### Recommended Project Structure

No new module files needed beyond one optional helper:
```
src/bgp/
  capabilities.rs   — Add Capability::AddPath variant + encode/parse
  update.rs         — Add parse_nlri_list_with_path_id() + encode_nlri_with_path_id()
src/rib/
  adj_rib_in.rs     — Key change: (addr, prefix_len, path_id), new withdraw_path()
  adj_rib_in_v6.rs  — Same key change for V6
  adj_rib_out.rs    — Multi-path send: Vec<(Route, path_id)> per peer
  adj_rib_out_v6.rs — Same for V6
  manager.rs        — NegotiatedAddPath tracking, wiring
  path_id.rs        — (new) PathIdAllocator struct (APATH-04)
```

### Pattern 1: Capability::AddPath Variant

Add to `Capability` enum in `capabilities.rs`:
```rust
/// RFC 7911 Add-Path capability (code 69).
/// entries: Vec<(AFI, SAFI, send_receive)>
/// send_receive: 1=receive, 2=send, 3=both
AddPath {
    entries: Vec<(u16, u8, u8)>,
}
```

Encoding in `encode_capabilities()`:
```rust
Capability::AddPath { entries } => {
    inner.push(69u8);                     // code
    inner.push((entries.len() * 4) as u8); // length
    for (afi, safi, dir) in entries {
        inner.extend_from_slice(&afi.to_be_bytes());
        inner.push(*safi);
        inner.push(*dir);
    }
}
```

Parsing in `parse_capabilities()` match arm for code 69:
```rust
69 => {
    if cap_len % 4 == 0 && cap_len > 0 {
        let mut entries = Vec::new();
        let mut i = 0;
        while i + 3 < cap_len {
            let afi = u16::from_be_bytes([cap_value[i], cap_value[i+1]]);
            let safi = cap_value[i+2];
            let dir = cap_value[i+3];
            entries.push((afi, safi, dir));
            i += 4;
        }
        caps.push(Capability::AddPath { entries });
    }
}
```

### Pattern 2: NegotiatedAddPath Tracking

A new struct (or a HashMap entry) in `RibManager` tracks the negotiated direction per peer per AFI/SAFI:

```rust
/// Per-session negotiated Add-Path directions.
/// Key: (peer_addr, AFI, SAFI)
/// Value: negotiated direction (1=receive, 2=send, 3=both)
pub add_path_negotiated: HashMap<(SocketAddr, u16, u8), u8>,
```

This is populated in `session.rs` (Action::ReportSessionEstablished) by comparing local OPEN capabilities against peer OPEN capabilities:
- Local advertised `send` (2 or 3) AND peer advertised `receive` (1 or 3) for same AFI/SAFI → negotiated_send = true
- Local advertised `receive` (1 or 3) AND peer advertised `send` (2 or 3) for same AFI/SAFI → negotiated_receive = true

The negotiated result should be propagated in `PeerInfo` (add two bools: `peer_add_path_send_ipv4`, `peer_add_path_recv_ipv4`, same for ipv6) so `RibManager` can gate encoding/decoding without maintaining separate state.

### Pattern 3: AdjRibIn Key Change (APATH-06)

Current inner map key: `(Ipv4Addr, u8)` = (network, prefix_len)
New inner map key: `(Ipv4Addr, u8, u32)` = (network, prefix_len, path_id)

For non-Add-Path peers, all insertions use `path_id = 0`. This preserves existing single-path behavior without branching in the insert call.

```rust
pub struct AdjRibIn {
    tables: HashMap<SocketAddr, HashMap<(Ipv4Addr, u8, u32), Route>>,
}
```

New methods needed:
- `insert_with_path_id(&mut self, peer, prefix, path_id: u32, route)` — replaces existing `insert()`
- `withdraw_path(&mut self, peer, prefix, path_id: u32)` — removes specific path
- `withdraw_all_paths(&mut self, peer, prefix)` — removes all paths (non-Add-Path withdraw or path_id=0)
- `routes_for_prefix()` — returns Vec<(SocketAddr, u32, &Route)> now (includes path_id)
- `peer_routes()` — returns Vec<(Ipv4Network, u32, &Route)>

The old `insert()` and `withdraw()` methods should be kept as wrappers calling the new methods with `path_id = 0` for backward compatibility, or renamed with callers updated.

### Pattern 4: Path ID Allocator (APATH-04)

Local path IDs assigned to outbound paths must NOT reuse the upstream path IDs. A simple monotonic counter per (peer, AFI, SAFI) is correct:

```rust
// in src/rib/path_id.rs
pub struct PathIdAllocator {
    counters: HashMap<(SocketAddr, u16, u8), u32>,
}

impl PathIdAllocator {
    pub fn new() -> Self { Self { counters: HashMap::new() } }

    pub fn next_id(&mut self, peer: SocketAddr, afi: u16, safi: u8) -> u32 {
        let counter = self.counters.entry((peer, afi, safi)).or_insert(0);
        *counter += 1;
        *counter
    }

    pub fn reset_peer(&mut self, peer: SocketAddr) {
        self.counters.retain(|(p, _, _), _| *p != peer);
    }
}
```

Path ID 0 is reserved/invalid — allocator starts at 1.

### Pattern 5: Multi-Path NLRI Encoding (APATH-02)

New function in `update.rs` for encoding NLRI with path IDs:
```rust
fn encode_nlri_with_path_id(path_id: u32, net: &Ipv4Network) -> Vec<u8> {
    let prefix_len = net.prefix();
    let octets = ((prefix_len as usize) + 7) / 8;
    let mut out = Vec::with_capacity(4 + 1 + octets);
    out.extend_from_slice(&path_id.to_be_bytes());
    out.push(prefix_len);
    let addr_bytes = net.ip().octets();
    out.extend_from_slice(&addr_bytes[..octets]);
    out
}
```

For non-Add-Path peers, the existing `encode_prefix()` is used unchanged.

A new `encode_update_add_path()` function (or a flag parameter) is needed that uses the path-ID-prefixed NLRI encoding. The `send_announcements_to_peer()` and `populate_adj_rib_out()` paths in `manager.rs` select the correct encoder based on `peer_add_path_send_ipv4`.

### Pattern 6: Multi-Path NLRI Decoding (APATH-03)

New NLRI parse function:
```rust
fn parse_nlri_list_with_path_id(data: &[u8]) -> Result<Vec<(u32, Ipv4Network)>, UpdateParseError> {
    // Each entry: path_id(4) + prefix_len(1) + addr_bytes(ceil(prefix_len/8))
}
```

`ParsedUpdate` needs a field to carry path-ID-tagged prefixes when received from Add-Path peers. Options:
1. Add `nlri_add_path: Vec<(u32, Ipv4Network)>` alongside existing `nlri`
2. Change `nlri` to `Vec<(u32, Ipv4Network)>` with 0 for non-Add-Path

Option 2 is cleaner — non-Add-Path NLRI decoding returns path_id=0, Add-Path returns the actual path_id. The existing `nlri: Vec<Ipv4Network>` field changes to `nlri: Vec<(u32, Ipv4Network)>`. This requires touching all callers that access `update.nlri`.

**Tradeoff:** The planner should weigh the refactor cost of Option 2 vs. the parallel-field approach of Option 1. Given the codebase's pattern of clean additive changes, Option 1 (separate `nlri_add_path` field) may be lower-blast-radius for this phase. Recommend Option 1 unless the planner determines Option 2 is cleaner.

The `parse_update()` function receives a `bool add_path_active` parameter from `peer_session_task` (passed from session state).

### Pattern 7: GR Stale Key Extension (STATE.md concern)

Current `mark_peer_stale()` in `AdjRibIn` marks all routes for a peer as stale. With Add-Path, the stale tracking continues to work correctly because stale is a field on `Route` — all routes for a peer get marked regardless of path_id.

However, `clear_peer_stale()` and `remove_stale_routes()` may need to be path_id-aware if GR EoR only covers certain paths. RFC 7911 §3 does not define per-path-ID GR behavior — stale clearing is still per-peer/per-AFI-SAFI. The per-route `is_stale` field continues to work correctly.

The `gr_state.rs` concern noted in STATE.md ("extend stale key to include path_id") likely refers to GR route re-advertisement tracking, not the stale flag itself. The current `gr_state.rs` only handles file-based restart detection — no stale keys are stored there. The concern may be about ensuring that when the stale check runs in `manager.rs::expire_stale_routes()`, it iterates the new (addr, prefix_len, path_id) key correctly. This is automatically handled by the key change in AdjRibIn.

**Confirm:** The STATE.md concern appears to be pre-solved by the AdjRibIn key change. No changes to `gr_state.rs` should be needed.

### Pattern 8: FRR Interop Config

RFC 7911 FRR neighbor configuration for interop testing:
```
neighbor 10.0.0.1 addpath-tx-all-paths
```
This makes FRR advertise all paths to our router. Our router must advertise `receive` (or `both`) in the Add-Path capability for IPv4 unicast.

### Anti-Patterns to Avoid

- **Using global path IDs:** RFC 7911 §2 specifies path IDs are per-session. Two peers advertising the same path_id=1 for 10.0.0.0/8 produce distinct Loc-RIB entries keyed by (peer_addr, path_id). Never use a global counter shared across peers.
- **Reusing upstream path IDs on egress:** When forwarding paths to Add-Path peers, allocate fresh local IDs via PathIdAllocator. The upstream path_id stored in AdjRibIn is for tracking received paths, not for re-advertising.
- **Forgetting IPv6 MP_REACH_NLRI:** For IPv6, the path ID appears inside the `MP_REACH_NLRI` attribute value (before each NLRI prefix), not in the outer UPDATE NLRI section. The same pattern applies to `MP_UNREACH_NLRI` for withdrawals.
- **Sending path IDs to non-Add-Path peers:** Gate all path-ID encoding on `peer_add_path_send_ipv4` (or v6 equivalent). Non-Add-Path peers must receive clean NLRI with no path ID prepended.
- **Breaking ParsedUpdate callers with NLRI type change:** If `nlri` changes from `Vec<Ipv4Network>` to `Vec<(u32, Ipv4Network)>`, every site that accesses `update.nlri` needs updating. RibManager uses `.nlri` in at least 2 places.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Path ID monotonicity | Custom ID recycling scheme | Simple `u32` counter per (peer, AFI, SAFI) | RFC 7911 has no requirement to recycle — monotonic is correct and simple |
| Add-Path negotiation logic | Complex capability intersection | Direct bool check: local_has_send AND peer_has_receive | RFC 7911 §4 negotiation is a simple per-AFI/SAFI AND check |

---

## Common Pitfalls

### Pitfall 1: Add-Path NLRI in IPv6 Paths Must Use MP_REACH_NLRI
**What goes wrong:** Treating IPv6 Add-Path the same as IPv4 — looking for the path ID in the outer NLRI section.
**Why it happens:** IPv6 NLRI is always inside `MP_REACH_NLRI` attribute, not in the outer NLRI section. The path ID for IPv6 Add-Path is prepended inside the MP_REACH_NLRI `nlri` bytes.
**How to avoid:** `parse_mp_reach_nlri()` and the V6 NLRI encoder must be updated in addition to the outer NLRI parser.
**Warning signs:** IPv4 Add-Path tests pass but IPv6 routes are not decoded with path IDs.

### Pitfall 2: Withdrawal With Path ID Must Remove Specific Path
**What goes wrong:** Treating a withdrawal from an Add-Path peer as removing all paths for that prefix.
**Why it happens:** Current `withdraw()` removes the single route for (peer, prefix). With Add-Path, the withdrawal carries a specific path_id.
**How to avoid:** Add `withdraw_path(peer, prefix, path_id)`. Only call `withdraw_all_paths()` for non-Add-Path peers or when path_id=0 (RFC 7911 §3: path_id=0 in a withdrawal means withdraw all).
**Warning signs:** Receiving a withdrawal with path_id=2 removes other paths for the same prefix.

### Pitfall 3: `ParsedUpdate.nlri` Caller Exhaustion
**What goes wrong:** Changing `nlri: Vec<Ipv4Network>` to `Vec<(u32, Ipv4Network)>` breaks all callers.
**Why it happens:** Multiple sites in `manager.rs`, `session.rs`, and tests iterate `update.nlri`.
**How to avoid:** If taking Option 2 (change the field type), do a full search for `.nlri` usages before implementing. Consider Option 1 (add `nlri_add_path` as a separate field) to minimize blast radius.
**Warning signs:** Compile errors in `handle_update()`, tests in `update.rs`.

### Pitfall 4: Non-Add-Path Peer Receives Path ID Bytes
**What goes wrong:** Outbound UPDATE encoding unconditionally prepends 4-byte path IDs.
**Why it happens:** `encode_update_add_path()` called for all peers instead of only Add-Path-send-capable ones.
**How to avoid:** In `send_announcements_to_peer()` and `populate_adj_rib_out()`, gate on `peer_capabilities.get(&peer).add_path_send_ipv4`.
**Warning signs:** FRR drops sessions with "malformed UPDATE" when no Add-Path is configured on FRR side.

### Pitfall 5: Best-Path Not Included in Add-Path Advertisement (APATH-05)
**What goes wrong:** Multi-path advertisement to Add-Path peers omits the best path.
**Why it happens:** `populate_adj_rib_out()` only includes extra paths from Adj-RIB-In but forgets the Loc-RIB best path.
**How to avoid:** When building the outbound route list for an Add-Path peer, always include the Loc-RIB best path first, then add additional paths.
**Warning signs:** Peer installs suboptimal routes; BGP decision process on remote side can't find the expected best path.

### Pitfall 6: NegotiatedCapabilities Not Propagated to RibManager
**What goes wrong:** Session negotiates Add-Path correctly, but RibManager still encodes non-Add-Path UPDATEs.
**Why it happens:** `PeerInfo` doesn't include the negotiated Add-Path direction, so `RibManager` can't gate encoding.
**How to avoid:** Add `peer_add_path_send_ipv4: bool`, `peer_add_path_recv_ipv4: bool` (and V6 variants) to `PeerInfo`. Populate in `session.rs` `ReportSessionEstablished` handler.
**Warning signs:** FRR with addpath enabled shows session cycling because peer receives malformed NLRI.

---

## Code Examples

### Capability Round-Trip Pattern (from existing GR test)
```rust
// Source: src/bgp/capabilities.rs test pattern
#[test]
fn add_path_ipv4_unicast_round_trips() {
    let cap = Capability::AddPath {
        entries: vec![(1u16, 1u8, 3u8)], // IPv4 unicast, send+receive
    };
    let encoded = encode_capabilities(&[cap.clone()]);
    let decoded = parse_capabilities(&encoded).unwrap();
    assert_eq!(decoded, vec![cap]);
}
```

### AdjRibIn with Path IDs (new inner key pattern)
```rust
// Inner key type change mirrors existing outer key pattern
// Current: HashMap<(Ipv4Addr, u8), Route>
// New:     HashMap<(Ipv4Addr, u8, u32), Route>
pub fn insert_with_path_id(
    &mut self,
    peer: SocketAddr,
    prefix: Ipv4Network,
    path_id: u32,
    route: Route,
) {
    let peer_table = self.tables.entry(peer).or_insert_with(HashMap::new);
    peer_table.insert((prefix.network(), prefix.prefix(), path_id), route);
}
```

### NLRI With Path ID Decoding
```rust
// Source: RFC 7911 §3 — path_id(4) + prefix_len(1) + addr_bytes
fn parse_nlri_list_with_path_id(
    data: &[u8],
) -> Result<Vec<(u32, Ipv4Network)>, UpdateParseError> {
    let mut result = Vec::new();
    let mut cursor = 0;
    while cursor < data.len() {
        if cursor + 4 > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let path_id = u32::from_be_bytes(
            data[cursor..cursor+4].try_into().unwrap()
        );
        cursor += 4;
        let prefix_len = match data.get(cursor) {
            Some(&v) => v,
            None => return Err(UpdateParseError::TreatAsWithdraw),
        };
        cursor += 1;
        if prefix_len > 32 {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let octets = ((prefix_len as usize) + 7) / 8;
        if cursor + octets > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let mut addr_bytes = [0u8; 4];
        addr_bytes[..octets].copy_from_slice(&data[cursor..cursor + octets]);
        cursor += octets;
        let addr = Ipv4Addr::from(addr_bytes);
        let net = Ipv4Network::new(addr, prefix_len)
            .map_err(|_| UpdateParseError::TreatAsWithdraw)?;
        result.push((path_id, net));
    }
    Ok(result)
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Single path per prefix per peer in Adj-RIB-In | Multiple paths per (peer, prefix, path_id) | Phase 29 | AdjRibIn key gains u32 path_id |
| NLRI section: prefix_len + addr_bytes | Add-Path NLRI: path_id + prefix_len + addr_bytes | Phase 29 | Conditional encoding/decoding based on negotiated cap |
| Capability enum: 8 variants (GR, BgpRole, etc.) | +AddPath variant (code 69) | Phase 29 | capabilities.rs gains new match arm |

---

## Open Questions

1. **ParsedUpdate.nlri type: Option 1 vs Option 2**
   - What we know: `nlri: Vec<Ipv4Network>` is accessed in manager.rs handle_update() and several test files.
   - What's unclear: Whether the planner prefers minimum-blast-radius (Option 1: add `nlri_add_path` field) or clean unified representation (Option 2: change field type to `Vec<(u32, Ipv4Network)>`).
   - Recommendation: Option 1 for this phase — add `nlri_add_path: Vec<(u32, Ipv4Network)>` alongside existing `nlri`. Existing callers unchanged. Add-Path codepath populates the new field.

2. **PeerInfo Add-Path fields: per-AFI granularity vs. IPv4/IPv6 bools**
   - What we know: Current PeerInfo has `peer_supports_ipv6_unicast: bool` (single bool).
   - What's unclear: Whether to add `peer_add_path_send_ipv4`, `peer_add_path_recv_ipv4`, `peer_add_path_send_ipv6`, `peer_add_path_recv_ipv6` (4 bools) or a more general structure.
   - Recommendation: 4 separate bools matching the existing style (`peer_supports_*` pattern).

3. **AdjRibOut multi-path shape for Add-Path send**
   - What we know: AdjRibOut currently stores `HashMap<SocketAddr, Vec<Route>>`.
   - What's unclear: Whether AdjRibOut needs to store `Vec<(u32, Route)>` (path_id + route) or assign path IDs at encode time.
   - Recommendation: Assign path IDs at encode time using PathIdAllocator — avoid storing path IDs in AdjRibOut. The allocator is owned by RibManager and called during `send_announcements_to_peer()`.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`cargo test`) |
| Config file | none |
| Quick run command | `cargo test -p openrouter 2>&1 \| tail -5` |
| Full suite command | `cargo test -p openrouter 2>&1` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|--------------|
| APATH-01 | Capability::AddPath encodes/decodes with 3=both for IPv4 | unit | `cargo test add_path` | ❌ Wave 0 |
| APATH-01 | OPEN with AddPath round-trips through messages.rs | unit | `cargo test add_path` | ❌ Wave 0 |
| APATH-01 | Negotiated direction computed from local+peer OPEN | unit | `cargo test negotiate_add_path` | ❌ Wave 0 |
| APATH-02 | encode_nlri_with_path_id produces 4+1+N bytes | unit | `cargo test encode_nlri_add_path` | ❌ Wave 0 |
| APATH-02 | Non-Add-Path peers receive normal NLRI (no path ID) | unit | `cargo test add_path_send_gated` | ❌ Wave 0 |
| APATH-03 | parse_nlri_list_with_path_id decodes path_id correctly | unit | `cargo test parse_nlri_add_path` | ❌ Wave 0 |
| APATH-03 | IPv6 MP_REACH_NLRI Add-Path decode | unit | `cargo test mp_reach_add_path` | ❌ Wave 0 |
| APATH-04 | PathIdAllocator starts at 1, increments per (peer, afi, safi) | unit | `cargo test path_id_allocator` | ❌ Wave 0 |
| APATH-04 | PathIdAllocator resets on peer disconnect | unit | `cargo test path_id_reset` | ❌ Wave 0 |
| APATH-05 | Best path always present in Add-Path advertisement | unit | `cargo test best_path_in_add_path` | ❌ Wave 0 |
| APATH-06 | AdjRibIn stores 2 routes for same prefix from same peer | unit | `cargo test adj_rib_in_multi_path` | ❌ Wave 0 |
| APATH-06 | withdraw_path removes only matching path_id | unit | `cargo test withdraw_path_id` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test -p openrouter 2>&1 | tail -5`
- **Per wave merge:** `cargo test -p openrouter 2>&1`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/bgp/capabilities.rs` — Add `Capability::AddPath` and test cases (in existing file)
- [ ] `src/bgp/update.rs` — Add `parse_nlri_list_with_path_id()`, `encode_nlri_with_path_id()` (in existing file)
- [ ] `src/rib/path_id.rs` — New file: `PathIdAllocator` struct and tests
- [ ] `src/rib/adj_rib_in.rs` — AdjRibIn key change tests (in existing file)
- [ ] `src/rib/adj_rib_in_v6.rs` — Same for V6 (in existing file)

---

## Sources

### Primary (HIGH confidence)
- RFC 7911 — Advertisement of Multiple Paths in BGP (direct RFC text, no external tool needed; well-known standard)
- `src/bgp/capabilities.rs` — existing Capability enum and encode/parse patterns (direct codebase read)
- `src/bgp/update.rs` — existing NLRI parse/encode patterns (direct codebase read)
- `src/rib/adj_rib_in.rs` — existing AdjRibIn data structure (direct codebase read)
- `src/rib/types.rs` — Route, PeerInfo structs (direct codebase read)
- `src/bgp/fsm.rs` — build_open() pattern for capability advertisement (direct codebase read)
- `src/session.rs` — ReportSessionEstablished capability extraction pattern (direct codebase read)
- `.planning/STATE.md` — Architecture decisions (per-session path IDs, GR concern) (direct read)

### Secondary (MEDIUM confidence)
- FRR `neighbor X addpath-tx-all-paths` — interop known from FRR docs (not verified with FRR docs this session, but standard well-known config)

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new dependencies needed; all patterns extend existing codebase
- Architecture: HIGH — RFC 7911 is unambiguous; codebase patterns are directly observable
- Pitfalls: HIGH — derived from direct codebase analysis of affected callers

**Research date:** 2026-03-27
**Valid until:** 2026-04-27 (stable RFC + stable codebase)
