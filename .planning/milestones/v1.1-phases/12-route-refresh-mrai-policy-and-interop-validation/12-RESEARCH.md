# Phase 12: Route Refresh, MRAI, Policy, and Interop Validation - Research

**Researched:** 2026-03-20
**Domain:** BGP Route Refresh (RFC 2918, RFC 7313), MRAI timer, Extended/Large Community policy, BIRD interop
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion. RFCs and protocol conventions define behavior:
- Route Refresh receive: re-send full Adj-RIB-Out followed by End-of-RIB marker (RFC 2918)
- Route Refresh send: gated on per-peer capability (SESS-04 from Phase 11 provides `peer_supports_route_refresh`)
- Enhanced Route Refresh: BoRR/EoRR markers per RFC 7313
- gRPC soft-reconfig-in: trigger Route Refresh send without session teardown
- MRAI: configurable per peer, default 30s eBGP / 5s iBGP, batch pending UPDATEs and flush on timer expiry
- Policy: extend existing route map match/set to support ExtCommunity type/subtype and LargeCommunity global-admin/local-data
- BIRD interop: add BIRD peer to Containerlab topology, verify attribute pass-through and route refresh

### Claude's Discretion
All implementation choices.

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| RFRSH-01 | Router handles incoming ROUTE-REFRESH (RFC 2918) by re-sending full Adj-RIB-Out | RFC 2918 wire format; `BgpMessage` needs new `RouteRefresh` variant; session.rs handles dispatch to RibManager |
| RFRSH-02 | Router sends End-of-RIB marker after route refresh re-advertisement | EoR is an empty UPDATE (zero-length withdrawn + zero-length path attrs + zero NLRI); encode with `encode_update` on empty `ParsedUpdate` |
| RFRSH-03 | Router gates ROUTE-REFRESH sends on per-peer capability negotiation | `peer_supports_route_refresh` already on `PeerInfo` from Phase 11; check this before sending |
| RFRSH-04 | User can trigger soft-reconfig-in via gRPC (sends ROUTE-REFRESH to peer) | New `SoftReconfigIn` command on `ManagementCommand` + new gRPC RPC; session.rs receives `PeerCommand::SendRouteRefresh` |
| RFRSH-05 | Router supports Enhanced Route Refresh BoRR/EoRR markers (RFC 7313) | BoRR = ROUTE-REFRESH with subtype=1; EoRR = ROUTE-REFRESH with subtype=2; sent before/after re-advertisement sequence |
| RFRSH-06 | Router enforces configurable MRAI per peer (default 30s eBGP, 5s iBGP) | New `mrai_interval` field on `PeerConfig` with serde default based on eBGP/iBGP; timer per peer in RibManager |
| RFRSH-07 | Router batches pending UPDATE changes and flushes when MRAI timer expires | Pending UPDATE queue per peer in RibManager; `tokio::time::sleep` / `tokio::time::interval` drives flush |
| POL-01 | User can match on Extended Community type/subtype in route maps | New `MatchClause::ExtCommunity` variant in `config/types.rs`; matching against `PathAttribute::ExtCommunity(Vec<[u8;8]>)` |
| POL-02 | User can set Extended Community values in route maps | New `SetAction::ExtCommunityReplace` / `ExtCommunityAdd` variants; follows existing Community pattern |
| POL-03 | User can match on Large Community (global admin, local data) in route maps | New `MatchClause::LargeCommunity` variant; matching against `PathAttribute::LargeCommunity(Vec<LargeCommunity>)` |
| POL-04 | User can set Large Community values in route maps | New `SetAction::LargeCommunityReplace` / `LargeCommunityAdd` variants |
| INTOP-01 | BIRD peer added to Containerlab topology for strict RFC attribute validation | `ghcr.io/srl-labs/bird:2.13` image; `kind: linux`; add eth5 link; new bird.conf; add AS to `openrouter.toml` |
| INTOP-02 | Integration tests verify attribute pass-through with FRR and BIRD peers | New test sections in `labs/run-tests.sh`; use `birdc` CLI inside container |
| INTOP-03 | Integration tests verify route refresh works with FRR `clear bgp soft` | New test in `labs/run-tests.sh`; `vtysh_cmd frr-1 "clear bgp * soft in"` then verify re-advertisement |
</phase_requirements>

---

## Summary

Phase 12 completes the BGP production readiness milestone. It spans four technical areas: (1) Route Refresh lifecycle per RFC 2918 and RFC 7313, (2) MRAI timer enforcement per peer, (3) Extended and Large Community match/set in route maps, and (4) BIRD interop validation in Containerlab.

