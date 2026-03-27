# Phase 28: Origin Security - Research

**Researched:** 2026-03-27
**Domain:** RPKI/ROV — RTR protocol (RFC 8210), origin validation (RFC 6811), per-peer policy
**Confidence:** HIGH

## Summary

Phase 28 adds RPKI Route Origin Validation (ROV) to the OpenRouter BGP speaker. The implementation
has three separable concerns: (1) a `ValidationState` type and `rpki_validity` field on `Route`/`RouteV6`
with a decision-process tiebreaker, (2) an `RpkiManager` actor that maintains a TCP connection to an
RTR cache (Routinator), populates a VRP table, and handles stale retention on disconnect, and (3)
re-validation on VRP delta, per-peer policy enforcement (`reject-invalid`), and gRPC/CLI observability.

The codebase already has `iptrie = "0.11"` in Cargo.toml and imports `ipnetwork = "0.20"`.
The iptrie crate uses `ipnet` types internally (`Ipv4Prefix`, `Ipv6Prefix`), not `ipnetwork` types, so
a thin conversion bridge is needed: `Ipv4Prefix::new(net.ip(), net.prefix())` from an `ipnetwork::Ipv4Network`.

RFC 8210 RTR v1 (and v0 fallback) wire format is hand-parseable in ~200 lines using `tokio-util` codec
already in the project. The VRP table stores `(prefix, max_length, origin_asn)` triples keyed by prefix.
RFC 6811 validation is a two-step trie lookup: first find all VRPs covering the route prefix, then
check whether any matching VRP covers the announced ASN within its max-length.

**Primary recommendation:** Implement as a standalone `src/rpki/` module with `RpkiManager` actor
(tokio mpsc pattern matching all existing actors) and integrate into `RibManager` via a shared
`Arc<RwLock<VrpTable>>` for validation lookups. Re-validate the Adj-RIB-In on VRP delta using a batch
scan — simpler than delta-driven and sufficient for the scale of a single RTR cache.

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — pure infrastructure phase. All implementation choices at Claude's discretion.

Key STATE.md decisions:
- Define ValidationState + Route::rpki_validity + decision-process tiebreaker BEFORE implementing RTR client
- RPKI VRP table lifetime independent of RTR connection state (stale retention per RFC 8210)
- RPKI re-validation trigger on VRP delta — batch vs. delta-driven design decision needed before RpkiManager

### Claude's Discretion
All implementation choices — pure infrastructure phase with RFC-defined behavior.
Use ROADMAP phase goal, success criteria, and codebase conventions.

### Deferred Ideas (OUT OF SCOPE)
None — infrastructure phase.
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| RPKI-01 | Router connects to external RPKI cache via RTR protocol (RFC 8210) over TCP | RTR codec, Reset Query, Cache Response PDU sequence |
| RPKI-02 | Router sends Reset Query on startup and Serial Query for incremental updates | PDU layouts documented; serial number tracking in RpkiManager state |
| RPKI-03 | Router maintains in-memory VRP table from received IPv4/IPv6 Prefix PDUs | iptrie `Ipv4RTrieMap`/`Ipv6RTrieMap` with Vec<VrpEntry> value |
| RPKI-04 | Router assigns Valid/Invalid/NotFound validation state to each route using VRP table lookup | RFC 6811 algorithm: cover check + max-length + ASN match |
| RPKI-05 | Router re-validates routes when VRP table changes | Batch scan of Adj-RIB-In on VRP End-of-Data; update rpki_validity in place |
| RPKI-06 | Router supports configurable RPKI policy per-peer (prefer-valid, reject-invalid) | `rpki_policy` field on `PeerConfig`; applied after `apply_inbound` in RibManager |
| RPKI-07 | Router retains stale VRP table during RTR cache reconnection (does not flush on disconnect) | `ConnectionState` enum in RpkiManager; VRP table persists across reconnects |
| RPKI-08 | Router exposes RPKI validation state via gRPC and CLI show commands | `show rpki` command; `rpki_validity` field in `RibEntry` proto; `GetRpkiState` management command |
</phase_requirements>

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| iptrie | 0.11.1 (already in Cargo.toml) | VRP prefix trie for longest-prefix-match lookups | Already present; purpose-built for IP routing tables |
| tokio-util | 0.7 (already in Cargo.toml) | Framed TCP codec for RTR PDU stream | Already present; codec pattern used throughout |
| tokio | 1 (already in Cargo.toml) | Actor task, TCP connection, timers | Already used everywhere |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| bytes | 1 (already in Cargo.toml) | BytesMut for PDU encoding/decoding | RTR codec encode/decode |
| std::sync::Arc + tokio::sync::RwLock | std/tokio | Shared VRP table across RibManager validation calls | Needed for RibManager to validate without owning VRP table |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| Arc<RwLock<VrpTable>> shared ref | mpsc channel query per validation | Per-route channel round-trip is O(n_routes) latency; shared read is better |
| iptrie | HashMap<prefix, Vec<VrpEntry>> | HashMap misses max-length semantics needing covering-prefix scan; trie is correct |
| batch re-validation on EoD | delta-driven per-VRP change | Delta-driven is more complex (need old→new diff); batch EoD scan is simpler and correct |