The codebase provides strong foundations. `peer_supports_route_refresh` already exists on `PeerInfo` from Phase 11. `PathAttribute::ExtCommunity(Vec<[u8;8]>)` and `PathAttribute::LargeCommunity(Vec<LargeCommunity>)` are already parsed and stored. The route map engine in `src/policy/route_map.rs` has a clear pattern for adding match/set variants. The RibManager's `send_outbound_updates()` and `populate_adj_rib_out()` methods provide the hooks for MRAI batching and route refresh re-advertisement.

The main new protocol mechanic is adding `BgpMessage::RouteRefresh` with a 4-byte AFI/Res/SAFI payload (type code 5). MRAI requires a per-peer pending queue in RibManager and a Tokio timer. The BIRD interop piece requires adding a new node to the Containerlab topology using `ghcr.io/srl-labs/bird:2.13` (Linux kind, bind-mounted bird.conf).

**Primary recommendation:** Implement in four waves: (1) Route Refresh message handling + gRPC trigger, (2) MRAI batching, (3) Policy ExtCommunity/LargeCommunity, (4) BIRD topology + integration tests.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| tokio | 1.x (existing) | MRAI timer (`tokio::time::sleep_until`, `tokio::time::Instant`) | Already in use; async timer primitives are well-understood |
| tonic / prost | 0.14 (existing) | New `SoftReconfigIn` gRPC RPC | Already wired; proto-first workflow established |
| serde | 1.x (existing) | `mrai_interval` config field with `#[serde(default)]` | Existing PeerConfig pattern from Phase 11 |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| ghcr.io/srl-labs/bird | 2.13 | BIRD container for Containerlab | INTOP-01 — BIRD interop node |

**Installation / image pull:** `docker pull ghcr.io/srl-labs/bird:2.13` — happens automatically when `containerlab deploy` runs.

---

## Architecture Patterns

### Recommended Project Structure
No new directories needed. Changes are localized to existing files:
```
src/
├── bgp/
│   └── messages.rs         # Add BgpMessage::RouteRefresh variant + encode/decode
├── rib/
│   └── manager.rs          # MRAI queue, RouteRefreshRequest handling, re-advertisement
├── policy/
│   └── route_map.rs        # ExtCommunity/LargeCommunity match/set
├── config/
│   └── types.rs            # mrai_interval PeerConfig field; new MatchClause/SetAction variants
├── management/
│   ├── commands.rs         # SoftReconfigIn command variant
│   └── server.rs           # SoftReconfigIn gRPC handler
├── session.rs              # RouteRefresh message dispatch to RibManager; PeerCommand::SendRouteRefresh
proto/
└── openrouter.proto        # SoftReconfigIn RPC definition
labs/
├── topology.clab.yml       # Add bird-1 node + eth5 link
├── bird/
│   └── bird.conf           # BIRD BGP config peering with openrouter
└── run-tests.sh            # Route refresh + BIRD interop tests
```

### Pattern 1: RouteRefresh Message Type (RFC 2918)

**What:** New BGP message type code 5. Payload is 4 bytes: AFI (2 bytes, big-endian) + Reserved (1 byte, 0) + SAFI (1 byte). For IPv4 unicast: AFI=1, SAFI=1.

**Enhanced Route Refresh (RFC 7313):** The Reserved byte is reused as `subtype`. Subtype 0 = normal refresh, subtype 1 = BoRR (Beginning of Route Refresh), subtype 2 = EoRR (End of Route Refresh). This project does NOT advertise the Enhanced Route Refresh capability (code 70) per STATE.md decision, but DOES send BoRR/EoRR in the wire message when the standard route refresh capability (code 2) is negotiated.

**Example:**
```rust
// In src/bgp/messages.rs

const MSG_TYPE_ROUTE_REFRESH: u8 = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct RouteRefreshMessage {
    pub afi: u16,
    pub subtype: u8,   // RFC 7313: 0=normal, 1=BoRR, 2=EoRR; send as reserved=0 when Enhanced RR not negotiated
    pub safi: u8,
}

impl RouteRefreshMessage {
    pub fn ipv4_unicast() -> Self {
        Self { afi: 1, subtype: 0, safi: 1 }
    }
    pub fn borr() -> Self { Self { afi: 1, subtype: 1, safi: 1 } }
    pub fn eorr() -> Self { Self { afi: 1, subtype: 2, safi: 1 } }

    pub fn encode(&self) -> Vec<u8> {
        vec![
            (self.afi >> 8) as u8,
            (self.afi & 0xFF) as u8,
            self.subtype,   // RFC 7313 reuse of reserved byte
            self.safi,
        ]
    }

    pub fn decode(data: &[u8]) -> Result<Self, BgpMessageError> {
        if data.len() < 4 { return Err(BgpMessageError::Truncated); }
        Ok(Self {
            afi: u16::from_be_bytes([data[0], data[1]]),
            subtype: data[2],
            safi: data[3],
        })
    }
}

// Add to BgpMessage enum:
// RouteRefresh(RouteRefreshMessage),
// Add to BgpMessage::encode() match arm:
//   BgpMessage::RouteRefresh(msg) => (MSG_TYPE_ROUTE_REFRESH, msg.encode()),
// Add to BgpMessage::decode():
//   MSG_TYPE_ROUTE_REFRESH => Ok(BgpMessage::RouteRefresh(RouteRefreshMessage::decode(payload)?)),
```

### Pattern 2: End-of-RIB Marker (RFC 4724 §2)

**What:** An UPDATE with empty withdrawn routes, empty path attributes, and empty NLRI. This is NOT a new message type — it reuses UPDATE (type 2). The existing `encode_update` with an empty `ParsedUpdate` produces the correct bytes.

```rust
// In RibManager — send End-of-RIB after re-advertising full Adj-RIB-Out:
fn send_end_of_rib(&self, peer_addr: SocketAddr) {
    if let Some(sender) = self.peer_senders.get(&peer_addr) {
        let eor = ParsedUpdate { withdrawn: vec![], attributes: vec![], nlri: vec![] };
        let buf = encode_update(&eor);
        let _ = sender.try_send(PeerCommand::SendUpdate(BgpMessage::Update(buf)));
    }
}
```

### Pattern 3: Route Refresh Receive — Re-advertise Adj-RIB-Out

**What:** When session.rs receives `BgpMessage::RouteRefresh`, it sends `RibCommand::RouteRefreshReceived { peer }` to RibManager. RibManager re-sends all routes in Adj-RIB-Out for that peer, prefixed by BoRR and suffixed by EoRR + End-of-RIB.

**New RibCommand variant:**
```rust
RouteRefreshReceived { peer: SocketAddr },
```

**New PeerCommand variant (for session.rs to send RR to peer):**
```rust
// Already: PeerCommand::SendUpdate(BgpMessage)
// BgpMessage::RouteRefresh covers this — no new PeerCommand variant needed
```

**RibManager handler:**
```rust
fn handle_route_refresh_received(&self, peer: SocketAddr) {
    if let Some(sender) = self.peer_senders.get(&peer) {
        // 1. Send BoRR (RFC 7313 §3)
        let borr = BgpMessage::RouteRefresh(RouteRefreshMessage::borr());
        let _ = sender.try_send(PeerCommand::SendUpdate(borr));
        // 2. Re-send full Adj-RIB-Out for this peer
        // ... encode and send all routes ...
        // 3. Send EoRR (RFC 7313 §3)
        let eorr = BgpMessage::RouteRefresh(RouteRefreshMessage::eorr());
        let _ = sender.try_send(PeerCommand::SendUpdate(eorr));
        // 4. Send End-of-RIB UPDATE (RFC 4724)
        self.send_end_of_rib(peer);
    }
}
```

**CRITICAL:** BoRR/EoRR are sent even though we do NOT advertise Enhanced Route Refresh capability (code 70). STATE.md says don't advertise capability code 70 (FRR bug #16126), but sending BoRR/EoRR markers is safe and beneficial — peers that don't understand them treat them as a normal route refresh (subtype byte is the "reserved" field they ignore per RFC 2918).

### Pattern 4: Route Refresh Send (gRPC soft-reconfig-in)

**What:** gRPC `SoftReconfigIn { peer: String }` triggers sending a `BgpMessage::RouteRefresh` to the peer if `peer_supports_route_refresh` is true. Does NOT tear down the session.

**Flow:**
1. proto: new `rpc SoftReconfigIn(SoftReconfigInRequest) returns (SoftReconfigInResponse)`
2. `ManagementCommand::SoftReconfigIn { peer_addr, reply_tx }`
3. Router coordinator relays to `RibCommand::SoftReconfigIn { peer_addr, reply_tx }`
4. RibManager checks `peer_capabilities[peer_addr].peer_supports_route_refresh`, sends `BgpMessage::RouteRefresh(RouteRefreshMessage::ipv4_unicast())` via `peer_senders`

### Pattern 5: MRAI Timer (RFC 4271 §9.2.1.1)

**What:** Per-peer pending UPDATE queue. Instead of calling `send_outbound_updates()` immediately on every Loc-RIB change, the MRAI batches changes. Implementation: per-session MRAI (not per-prefix out-delay) — simpler and more predictable.

**Config field (PeerConfig):**
```rust
/// Min Route Advertisement Interval in seconds (RFC 4271 §9.2.1.1).
/// Default: 30s for eBGP, 5s for iBGP.
/// Serde default is set to 0 (meaning "use RFC default") and computed at startup.
#[serde(default)]
pub mrai_interval: Option<u64>,  // None = use RFC default
```