**Installation:** No new dependencies needed. All required crates are already in Cargo.toml.

**Version verification:** iptrie 0.11.1 confirmed in ~/.cargo/registry.

---

## Architecture Patterns

### Recommended Project Structure
```
src/
├── rpki/
│   ├── mod.rs           # pub use, module declarations
│   ├── types.rs         # ValidationState, VrpEntry, VrpTable, RpkiConnectionState
│   ├── codec.rs         # RTR PDU types, tokio_util::codec::{Decoder, Encoder}
│   └── manager.rs       # RpkiManager actor, RTR state machine, VRP table management
├── rib/
│   ├── types.rs         # Add rpki_validity: ValidationState to Route and RouteV6
│   └── manager.rs       # Add rpki policy gate after apply_inbound; add revalidation handler
├── decision/
│   └── select.rs        # Add step_rpki_validity tiebreaker (prefer-valid > notfound > invalid)
├── config/
│   └── types.rs         # Add rpki_policy: Option<RpkiPolicy> to PeerConfig; rpki_cache to RouterConfig
└── management/
    ├── commands.rs      # Add GetRpkiState command
    └── openrouter.proto # Add rpki_validity to RibEntry; add ShowRpki RPC + messages
```

### Pattern 1: ValidationState Type
**What:** Enum with three values matching RFC 6811 §2.
**When to use:** Stored on Route/RouteV6; compared in decision process; used in policy gate.
**Example:**
```rust
// Source: RFC 6811 §2
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValidationState {
    #[default]
    NotFound,
    Valid,
    Invalid,
}

impl ValidationState {
    /// Numeric preference for decision-process tiebreaker.
    /// Valid(2) > NotFound(1) > Invalid(0) — prefer more secure routes.
    pub fn preference(&self) -> u8 {
        match self {
            Self::Valid => 2,
            Self::NotFound => 1,
            Self::Invalid => 0,
        }
    }
}
```

### Pattern 2: VRP Table Design
**What:** Per-prefix trie storing all VRP entries covering that prefix.
The RFC 6811 algorithm needs ALL covering VRPs (not just the longest-match VRP) to determine
Valid/Invalid/NotFound. Therefore the trie value must be `Vec<VrpEntry>`.

**Key insight:** RPKI validation requires checking all VRPs that **cover** a route prefix
(VRP prefix is a prefix of the route prefix). The trie's longest-match `lookup()` only finds
the single most-specific match. For RFC 6811 compliance, the VRP table must store entries
per VRP prefix (not per route prefix), and validation must scan all covering VRPs.

**Correct approach:** Store VRPs keyed by their own prefix in the trie. For validation of a route,
walk all VRP prefixes that are prefixes of (cover) the route prefix. iptrie's `lookup()` gives
longest-match, but RFC 6811 needs all covering VRPs. Use a `HashMap<(IpNet, max_len, ASN), ()>`
parallel structure, or iterate with covering logic.