**RibManager state:**
```rust
// In RibManager:
mrai_pending: HashMap<SocketAddr, bool>,   // true = outbound update pending
mrai_timers: HashMap<SocketAddr, tokio::time::Instant>,  // last flush time per peer
```

**The simplest correct approach** — per-session coalescing with a last-sent timestamp:
1. When Loc-RIB changes for peer P: mark `mrai_pending[P] = true`
2. Check elapsed since `mrai_timers[P]`: if >= MRAI interval, flush immediately and reset timer
3. If not elapsed: schedule wake-up at `mrai_timers[P] + interval`
4. On timer wake-up: flush all pending updates for expired peers

**For RibManager's async `run()` loop**, use `tokio::select!` with a `tokio::time::sleep_until` waking at the earliest pending MRAI expiry.

### Pattern 6: ExtCommunity Match/Set in Route Maps

**What:** `PathAttribute::ExtCommunity` is stored as `Vec<[u8; 8]>`. Phase 10 decision: opaque bytes, type interpretation deferred to Phase 12.

**Match — type/subtype matching:**
RFC 4360 §2: byte[0] is the type byte, byte[1] is the sub-type. For matching "type=0x00 subtype=0x02" (route-target for AS-specific):
```rust
// config/types.rs — new MatchClause variant:
ExtCommunity { type_byte: u8, subtype_byte: u8, value_bytes: Option<[u8; 6]> }
// None value_bytes = match any value with this type/subtype

// route_map.rs match logic:
MatchClause::ExtCommunity { type_byte, subtype_byte, value_bytes } => {
    route.attributes.iter().any(|attr| {
        if let PathAttribute::ExtCommunity(communities) = attr {
            communities.iter().any(|ec| {
                ec[0] == *type_byte && ec[1] == *subtype_byte &&
                value_bytes.map_or(true, |v| &ec[2..] == &v)
            })
        } else { false }
    })
}
```

**Set — replace/add:**
```rust
// config/types.rs — new SetAction variants:
ExtCommunityReplace { values: Vec<[u8; 8]> },
ExtCommunityAdd     { values: Vec<[u8; 8]> },
```

**TOML deserialization for `[u8; 8]`:** Serde does not natively support fixed-size byte arrays in TOML. Use a wrapper type with a custom deserializer that accepts a hex string like `"0002:65001:100"` or a u64. Simplest: accept as a `String` in TOML and parse in a custom deserializer, or represent as `Vec<u8>` and validate length.

**Recommended:** Represent ExtCommunity values in TOML as hex strings `"0002000000fde800000064"` (22 hex chars = 11 bytes — wait, 8 bytes = 16 hex chars). Use a newtype `ExtCommunityValue([u8; 8])` with a custom `Deserialize` that parses a 16-char hex string. This is the cleanest approach.

### Pattern 7: LargeCommunity Match/Set in Route Maps

**What:** `LargeCommunity { global_admin: u32, local_data_1: u32, local_data_2: u32 }` — already a typed struct. Matching is straightforward field comparison.

```rust
// config/types.rs — new MatchClause variant:
LargeCommunity { global_admin: u32, local_data_1: Option<u32>, local_data_2: Option<u32> }
// None fields = wildcard (match any value)

// route_map.rs match logic:
MatchClause::LargeCommunity { global_admin, local_data_1, local_data_2 } => {
    route.attributes.iter().any(|attr| {
        if let PathAttribute::LargeCommunity(lcs) = attr {
            lcs.iter().any(|lc| {
                lc.global_admin == *global_admin &&
                local_data_1.map_or(true, |v| lc.local_data_1 == v) &&
                local_data_2.map_or(true, |v| lc.local_data_2 == v)
            })
        } else { false }
    })
}
```

**SetAction variants:**
```rust
LargeCommunityReplace { values: Vec<LargeCommunityValue> },
LargeCommunityAdd     { values: Vec<LargeCommunityValue> },
LargeCommunityRemove  { values: Vec<LargeCommunityValue> },
```
Where `LargeCommunityValue` is `{ global_admin: u32, local_data_1: u32, local_data_2: u32 }` — same fields as `LargeCommunity` but with Deserialize for TOML config.

### Pattern 8: BIRD in Containerlab

**Image:** `ghcr.io/srl-labs/bird:2.13` (Linux kind — same as FRR nodes in this topology).