**Practical simplification:** Since we need all covering VRPs (not just LPM), use a flat
`Vec<VrpEntry>` for the VRP table. For a single RTR cache delivering at most ~200K VRPs,
a flat vec with linear scan per-route would be O(200K) per route. At 800K Loc-RIB entries
this is 1.6×10^11 operations — too slow.

**Correct efficient approach:** Store VRPs in a trie keyed by VRP prefix, value is Vec<VrpEntry>
(all VRPs with that exact prefix). For validation, iterate over all parent prefixes of the route
prefix (at most 32 for IPv4) and collect all covering VRPs from the trie.

```rust
// Source: RFC 6811 §2
pub struct VrpEntry {
    pub prefix_len: u8,      // VRP prefix length (already in the trie key)
    pub max_length: u8,       // maximum route prefix length that this VRP covers
    pub origin_asn: u32,
}

pub struct VrpTable {
    pub ipv4: Ipv4RTrieMap<Vec<VrpEntry>>,
    pub ipv6: Ipv6RTrieMap<Vec<VrpEntry>>,
}
```

However, this still requires scanning all parent prefixes. Given Routinator delivers ~450K IPv4
and ~50K IPv6 VRPs, and we only validate on Loc-RIB insertion + VRP delta events, the simpler
approach is workable:

**Recommended:** Use `HashMap<IpAddr_network_with_len, Vec<VrpEntry>>` keyed by
`(network_address_as_u32, prefix_len)`. For each route validation, scan at most 33 hash lookups
(one per possible covering prefix length 0..=route_prefix_len). This is O(32) per route, correct,
and avoids iptrie conversion complexity.

```rust
// VrpTable: keyed by (truncated_prefix_as_bytes, prefix_len) → list of VRPs at that prefix
pub struct VrpTable {
    // IPv4: key = (Ipv4Addr network, prefix_len)
    pub v4: HashMap<(Ipv4Addr, u8), Vec<VrpEntry>>,
    // IPv6: key = (Ipv6Addr network, prefix_len)
    pub v6: HashMap<(Ipv6Addr, u8), Vec<VrpEntry>>,
    pub serial: u32,
    pub session_id: u16,
}
```

Validation becomes:
```rust
fn validate_v4(table: &VrpTable, prefix: Ipv4Network, origin_asn: u32) -> ValidationState {
    let mut any_covering = false;
    for len in 0..=prefix.prefix() {
        let covering_net = mask_prefix_v4(prefix.ip(), len);
        if let Some(vrps) = table.v4.get(&(covering_net, len)) {
            for vrp in vrps {
                any_covering = true;
                if prefix.prefix() <= vrp.max_length && origin_asn == vrp.origin_asn {
                    return ValidationState::Valid;
                }
            }
        }
    }
    if any_covering { ValidationState::Invalid } else { ValidationState::NotFound }
}
```

### Pattern 3: RTR PDU Codec
**What:** tokio_util::codec Decoder/Encoder for the RTR binary protocol.
**When to use:** Wraps TCP stream; produces/consumes `RtrPdu` enum variants.

```rust
// Source: RFC 8210 §5
pub enum RtrPdu {
    ResetQuery,           // type 2
    SerialQuery { session_id: u16, serial: u32 },  // type 1
    CacheResponse { session_id: u16 },             // type 3
    Ipv4Prefix {
        flags: u8,
        prefix_len: u8,
        max_len: u8,
        prefix: std::net::Ipv4Addr,
        asn: u32,
    },                    // type 4
    Ipv6Prefix {
        flags: u8,
        prefix_len: u8,
        max_len: u8,
        prefix: std::net::Ipv6Addr,
        asn: u32,
    },                    // type 6
    EndOfData {
        session_id: u16,
        serial: u32,
        refresh_interval: u32,
        retry_interval: u32,
        expire_interval: u32,
    },                    // type 7
    CacheReset,           // type 8
    ErrorReport {
        error_code: u16,
        pdu_data: Vec<u8>,
        message: String,
    },                    // type 10
}
```