**Topology addition:**
```yaml
# topology.clab.yml addition:
bird-1:
  kind: linux
  image: ghcr.io/srl-labs/bird:2.13
  binds:
    - ./bird/bird.conf:/etc/bird/bird.conf:ro
  exec:
    - ip addr add 10.0.0.17/30 dev eth1
    - ip link set eth1 up
    - birdc configure

links:
  - endpoints: ["openrouter:eth5", "bird-1:eth1"]
```

**bird.conf minimal BGP config:**
```
log syslog all;
router id 10.0.0.17;

protocol device {}
protocol direct { ipv4; }

protocol bgp openrouter {
    local 10.0.0.17 as 65005;
    neighbor 10.0.0.18 as 65000;
    hold time 30;
    ipv4 {
        import all;
        export all;
    };
}
```

Note: BIRD starts BIRD daemon via entry point; `birdc configure` in exec may not be needed if bird.conf is in the standard location. The image uses `/etc/bird/bird.conf` as the config path.

**BIRD CLI for integration tests:**
```bash
# Inside BIRD container:
birdc show protocols         # check session state
birdc show route             # show RIB
birdc show bfd sessions      # (not needed)
```

**FRR `clear bgp soft in` for route refresh test:**
```bash
vtysh -c "clear bgp * soft in"   # triggers ROUTE-REFRESH toward openrouter
```

### Anti-Patterns to Avoid

- **Sending ROUTE-REFRESH without checking capability:** Always check `peer_supports_route_refresh` from `PeerInfo` before sending. Sending to a non-capable peer causes a NOTIFICATION.
- **Advertising Enhanced Route Refresh capability (code 70):** STATE.md explicitly forbids this — FRR bug #16126. Do NOT add `Capability::EnhancedRouteRefresh` to the OPEN. Send BoRR/EoRR markers anyway (the subtype byte is the RFC 2918 "reserved" byte that receivers ignore if they don't understand ERR).
- **Applying MRAI to withdrawals:** RFC 4271 §9.2.1.1 says MRAI applies to announcements only, not withdrawals. Withdrawals MUST be sent immediately to avoid black-holing traffic.
- **Blocking the RibManager event loop during re-advertisement:** Use `try_send` on peer channels (already the pattern in `send_outbound_updates()`). Do not await on channel sends in the synchronous `handle_*` methods.
- **Hand-rolling ExtCommunity type parsing:** RFC 4360 defines a complex type registry. For this phase, only match on raw type/subtype bytes — do not build a full type name resolver. The planner can expose the 8-byte value as opaque and let users specify type/subtype numerically.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| MRAI timer scheduling | Custom timer wheel | `tokio::time::sleep_until` + `Instant` arithmetic | Tokio's timer is correct and efficient; per-peer coalescing fits the existing async loop |
| ExtCommunity type resolution | RFC 4360 type registry parser | Raw u8 type/subtype matching | Type registry has 100+ entries; only matching matters for policy, not display |
| BIRD container | Custom Dockerfile | `ghcr.io/srl-labs/bird:2.13` | Already used in Containerlab peering lab examples; tested with Containerlab |
| TOML hex deserialization | Hand-written parser | Custom `Deserialize` impl with `from_str` | 10 lines with a hex-decode function; no external crate needed |

---

## Common Pitfalls

### Pitfall 1: Forgetting to Skip MRAI for Withdrawals
**What goes wrong:** Withdrawn prefixes wait for the MRAI timer before being sent to peers, causing traffic black-holing during the MRAI window.
**Why it happens:** Treating all outbound changes uniformly.
**How to avoid:** Maintain separate `pending_withdrawals: HashMap<SocketAddr, Vec<Ipv4Network>>` that bypasses the MRAI queue and is sent immediately via the existing `try_send` path.
**Warning signs:** Integration test where a prefix is withdrawn but still reachable for 30 seconds.

### Pitfall 2: Re-Advertisement Order for Route Refresh
**What goes wrong:** Sending EoRR before End-of-RIB UPDATE, or omitting either marker.
**Why it happens:** Mixing up RFC 7313 EoRR (which is a ROUTE-REFRESH message subtype=2) and RFC 4724 End-of-RIB (which is an UPDATE message with empty fields).
**How to avoid:** Send sequence: BoRR → UPDATEs → EoRR → End-of-RIB UPDATE. EoRR and End-of-RIB are distinct messages.
**Warning signs:** FRR logs showing stale routes not cleared after route refresh.

### Pitfall 3: BIRD Route Refresh Negotiation
**What goes wrong:** BIRD peer sends ROUTE-REFRESH but we ignore it because of a misparse or missing dispatch.
**Why it happens:** The `msg_to_event` function in `session.rs` only handles Open/Keepalive/Update/Notification — RouteRefresh is a fifth message type that falls through to `BgpMessageError::UnknownType`.
**How to avoid:** Add `BgpMessage::RouteRefresh` handling before the `msg_to_event` fallback in the session receive loop.
**Warning signs:** BIRD session drops to Idle, or BIRD shows "Unexpected message" in logs.

### Pitfall 4: BIRD bird.conf Configuration Errors
**What goes wrong:** BIRD rejects configuration and fails to start, causing session never to come up.
**Why it happens:** BIRD 2.x config syntax differs significantly from BIRD 1.x; BIRD 2.x requires explicit `ipv4 { ... }` blocks inside BGP protocol.
**How to avoid:** Use BIRD 2.x syntax (as shown in Pattern 8). Verify with `docker exec clab-...-bird-1 birdc show protocols` after deploy.
**Warning signs:** `docker logs clab-...-bird-1` shows `bird: /etc/bird/bird.conf:N: syntax error`.

### Pitfall 5: MRAI Timer and Async Loop Interaction
**What goes wrong:** The RibManager `run()` loop blocks on `self.rx.recv().await` and never wakes up to flush MRAI-pending updates even after the timer expires.
**Why it happens:** `recv()` only unblocks when a command arrives, not when a timer fires.
**How to avoid:** Use `tokio::select!` in the run loop:
```rust
tokio::select! {
    cmd = self.rx.recv() => { /* handle command */ }
    _ = next_mrai_sleep() => { self.flush_mrai_pending(); }
}
```
Where `next_mrai_sleep()` returns a future that sleeps until the earliest pending MRAI expiry.
**Warning signs:** Updates are never sent after a rapid route change burst.

### Pitfall 6: ExtCommunity TOML Deserialization
**What goes wrong:** `serde` cannot deserialize `[u8; 8]` from TOML natively — TOML arrays map to `Vec<T>`, not `[T; N]`.
**Why it happens:** Fixed-size arrays require a custom deserializer in serde.
**How to avoid:** Wrap the 8-byte value in a newtype `struct ExtCommunityValue([u8; 8])` with a custom `Deserialize` that accepts either a hex string `"0002000000fde80064"` (16 hex chars) or a u64. Keep it simple: hex string is the most human-readable.

---

## Code Examples

### Verified Pattern: BgpMessage Extension (existing pattern from messages.rs)

The existing pattern for adding a new message type:
```rust
// src/bgp/messages.rs — extend enum and match arms

// Add to BgpMessage enum:
RouteRefresh(RouteRefreshMessage),

// Add to encode():
BgpMessage::RouteRefresh(msg) => (MSG_TYPE_ROUTE_REFRESH, msg.encode()),

// Add to decode():
MSG_TYPE_ROUTE_REFRESH => Ok(BgpMessage::RouteRefresh(RouteRefreshMessage::decode(payload)?)),
```

### Verified Pattern: New RibCommand Variant (existing pattern from manager.rs)

```rust
// src/rib/manager.rs — extend RibCommand enum
pub enum RibCommand {
    // ... existing variants ...
    RouteRefreshReceived { peer: SocketAddr },
    SoftReconfigIn {
        peer_addr: SocketAddr,
        reply_tx: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
}
```

### Verified Pattern: MatchClause Extension (existing pattern from config/types.rs)

```rust
// config/types.rs — existing pattern for MatchClause
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MatchClause {
    PrefixList { name: String },
    Community { value: u32 },
    AsPathContains { substring: String },
    // NEW:
    ExtCommunity { type_byte: u8, subtype_byte: u8 },
    LargeCommunity { global_admin: u32, local_data_1: Option<u32>, local_data_2: Option<u32> },
}
```

### Verified Pattern: SetAction Extension (existing pattern from config/types.rs)

```rust
// config/types.rs — existing pattern for SetAction
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SetAction {
    // ... existing variants ...
    // NEW:
    ExtCommunityReplace { values: Vec<ExtCommunityHex> },
    ExtCommunityAdd     { values: Vec<ExtCommunityHex> },
    LargeCommunityReplace { values: Vec<LargeCommunityConfig> },
    LargeCommunityAdd     { values: Vec<LargeCommunityConfig> },
    LargeCommunityRemove  { values: Vec<LargeCommunityConfig> },
}

// Support types for TOML deserialization:
#[derive(Debug, Clone, Deserialize)]
pub struct LargeCommunityConfig {
    pub global_admin: u32,
    pub local_data_1: u32,
    pub local_data_2: u32,
}
```

### Verified Pattern: serde Default for New PeerConfig Field

```rust
// config/types.rs — following Phase 11 pattern
#[derive(Debug, Clone, Deserialize)]
pub struct PeerConfig {
    // ... existing fields ...
    /// MRAI in seconds. None = RFC default (30s eBGP, 5s iBGP).
    #[serde(default)]
    pub mrai_interval: Option<u64>,
}
```