PDU header is always 8 bytes: `[version(1), type(1), session_id_or_reserved(2), length(4)]`.

**Important:** Flag byte `0x01` = ANNOUNCE, `0x00` = WITHDRAW on Prefix PDUs.
Withdrawals (flags=0) during incremental update remove VRPs from table.

### Pattern 4: RpkiManager Actor
**What:** Tokio task managing RTR TCP connection, VRP table, reconnection.
**When to use:** Spawned in `router.rs` alongside other actors; shares VRP table via Arc<RwLock>.

```rust
pub enum RpkiCommand {
    GetState {
        reply_tx: oneshot::Sender<RpkiState>,
    },
}

pub struct RpkiState {
    pub connection_state: String,  // "connected", "connecting", "disconnected"
    pub vrp_count: u32,
    pub session_id: u16,
    pub last_serial: u32,
    pub stale: bool,  // true when VRP table is from a previous connection
}

pub struct RpkiManager {
    cache_addr: String,          // "host:port" from config
    vrp_table: Arc<RwLock<VrpTable>>,
    rib_tx: mpsc::Sender<RibCommand>,  // to trigger re-validation
    rx: mpsc::Receiver<RpkiCommand>,
}
```

RTR state machine in `RpkiManager::run()`:
1. Connect to `cache_addr` TCP
2. Send Reset Query PDU
3. Receive Cache Response → record session_id
4. Receive Prefix PDUs → buffer in pending table
5. Receive EndOfData → swap pending into `vrp_table`, update serial, send `RibCommand::RpkiVrpUpdate` to RibManager
6. On disconnect → mark table as stale (`stale=true`), reconnect after `retry_interval`
7. On reconnect with same `session_id` → send Serial Query; on different session_id → send Reset Query

### Pattern 5: RibCommand::RpkiVrpUpdate
**What:** New RibCommand variant telling RibManager VRP table changed; triggers batch re-validation.
**When to use:** Sent by RpkiManager after EndOfData in Reset or Serial query response.

```rust
// In rib/manager.rs
pub enum RibCommand {
    // ... existing variants ...
    /// VRP table has been updated by RpkiManager. Re-validate all routes in Adj-RIB-In.
    RpkiVrpUpdate,
}
```

Re-validation in RibManager: iterate all Adj-RIB-In routes, call `validate()` against
`Arc<RwLock<VrpTable>>`, update `route.rpki_validity`, then re-run decision process for
affected prefixes.

### Pattern 6: Per-peer RPKI Policy Gate
**What:** After `apply_inbound` in RibManager, check RPKI policy before inserting into Adj-RIB-In.
**When to use:** Only when `PeerConfig::rpki_policy == Some(RpkiPolicy::RejectInvalid)`.

```rust
// In config/types.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RpkiPolicy {
    PreferValid,    // prefer-valid: validation state as tiebreaker only (default behavior)
    RejectInvalid,  // reject-invalid: drop routes with Invalid state before Adj-RIB-In
}

// In PeerConfig:
#[serde(default)]
pub rpki_policy: Option<RpkiPolicy>,
```

Integration point in `rib/manager.rs` (after line 696 in current code):
```rust
// Apply RPKI policy gate (RPKI-06)
let route = rpki_policy_gate(route, peer_config.rpki_policy, &vrp_table);
let route = match route {
    Some(r) => r,
    None => continue,
};
```