### Verified Pattern: session.rs RouteRefresh Dispatch

Looking at the existing `session.rs` structure, the receive loop handles messages and dispatches to the RibManager. The RouteRefresh case needs to be caught before `msg_to_event`:

```rust
// In the session receive loop (peer_session_task):
BgpMessage::RouteRefresh(rr) => {
    // Dispatch to RibManager — do not feed to FSM
    let _ = rib_tx.send(RibCommand::RouteRefreshReceived { peer: peer_addr }).await;
}
// Other messages: feed to FSM via msg_to_event
```

### BIRD 2.x bird.conf Template

```
# BIRD 2.x configuration for OpenRouter interop testing
log syslog all;
router id 10.0.0.17;
define OPENROUTER_AS = 65000;
define MY_AS = 65005;
define MY_PREFIX = 10.105.0.0/24;

protocol device { }

protocol static {
    route MY_PREFIX blackhole;
    ipv4;
}

filter export_to_openrouter {
    if net = MY_PREFIX then accept;
    reject;
}

protocol bgp openrouter_peer {
    local 10.0.0.17 as MY_AS;
    neighbor 10.0.0.18 as OPENROUTER_AS;
    hold time 30;
    keepalive time 10;

    ipv4 {
        import all;
        export filter export_to_openrouter;
    };
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| BIRD 1.x syntax (`neighbor X;` at top level) | BIRD 2.x (`protocol bgp { neighbor X; ipv4 { ... }; }`) | BIRD 2.0 (2019) | BIRD 2.x required for ghcr.io/srl-labs/bird:2.13 |
| Per-prefix MRAI (out-delay) | Per-session MRAI (batch all pending) | RFC 4271 allows both | Per-session is simpler and avoids head-of-line blocking |
| ExtCommunity stored as raw bytes | ExtCommunity with type/subtype parsing for policy | Phase 12 (this phase) | Enables route map filtering on RT/RO communities |

**Decisions from STATE.md to honor:**
- Do NOT advertise Enhanced Route Refresh capability (code 70) — FRR bug #16126
- Do NOT advertise Graceful Restart capability — stale route retention risk
- Phase 11 decision: `peer_capabilities` in RibManager is for outbound encoding only; add separate tracking for Route Refresh gating

---

## Open Questions

1. **MRAI for iBGP peers: should it be 0 or 5s by default?**
   - What we know: RFC 4271 §9.2.1.1 suggests 0 for iBGP (MRAI=0 means send immediately). The CONTEXT.md says "default 30s eBGP / 5s iBGP".
   - What's unclear: Whether 5s iBGP MRAI matches real-world expectations (some implementations use 0 for iBGP).
   - Recommendation: Use 5s as specified in CONTEXT.md; make it configurable so it can be set to 0.

2. **BIRD container start-up command**
   - What we know: `ghcr.io/srl-labs/bird:2.13` is used in Containerlab examples with Linux kind. The config path is `/etc/bird/bird.conf`.
   - What's unclear: Whether the entrypoint starts bird automatically or needs explicit `exec` command.
   - Recommendation: Attempt without `exec` first; if BIRD doesn't start, add `exec: ["bird", "-c", "/etc/bird/bird.conf", "-f"]`.

3. **BIRD route refresh capability code**
   - What we know: BIRD 2.x supports Route Refresh capability (code 2) by default. It should interoperate with RFC 2918.
   - What's unclear: Whether BIRD 2.13 sends BoRR/EoRR automatically when it detects Enhanced Route Refresh capability (code 70) from a peer.
   - Recommendation: Since we don't advertise code 70, BIRD will use standard refresh (subtype=0 only). This is safe.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`cargo test`) + bash integration tests |
| Config file | `Cargo.toml` (dev-dependencies: tokio test-util, mockall) |
| Quick run command | `cargo test` |
| Full suite command | `cargo test && sudo bash labs/run-tests.sh` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| RFRSH-01 | Incoming RouteRefresh triggers Adj-RIB-Out re-advertisement | unit | `cargo test --lib route_refresh` | ❌ Wave 0 |
| RFRSH-02 | End-of-RIB sent after re-advertisement | unit | `cargo test --lib end_of_rib` | ❌ Wave 0 |
| RFRSH-03 | RouteRefresh send gated on capability | unit | `cargo test --lib route_refresh_capability_gate` | ❌ Wave 0 |
| RFRSH-04 | gRPC SoftReconfigIn triggers RouteRefresh | unit | `cargo test --lib soft_reconfig_in` | ❌ Wave 0 |
| RFRSH-05 | BoRR/EoRR markers sent before/after re-advertisement | unit | `cargo test --lib borr_eorr` | ❌ Wave 0 |
| RFRSH-06 | MRAI default values (30s eBGP, 5s iBGP) from config | unit | `cargo test --lib mrai_default` | ❌ Wave 0 |
| RFRSH-07 | Rapid route changes are batched, not sent immediately | unit | `cargo test --lib mrai_batching` | ❌ Wave 0 |
| POL-01 | MatchClause::ExtCommunity matches on type/subtype | unit | `cargo test --lib ext_community_match` | ❌ Wave 0 |
| POL-02 | SetAction::ExtCommunityReplace/Add modifies route | unit | `cargo test --lib ext_community_set` | ❌ Wave 0 |
| POL-03 | MatchClause::LargeCommunity matches on global_admin/local_data | unit | `cargo test --lib large_community_match` | ❌ Wave 0 |
| POL-04 | SetAction::LargeCommunityReplace/Add modifies route | unit | `cargo test --lib large_community_set` | ❌ Wave 0 |
| INTOP-01 | BIRD peer in Containerlab reaches Established | integration | `sudo bash labs/run-tests.sh` | ❌ Wave 0 |
| INTOP-02 | Attribute pass-through verified with FRR and BIRD | integration | `sudo bash labs/run-tests.sh` | ❌ Wave 0 |
| INTOP-03 | Route refresh verified with FRR `clear bgp soft` | integration | `sudo bash labs/run-tests.sh` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test`
- **Per wave merge:** `cargo test && cargo clippy -- -D warnings`
- **Phase gate:** `cargo test && sudo bash labs/run-tests.sh` — full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] Unit tests for `RouteRefreshMessage::encode`/`decode` in `src/bgp/messages.rs`
- [ ] Unit tests for `RibManager::handle_route_refresh_received` covering BoRR/EoRR/EoR sequence
- [ ] Unit tests for MRAI batching in `src/rib/manager.rs`
- [ ] Unit tests for `MatchClause::ExtCommunity` and `SetAction::ExtCommunityReplace/Add` in `src/policy/route_map.rs`
- [ ] Unit tests for `MatchClause::LargeCommunity` and `SetAction::LargeCommunityReplace/Add` in `src/policy/route_map.rs`
- [ ] `labs/bird/bird.conf` — BIRD 2.x config file
- [ ] `labs/bird/` directory — BIRD lab config directory
- [ ] Integration test sections in `labs/run-tests.sh` for INTOP-01/02/03