### Anti-Patterns to Avoid
- **Flushing VRP table on disconnect:** RFC 8210 §6 requires stale retention. Set `stale=true` flag; do NOT clear `vrp_table`.
- **Storing `rpki_validity` as PathAttribute:** It is not a BGP attribute; it is router-local state. Store as a direct field on `Route`/`RouteV6`.
- **Single VRP per prefix in trie:** Multiple VRPs can share the same origin prefix with different max_length or ASN. Value must be `Vec<VrpEntry>`.
- **Using iptrie `lookup()` alone for RFC 6811:** `lookup()` returns LPM; RFC 6811 requires scanning ALL covering VRPs (all prefix lengths from 0 to route prefix len). Use iterative parent-prefix lookups with HashMap.
- **Bypassing stale state on session_id change:** When reconnecting and session_id differs, send Reset Query (not Serial Query); treat as fresh session.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IP prefix storage | Custom hash map with mask arithmetic | `HashMap<(Ipv4Addr, u8), Vec<VrpEntry>>` | Straightforward, correct; no iptrie type mismatch |
| TCP framing | Manual byte buffer splitting | `tokio_util::codec::Framed` with custom Decoder | Already used in bgp/codec.rs; handles partial reads |
| Async TCP | Manual poll loops | `tokio::net::TcpStream` + tokio_util codec | Already the pattern throughout |
| Test Routinator instance | Actual Routinator process | Mock RTR server in tests (TcpListener + scripted PDU sequence) | Unit-testable without external daemon |

**Key insight:** The RTR protocol is simple enough (8 PDU types, fixed-length headers) to hand-parse with `bytes::Buf` traits, but wrapping in tokio_util Framed keeps it consistent with the existing BGP codec pattern.

---

## Common Pitfalls

### Pitfall 1: iptrie uses ipnet, project uses ipnetwork
**What goes wrong:** `Ipv4Prefix::from()` expects `ipnet::Ipv4Net`, not `ipnetwork::Ipv4Network`.
Calling `.into()` on an `ipnetwork::Ipv4Network` will not compile.
**Why it happens:** Two different IP network crates coexist in the Rust ecosystem.
**How to avoid:** Use `HashMap<(Ipv4Addr, u8), Vec<VrpEntry>>` approach (avoids iptrie entirely for VRP storage), OR write a bridge function:
```rust
fn ipv4net_to_prefix(net: ipnetwork::Ipv4Network) -> iptrie::Ipv4Prefix {
    iptrie::Ipv4Prefix::new(net.ip(), net.prefix()).expect("valid prefix")
}
```
**Warning signs:** `E0277: the trait bound ipnetwork::Ipv4Network: Into<iptrie::Ipv4Prefix> is not satisfied`.

### Pitfall 2: RFC 6811 requires ALL covering VRPs, not just longest-match
**What goes wrong:** Using iptrie `lookup()` (LPM) finds only the most-specific covering VRP,
potentially returning `NotFound` when a less-specific VRP would give `Valid`.
**Why it happens:** Misreading RFC 6811 §2 as LPM-based.
**How to avoid:** Scan from `prefix_len=0` to `route_prefix_len`, check each possible parent prefix.
**Warning signs:** Routes that should be Valid return NotFound; test with a VRP at /16 and route at /24.

### Pitfall 3: Serial number wraparound (u32 rollover)
**What goes wrong:** Serial number comparison with `>` fails at wraparound (2^32 → 0).
**Why it happens:** RFC 8210 §4 says serial numbers are "strictly increasing unsigned integers
which wrap from 2^32-1 to 0" — requires serial number arithmetic (like TCP sequence numbers).
**How to avoid:** Use modular comparison: `let ahead = serial_b.wrapping_sub(serial_a) < (1u32 << 31)`.
**Warning signs:** Router sends Serial Query with stale serial after cache restart.

### Pitfall 4: Route origin ASN extraction from AS_PATH
**What goes wrong:** Taking the FIRST AS in the AS_PATH as the origin, when RFC 6811 §2
specifies the LAST AS in the final AS_SEQUENCE segment.
**Why it happens:** `neighboring_as()` in Route returns the first (leftmost) AS, not the origin (rightmost).
**How to avoid:** Implement a dedicated `origin_as()` method that returns the last AS in the last AS_SEQUENCE.
**Warning signs:** Valid routes classified as Invalid because neighboring AS != origin AS.

### Pitfall 5: rpki_validity field breaks existing Route construction sites
**What goes wrong:** Adding `rpki_validity` to Route struct causes dozens of compile errors
at all Route { ... } construction sites throughout manager.rs and tests.
**Why it happens:** Rust requires all struct fields at construction.
**How to avoid:** Use `#[derive(Default)]` on `ValidationState` (NotFound is the natural default),
then add `rpki_validity: Default::default()` or rely on struct update syntax. Better: derive
Default on Route and use `Route { prefix, ..Default::default() }` pattern where possible.
OR add `#[serde(default)]` and use `rpki_validity: ValidationState::default()` at all 50+ construction sites.
**Warning signs:** Compile error cascade after adding the field.

### Pitfall 6: RpkiManager needs VrpTable shared with RibManager
**What goes wrong:** RpkiManager owns VrpTable exclusively; RibManager cannot read it for validation.
**Why it happens:** Standard ownership model doesn't allow two owners.
**How to avoid:** Wrap in `Arc<tokio::sync::RwLock<VrpTable>>`. Create in `router.rs`, clone Arc to
both RpkiManager and RibManager.
**Warning signs:** Borrow checker rejecting `rib_manager.vrp_table` when `rpki_manager.vrp_table` is moved.

### Pitfall 7: Re-validation on EoD must update Loc-RIB best paths
**What goes wrong:** Updating `rpki_validity` on Adj-RIB-In routes does not automatically update
Loc-RIB; the decision process must be re-run for each prefix where at least one candidate changed.
**Why it happens:** Loc-RIB caches the best-path result from a previous decision run.
**How to avoid:** After batch re-validation scan, call the same decision-process logic
(select_best → update loc_rib → send FIB sync) for all affected prefixes.

---

## Code Examples

Verified patterns from official sources:

### RTR Reset Query Encoding
```rust
// Source: RFC 8210 §5.4
// Reset Query: version=1, type=2, reserved=0, length=8
fn encode_reset_query(version: u8) -> Bytes {
    let mut buf = BytesMut::with_capacity(8);
    buf.put_u8(version);   // protocol version (0 or 1)
    buf.put_u8(2);         // PDU type = Reset Query
    buf.put_u16(0);        // reserved
    buf.put_u32(8);        // length
    buf.freeze()
}
```

### RTR PDU Decoder (header parsing)
```rust
// Source: RFC 8210 §5 — all PDUs share the same 8-byte header
impl Decoder for RtrCodec {
    type Item = RtrPdu;
    type Error = std::io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        if src.len() < 8 { return Ok(None); }  // need full header
        let length = u32::from_be_bytes([src[4], src[5], src[6], src[7]]) as usize;
        if src.len() < length { return Ok(None); }  // need full PDU
        let pdu = src.split_to(length);
        let version = pdu[0];
        let pdu_type = pdu[1];
        let field2 = u16::from_be_bytes([pdu[2], pdu[3]]);
        match pdu_type {
            3 => Ok(Some(RtrPdu::CacheResponse { session_id: field2 })),
            4 => { /* IPv4 Prefix — parse bytes 8..20 */ }
            6 => { /* IPv6 Prefix — parse bytes 8..32 */ }
            7 => { /* EndOfData — parse serial + intervals */ }
            8 => Ok(Some(RtrPdu::CacheReset)),
            _ => Ok(None), // unknown PDU type — ignore
        }
    }
}
```

### RFC 6811 Validation
```rust
// Source: RFC 6811 §2
pub fn validate_ipv4(
    table: &VrpTable,
    prefix: ipnetwork::Ipv4Network,
    origin_asn: u32,
) -> ValidationState {
    let route_ip = prefix.network();
    let route_len = prefix.prefix();
    let mut any_covering = false;

    for len in 0u8..=route_len {
        let mask = if len == 0 { 0u32 } else { u32::MAX << (32 - len) };
        let covering_net = Ipv4Addr::from(u32::from(route_ip) & mask);
        if let Some(vrps) = table.v4.get(&(covering_net, len)) {
            for vrp in vrps {
                any_covering = true;
                // RFC 6811 §2: match if route_len <= vrp.max_length AND asn matches
                if route_len <= vrp.max_length && origin_asn == vrp.origin_asn {
                    return ValidationState::Valid;
                }
            }
        }
    }
    if any_covering { ValidationState::Invalid } else { ValidationState::NotFound }
}
```