---

## Sources

### Primary (HIGH confidence)
- RFC 2918 wire format: [https://www.rfc-editor.org/rfc/rfc2918](https://www.rfc-editor.org/rfc/rfc2918) — type code 5, 4-byte AFI/Res/SAFI payload
- RFC 7313 Enhanced Route Refresh: [https://datatracker.ietf.org/doc/html/rfc7313](https://datatracker.ietf.org/doc/html/rfc7313) — BoRR=subtype1, EoRR=subtype2; capability code 70 (NOT advertised per STATE.md)
- BIRD docker image: `ghcr.io/srl-labs/bird:2.13` — confirmed by Containerlab peering lab documentation
- Containerlab Linux kind: [https://containerlab.dev/lab-examples/peering-lab/](https://containerlab.dev/lab-examples/peering-lab/) — BIRD runs as linux kind

### Secondary (MEDIUM confidence)
- BIRD 2.17.1 User's Guide: [https://bird.nic.cz/doc/bird-2.17.1.html](https://bird.nic.cz/doc/bird-2.17.1.html) — BGP protocol config syntax, extended/large community filter syntax
- MRAI per-session batching: Nokia BGP reference [https://infocenter.nokia.com/public/7750SR222R1A/topic/com.nokia.Unicast_Guide/min_route_adver-d497e9445.html](https://infocenter.nokia.com/public/7750SR222R1A/topic/com.nokia.Unicast_Guide/min_route_adver-d497e9445.html) — per-session vs per-prefix approaches

### Tertiary (LOW confidence)
- BIRD 3.x (2024): available but not used — 2.13 is the established Containerlab image; 3.x would require validating a different image

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — RFC specifications are definitive; existing codebase provides clear extension points
- Architecture: HIGH — code patterns are well-established from Phases 10-11; all integration points identified
- BIRD interop: MEDIUM — ghcr.io/srl-labs/bird:2.13 confirmed for Containerlab; exact start-up command to verify
- MRAI implementation: HIGH — per-session coalescing is the standard approach; Tokio timer primitives are well-understood
- Pitfalls: HIGH — identified from RFC reading, codebase analysis, and known FRR/BIRD behavioral differences

**Research date:** 2026-03-20
**Valid until:** 2026-04-20 (stable RFCs; BIRD image version may need refresh check)