### Origin ASN Extraction (RFC 6811 §2)
```rust
// Source: RFC 6811 §2 — "the rightmost AS in the final segment"
// Note: existing Route::neighboring_as() returns FIRST (leftmost) AS — NOT correct for RPKI
pub fn origin_as(route: &Route) -> Option<u32> {
    let path = route.as_path()?;
    // Walk segments; last segment's last ASN is the origin
    let mut last_sequence_asns: Option<&Vec<u32>> = None;
    for segment in &path.0 {
        if let AsPathSegment::Sequence(asns) = segment {
            last_sequence_asns = Some(asns);
        }
    }
    last_sequence_asns?.last().copied()
}
```

### Decision-Process Tiebreaker (prefer-valid)
```rust
// Source: RFC 6811 §5 — prefer Valid over NotFound over Invalid
fn step_rpki_validity(a: &Route, b: &Route) -> Option<Ordering> {
    let pa = a.rpki_validity.preference();
    let pb = b.rpki_validity.preference();
    if pa != pb { Some(pa.cmp(&pb)) } else { None }
}
```

This step inserts after `step_ebgp_over_ibgp` and before `step_oldest_route` in `compare_routes`.

### Route Construction (adding rpki_validity field)
All existing `Route { ... }` construction sites need `rpki_validity: ValidationState::NotFound`.
The field derives Default (NotFound), so idiomatic addition is:
```rust
Route {
    prefix: *prefix,
    attributes: update.attributes.clone(),
    source: route_source.clone(),
    peer_info: peer_info.clone(),
    received_at: Instant::now(),
    is_stale: false,
    rpki_validity: ValidationState::NotFound,  // set after VRP lookup
}
```

### Integration into router.rs
```rust
// In router.rs Router::run()
let vrp_table: Arc<tokio::sync::RwLock<VrpTable>> = Arc::new(
    tokio::sync::RwLock::new(VrpTable::new())
);
// RpkiManager
if let Some(cache_addr) = &self.config.rpki_cache {
    let (rpki_tx, rpki_rx) = mpsc::channel::<RpkiCommand>(16);
    let rpki_manager = RpkiManager::new(
        cache_addr.clone(), Arc::clone(&vrp_table), rib_tx.clone(), rpki_rx
    );
    tokio::spawn(rpki_manager.run());
}
// Wire vrp_table into RibManager
let rib_manager = RibManager::new(rib_rx, self.config.clone(), Arc::clone(&vrp_table))
    .with_fib(fib_tx)
    .with_fib_v6(fib_tx_v6);
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| RTR v0 only (RFC 6810) | RTR v1 (RFC 8210) supersedes | 2017 | RTR v1 adds refresh/retry/expire intervals in EndOfData |
| Flush VRP table on disconnect | Stale retention (RFC 8210 §6) | RFC 8210 2017 | Routes keep last-known state; no flap on temporary disconnect |
| No decision-process integration | RPKI as tiebreaker after eBGP/iBGP | IETF 2012 | Consistent with RFC 6811 §5 recommendations |

**Deprecated/outdated:**
- RFC 6810 (RTR v0): Superseded by RFC 8210. v0 lacks refresh/retry/expire intervals in EndOfData. Implement v1; support v0 for compatibility (detect version from Cache Response).

---

## Open Questions

1. **RTR protocol version negotiation**
   - What we know: Routinator supports both v0 and v1. Client announces version in Reset Query header.
   - What's unclear: Should we hard-code v1 or probe? RFC 8210 says send v1; if cache sends v0 Error Report, fall back to v0.
   - Recommendation: Start with v1 (version=1 in all PDUs). If Error Report with error_code=4 (Unsupported Protocol Version) received, retry with v0. Keep it simple: implement v1 first, v0 fallback in Plan 28-02.

2. **Batch re-validation scope**
   - What we know: On VRP EoD, must re-validate all routes that may have changed state.
   - What's unclear: Only Loc-RIB routes, or full Adj-RIB-In candidates?
   - Recommendation: Re-validate ALL Adj-RIB-In routes (not just Loc-RIB) so that a previously-rejected Invalid route can become Valid and enter Loc-RIB. Then re-run decision process for all affected prefixes.

3. **`rpki_cache` config structure**
   - What we know: Need host:port for Routinator connection.
   - What's unclear: Should it be optional in RouterConfig (default off)?
   - Recommendation: `pub rpki_cache: Option<String>` in RouterConfig, default None. RPKI manager not spawned when None.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` + tokio `#[tokio::test]` |
| Config file | Cargo.toml `[dev-dependencies]` — tokio test-util, mockall |
| Quick run command | `cargo test -p openrouter --lib -- rpki` |
| Full suite command | `cargo test -p openrouter` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| RPKI-01 | RTR TCP connect + Reset Query sent | unit (mock TCP) | `cargo test -- rpki::manager::tests::test_reset_query_sent` | ❌ Wave 0 |
| RPKI-02 | Serial Query sent with correct serial | unit | `cargo test -- rpki::manager::tests::test_serial_query` | ❌ Wave 0 |
| RPKI-03 | IPv4/IPv6 Prefix PDUs populate VRP table | unit | `cargo test -- rpki::types::tests::test_vrp_insert` | ❌ Wave 0 |
| RPKI-04 | Valid/Invalid/NotFound assigned correctly | unit | `cargo test -- rpki::types::tests::test_validation_*` | ❌ Wave 0 |
| RPKI-05 | Re-validation updates rpki_validity on VRP change | unit (RibManager direct) | `cargo test -- rib::manager::tests::test_rpki_revalidation` | ❌ Wave 0 |
| RPKI-06 | reject-invalid drops Invalid routes before Adj-RIB-In | unit (RibManager direct) | `cargo test -- rib::manager::tests::test_rpki_reject_invalid` | ❌ Wave 0 |
| RPKI-07 | VRP table retained on disconnect (stale=true, not empty) | unit | `cargo test -- rpki::manager::tests::test_stale_retention` | ❌ Wave 0 |
| RPKI-08 | `show rpki` returns connection state + VRP count | unit (management) | `cargo test -- management::tests::test_show_rpki` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test -p openrouter --lib -- rpki`
- **Per wave merge:** `cargo test -p openrouter`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/rpki/mod.rs` — module skeleton
- [ ] `src/rpki/types.rs` — ValidationState, VrpEntry, VrpTable
- [ ] `src/rpki/codec.rs` — RtrPdu, Decoder/Encoder
- [ ] `src/rpki/manager.rs` — RpkiManager actor

*(All test coverage comes from inline `#[cfg(test)] mod tests` blocks within each new file.)*

---

## Sources

### Primary (HIGH confidence)
- RFC 8210 (datatracker.ietf.org) — full PDU layout for all 9 PDU types, section 5; stale retention §6
- RFC 6811 (datatracker.ietf.org) — full validation algorithm, Valid/Invalid/NotFound semantics §2; decision-process guidance §5
- iptrie 0.11.1 source (~/.cargo/registry) — confirmed API: `RTrieMap<K,V>::insert(k, v)`, `lookup(q) -> (&K, &V)`, `iter() -> (K, &V)`. Ipv4Prefix From<ipnet::Ipv4Net> only (not ipnetwork)
- Project source (src/rib/types.rs, src/decision/select.rs, src/rib/manager.rs, src/config/types.rs) — existing patterns confirmed

### Secondary (MEDIUM confidence)
- iptrie examples directory (lpm.rs, lookup.rs) — confirmed `insert(addr.into(), value)` and `lookup(&addr)` API patterns

### Tertiary (LOW confidence)
- None

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all deps already in Cargo.toml; iptrie API verified from source
- Architecture: HIGH — RFC PDU layouts verified; codebase patterns confirmed
- Pitfalls: HIGH — ipnetwork/ipnet mismatch verified from iptrie source; RFC 6811 covering-prefix requirement from RFC text

**Research date:** 2026-03-27
**Valid until:** 2026-04-27 (stable RFCs; iptrie 0.11.x API stable)
