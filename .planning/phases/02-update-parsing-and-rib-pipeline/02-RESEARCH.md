# Phase 2: UPDATE Parsing and RIB Pipeline - Research

**Researched:** 2026-03-19
**Domain:** BGP UPDATE message parsing, path attribute decoding, three-table RIB, 9-step path selection, Tokio actor pattern
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — this is a pure infrastructure phase. All implementation choices are at Claude's discretion.

### Claude's Discretion
All implementation choices are at Claude's discretion. Key architectural constraints from research:
- Use `iptrie` for RIB/FIB data structures (LC-Trie optimized for BGP table distribution)
- Three-table RIB model: Adj-RIB-In (per-peer raw), Loc-RIB (best-path), Adj-RIB-Out (per-peer outbound) — do NOT skip Adj-RIB-Out
- RIB manager as central Tokio actor task (not shared Mutex) — receives PeerEvent from all peers via typed mpsc channels
- Decision process as pure functions: `compare_routes(a, b) -> Ordering` — independently unit-testable
- RFC 7606: treat-as-withdraw for malformed optional-transitive attributes, session reset only for malformed well-known mandatory
- MED only compared within same neighboring AS (same first AS in AS_SEQUENCE)
- LOCAL_PREF only applies to iBGP routes (default 100 for eBGP)
- UPDATE packing: batch multiple NLRI with same path attributes into single UPDATE
- Build on Phase 1 types: extend `UpdateMessage` from opaque `Vec<u8>` to fully parsed attributes

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| RTE-01 | Parse UPDATE messages with all mandatory path attributes (ORIGIN, AS_PATH, NEXT_HOP) | RFC 4271 §4.3 wire format, nom combinators, bitflags for attribute flags |
| RTE-02 | Handle well-known discretionary attributes (LOCAL_PREF, ATOMIC_AGGREGATE) | RFC 4271 §5.1.5, §5.1.6; LOCAL_PREF iBGP-only scoping |
| RTE-03 | Handle optional attributes (MED, COMMUNITY, AGGREGATOR) | RFC 4271 §5.1.4, RFC 1997 communities; attribute flag bit 6 (optional) |
| RTE-04 | Implement RFC 7606 error handling (treat-as-withdraw, not session reset) | RFC 7606 attribute error table; four response types by attribute class |
| RTE-05 | Maintain three-table RIB (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) | iptrie 0.11.1 LC-Trie; per-peer keyed tables; RIB manager Tokio actor |
| RTE-06 | Implement full 9-step BGP path selection algorithm (RFC 4271 §9.1) | Pure `compare_routes(a, b) -> Ordering`; step ordering matters |
| RTE-07 | Correctly compare MED only within same neighboring AS | Same first AS in AS_SEQUENCE; skip MED step if different AS |
| RTE-08 | Generate UPDATE messages with proper NLRI packing | Batch NLRI with identical path attributes into single UPDATE; avoid UPDATE flood |
| RTE-09 | Handle BGP communities (RFC 1997) — match, set, propagate | 4-byte community value; COMMUNITY attribute type 8; well-known communities |
| TST-02 | Unit tests cover path selection algorithm (all 9 steps) | Pure functions enable isolated unit tests; each step needs own test |
| TST-03 | Unit tests cover UPDATE message parsing including malformed attributes | Fuzz harness; test truncated/malformed bytes; RFC 7606 treatment verification |
</phase_requirements>

---

## Summary

Phase 2 builds the intellectual core of BGP: parsing UPDATE messages from FRR, storing routes in the three-table RIB model (Adj-RIB-In, Loc-RIB, Adj-RIB-Out), selecting the best path via the full RFC 4271 §9.1 nine-step algorithm, and generating outbound UPDATEs. It extends Phase 1's opaque `BgpMessage::Update(Vec<u8>)` into a fully structured `ParsedUpdate` with typed path attributes. The phase wires a central RIB manager Tokio actor that receives `PeerEvent::UpdateReceived` from all peer session tasks.

The implementation is split into four natural sub-problems: (1) UPDATE wire parsing with RFC 7606 error handling, (2) the three-table RIB data structure, (3) the 9-step decision process as pure functions, and (4) outbound UPDATE generation with NLRI packing. Each sub-problem is independently unit-testable before the async wiring connects them. RFC 7606 error handling — treat-as-withdraw for malformed optional attributes, session reset only for malformed well-known mandatory — must be built into the parser from the first commit, not retrofitted.

The stack is locked from Phase 1 research: `nom` for attribute parsing, `bitflags` for the attribute flags byte, `iptrie` for the RIB trie data structures, and the established Tokio actor pattern for the RIB manager. No new dependencies are required except adding `iptrie` to Cargo.toml.

**Primary recommendation:** Implement in dependency order — parser first (no async), then RIB data structures (no async), then decision process (pure functions), then async actor wiring. All three lower layers should have complete unit test coverage before the actor layer is added.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| nom | 7.x | UPDATE path attribute parsing (attribute TLV loop) | Already in Cargo.toml; zero-copy binary parsing; combinator style matches attribute TLV structure exactly |
| bitflags | 2.x | Path attribute flags byte (optional, transitive, partial, extended-length) | Already in Cargo.toml; maps 1:1 to RFC 4271 §4.3 flags byte definition |
| bytes | 1.x | Zero-copy byte buffer for parsing and UPDATE encoding | Already in Cargo.toml; works with nom and codec layer |
| iptrie | 0.11.1 | RIB trie data structure for Adj-RIB-In, Loc-RIB, Adj-RIB-Out | LC-Trie optimized for real BGP table prefix distribution; Jan 2026, actively maintained |
| tokio | 1.x | RIB manager as Tokio actor task with mpsc channels | Already in use for all peer session tasks |
| thiserror | 2.x | Typed parse errors (`UpdateParseError`) for protocol code | Already in Cargo.toml; enables `?` propagation in parser |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| ipnetwork | 0.20.x | `Ipv4Network` type for NLRI prefixes and NEXT_HOP | Prefix representation in all RIB tables; NOT yet in Cargo.toml — must add |
| tokio mpsc | (tokio) | Channel from peer session tasks to RIB manager | Already used for PeerEvent; RIB manager is the consumer |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| iptrie | prefix-trie | prefix-trie is Holo's actual choice and has a clean API; for lab scale both work; iptrie has better LC-Trie performance at BGP table scale |
| nom | manual indexing | Manual indexing is more verbose and error-prone for nested TLV structures; nom composability is worth it for nested AS_PATH segment parsing |

**Installation — add to Cargo.toml:**
```toml
iptrie = "0.11"
ipnetwork = "0.20"
```

**Version verification:** iptrie 0.11.1 confirmed Jan 2026 via lib.rs. ipnetwork 0.20.x is the long-standing stable version confirmed in Holo's Cargo.toml. Both are currently available on crates.io.

---

## Architecture Patterns

### Recommended Module Structure

```
src/
├── bgp/
│   ├── messages.rs          # Extend BgpMessage::Update to carry ParsedUpdate
│   ├── update.rs            # UPDATE wire parsing, RFC 7606 error handling
│   ├── attributes.rs        # PathAttribute enum + typed attribute structs
│   ├── codec.rs             # BgpCodec (existing, no change)
│   ├── fsm.rs               # FSM (existing, UpdateMsg event already defined)
│   └── capabilities.rs      # (existing)
├── rib/
│   ├── mod.rs               # pub use
│   ├── types.rs             # Route, RouteSource (eBGP/iBGP), PeerInfo
│   ├── adj_rib_in.rs        # Adj-RIB-In: per-peer raw received routes
│   ├── loc_rib.rs           # Loc-RIB: best-path per prefix
│   ├── adj_rib_out.rs       # Adj-RIB-Out: per-peer to-advertise routes
│   └── manager.rs           # RibManager Tokio actor task
├── decision/
│   ├── mod.rs               # pub use
│   └── select.rs            # compare_routes(a, b) -> Ordering; 9-step algorithm
├── session.rs               # Extend PeerEvent::UpdateReceived with ParsedUpdate
└── peer_manager.rs          # (existing)
```

### Pattern 1: Path Attribute TLV Parsing with RFC 7606 Error Handling

The UPDATE message body is a sequence of attribute TLVs after the withdrawn-routes NLRI. Each attribute has a flags byte, type code, length (1 or 2 bytes), and value. The parser loops attributes and dispatches by type code.

RFC 7606 defines four error responses by attribute class:
- **Well-known mandatory** (ORIGIN, AS_PATH, NEXT_HOP): session reset with UPDATE Error NOTIFICATION
- **Well-known discretionary** (LOCAL_PREF, ATOMIC_AGGREGATE): treat-as-withdraw (drop the NLRI, keep session)
- **Optional transitive** (COMMUNITY, AGGREGATOR, MED with transitive bit): treat-as-withdraw
- **Optional non-transitive**: attribute-discard (drop the attribute, keep the route)

```rust
// Source: RFC 7606 §5, RFC 4271 §4.3
bitflags::bitflags! {
    pub struct AttrFlags: u8 {
        const OPTIONAL   = 0b1000_0000;  // bit 7
        const TRANSITIVE = 0b0100_0000;  // bit 6
        const PARTIAL    = 0b0010_0000;  // bit 5
        const EXT_LEN    = 0b0001_0000;  // bit 4 — 2-byte length if set
    }
}

pub enum UpdateParseError {
    // Session reset required — malformed well-known mandatory attribute
    SessionReset(NotificationMessage),
    // Treat the NLRI as withdrawn — malformed optional-transitive or discretionary
    TreatAsWithdraw,
    // Drop the attribute only — malformed optional-non-transitive
    AttributeDiscard,
}
```

**When to use:** Every attribute parse dispatches through this error type. The caller (session task or RIB manager) acts on the variant: SessionReset triggers a NOTIFICATION, TreatAsWithdraw omits the prefix from RIB-In, AttributeDiscard skips the attribute and continues processing.

### Pattern 2: Three-Table RIB with iptrie

Each table maps `Ipv4Net` (a prefix) to route data. Adj-RIB-In is per-peer (keyed by `SocketAddr`). Loc-RIB holds one best-path per prefix. Adj-RIB-Out is per-peer outbound.

```rust
// Source: RFC 4271 §3.2, iptrie 0.11 API
use iptrie::RTrieMap;
use ipnetwork::Ipv4Network;

pub struct AdjRibIn {
    // Per-peer storage: peer addr -> prefix -> Route
    tables: HashMap<SocketAddr, RTrieMap<Ipv4Addr, Route>>,
}

impl AdjRibIn {
    pub fn insert(&mut self, peer: SocketAddr, prefix: Ipv4Network, route: Route) { ... }
    pub fn remove(&mut self, peer: SocketAddr, prefix: &Ipv4Network) { ... }
    pub fn withdraw(&mut self, peer: SocketAddr, prefix: &Ipv4Network) {
        // Removes ALL stored attributes — never retain stale attrs (Pitfall 18)
        self.tables.get_mut(&peer).map(|t| t.remove(&prefix.network()));
    }
    pub fn routes_for_prefix(&self, prefix: &Ipv4Network) -> Vec<(SocketAddr, &Route)> { ... }
}
```

**When to use:** Adj-RIB-In is written on every valid UpdateReceived event. Loc-RIB is written by the decision process after comparing all Adj-RIB-In candidates. Adj-RIB-Out is written when Loc-RIB changes, then read to generate outbound UPDATEs.

### Pattern 3: Decision Process as Pure Comparator

The nine-step decision process is a comparator function. Each step returns `Some(Ordering)` if it produces a decision, or `None` to fall through to the next step.

```rust
// Source: RFC 4271 §9.1.2
pub fn compare_routes(a: &Route, b: &Route) -> Ordering {
    // Step 1: Prefer route with highest LOCAL_PREF (iBGP only; eBGP treated as 100)
    // Step 2: Prefer route with shortest AS_PATH (AS_SEQUENCE length; AS_SET counts as 1)
    // Step 3: Prefer lowest ORIGIN (IGP < EGP < INCOMPLETE)
    // Step 4: Prefer lowest MED (only if routes from same neighboring AS)
    // Step 5: Prefer eBGP over iBGP
    // Step 6: Prefer route with lowest IGP cost to NEXT_HOP (stub: all equal in Phase 2)
    // Step 7: Prefer route from peer with lowest BGP Identifier
    // Step 8: Prefer route from peer with lowest IP address (tiebreaker)
    // Return Ordering::Equal only if routes are truly identical
    step_local_pref(a, b)
        .or_else(|| step_as_path_length(a, b))
        .or_else(|| step_origin(a, b))
        .or_else(|| step_med(a, b))
        .or_else(|| step_ebgp_over_ibgp(a, b))
        .or_else(|| step_bgp_id(a, b))
        .unwrap_or(Ordering::Equal)
}
```

**When to use:** Called by the RIB manager's decision process after any Adj-RIB-In change. Input is the set of candidate routes for a single prefix from all peers. The route with `Ordering::Greater` comparator wins.

### Pattern 4: RIB Manager as Tokio Actor

The RIB manager is a single long-running Tokio task. It owns all three RIB tables and the decision process. No Mutex is needed — data is never shared across task boundaries.

```rust
// Source: Alice Ryhl "Actors with Tokio" pattern
pub struct RibManager {
    adj_rib_in: AdjRibIn,
    loc_rib: LocRib,
    adj_rib_out: AdjRibOut,
    rx: mpsc::Receiver<RibCommand>,
    // Per-peer senders for pushing outbound UPDATEs back to session tasks
    peer_senders: HashMap<SocketAddr, mpsc::Sender<PeerCommand>>,
}

pub enum RibCommand {
    UpdateReceived { peer: SocketAddr, update: ParsedUpdate },
    PeerDown { peer: SocketAddr },
    PeerUp { peer: SocketAddr, sender: mpsc::Sender<PeerCommand> },
}

impl RibManager {
    pub async fn run(mut self) {
        while let Some(cmd) = self.rx.recv().await {
            match cmd {
                RibCommand::UpdateReceived { peer, update } => self.handle_update(peer, update),
                RibCommand::PeerDown { peer } => self.handle_peer_down(peer),
                RibCommand::PeerUp { peer, sender } => self.peer_senders.insert(peer, sender),
            }
        }
    }
}
```

**When to use:** Spawned once in `main` or router coordinator. Session tasks send `RibCommand` via the shared sender. RIB manager sends outbound UPDATEs back via per-peer `PeerCommand` senders.

### Pattern 5: UPDATE NLRI Packing

Multiple prefixes sharing the same path attributes must be packed into a single UPDATE. The naive one-NLRI-per-UPDATE causes UPDATE flood during initial table dump (Pitfall 17).

```rust
// Source: RFC 4271 §4.3, RFC 4277 §2
pub fn pack_updates(routes: &[(Ipv4Network, &Route)]) -> Vec<EncodedUpdate> {
    // Group by attribute fingerprint (hash of serialized path attributes)
    let mut groups: HashMap<u64, Vec<Ipv4Network>> = HashMap::new();
    for (prefix, route) in routes {
        let key = route.attribute_hash();
        groups.entry(key).or_default().push(*prefix);
    }
    // Encode one UPDATE per group, packing all NLRI
    groups.into_values().map(|prefixes| encode_update_with_nlri(&prefixes, ...)).collect()
}
```

**When to use:** When generating Adj-RIB-Out for initial session establishment and incremental updates. Always batch before sending.

### Anti-Patterns to Avoid

- **Session-reset on optional-transitive attribute errors:** Violates RFC 7606. Causes permanent session-flap loops with FRR. Always treat-as-withdraw instead.
- **Storing path attributes in `UpdateReceived.payload: Vec<u8>`:** Phase 1 left UPDATE opaque. Phase 2 must parse the payload into `PathAttributes` before passing to RIB.
- **Shared `Mutex<RibState>` accessible from multiple tasks:** Causes lock contention and deadlock risk. RIB manager owns all state exclusively via the actor pattern.
- **One UPDATE per NLRI on outbound:** UPDATE flood causes hold timer expiry on peers during initial table dump.
- **Retaining path attributes on route withdrawal:** RFC 4271 §9.1.3 — a WITHDRAW must delete the full route entry; never re-use cached attributes if the prefix is re-announced.
- **Comparing MED across different neighboring ASes:** Wrong best-path selection, documented routing loops in production implementations.
- **Counting AS_SET elements toward AS_PATH length:** AS_SET counts as exactly 1, regardless of member count.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IP prefix longest-match trie | Custom Patricia or binary trie | iptrie 0.11 | Production-tested LC-Trie; correct neighbor enumeration; not trivial to implement correctly |
| IP address/prefix types | Custom `struct Prefix { addr, len }` | ipnetwork `Ipv4Network` | Used by rtnetlink, ecosystem interop; prefix math already correct |
| Binary protocol TLV parsing | Manual index arithmetic | nom parser combinators | Nested TLV structures are error-prone manually; nom handles bounds checking and composability |
| Attribute flag bit operations | Manual bitwise ops | bitflags! macro | RFC 4271 flag byte maps exactly to a bitflags struct; code matches RFC description directly |

**Key insight:** The RIB data structure and the prefix trie are the most tempting hand-roll targets, but LC-Trie implementation details (e.g., correct stride handling for real BGP prefix distributions) are subtle enough to introduce correctness bugs that only manifest at scale. Use iptrie.

---

## Common Pitfalls

### Pitfall 1: RFC 7606 Not Implemented — Session Flap Loop with FRR

**What goes wrong:** Naive RFC 4271 implementation resets session on any UPDATE error. FRR re-advertises the same malformed route on reconnect → permanent flap.

**Why it happens:** RFC 7606 is a separate RFC (2015), not an update to RFC 4271, so developers miss it.

**How to avoid:** Define `UpdateParseError` variants before writing the attribute parser. Map each attribute type to its RFC 7606 error response in a single decision table.

**Warning signs:** Session flaps immediately after reconnect with a specific FRR peer; BGP UPDATE Error NOTIFICATIONs observed in tcpdump.

### Pitfall 2: MED Compared Across Different ASes

**What goes wrong:** MED is only meaningful when comparing routes from the same neighboring AS (same first AS in AS_SEQUENCE). Comparing MED across routes from different ASes produces wrong best-path selection that diverges from FRR's decision.

**Why it happens:** Step 4 in the decision process looks like a simple numeric comparison, but the precondition (same neighboring AS) is buried in RFC text.

**How to avoid:** In `step_med()`, first check that both routes have the same first AS in AS_SEQUENCE. If they differ, return `None` (skip this step, fall through to step 5).

**Warning signs:** Your router selects a different best-path than FRR for a route set with MED attributes from different upstream ASes.

### Pitfall 3: AS_PATH Length Miscounted

**What goes wrong:** AS_PATH length comparison (Step 2) counts AS_SEQUENCE segment entries only. AS_SET counts as exactly 1. AS_CONFED_SEQUENCE and AS_CONFED_SET count as 0. Counting all elements in all segments produces wrong path length comparison when AS_SET or confederation segments are present.

**How to avoid:** Implement `as_path_length(path: &AsPath) -> usize` as a standalone function with explicit tests for mixed AS_SEQUENCE + AS_SET paths.

### Pitfall 4: Withdrawal Does Not Clear All Stored Attributes

**What goes wrong:** A WITHDRAW UPDATE carries only NLRI, no attributes. If the RIB stores attributes by prefix in a separate structure from the routes, a withdrawal may fail to clear the attribute entry. The next announcement re-uses stale cached attributes.

**How to avoid:** Adj-RIB-In stores `(attributes, prefix)` as a single inseparable entry. Withdrawal calls `remove(peer, prefix)` which deletes the entire entry including attributes.

### Pitfall 5: `unwrap()` in Parsing Code — Daemon Panic on Malformed Input

**What goes wrong:** Any malformed packet from any peer (or attacker) triggers a panic and kills the daemon. CVE-2022-40302 and related FRR CVEs are all variants of this pattern.

**How to avoid:** Zero `unwrap()` or `expect()` calls in `src/bgp/update.rs` or `src/bgp/attributes.rs`. All byte access via `.get()` returning `Option`, all arithmetic via `checked_add()`. Return `Err(UpdateParseError)` from every parse function.

### Pitfall 6: LOCAL_PREF Applied to eBGP Routes

**What goes wrong:** LOCAL_PREF is an iBGP-only attribute. When received on an eBGP session, it should be ignored (or treated as 100). Using a received LOCAL_PREF from an eBGP peer in best-path selection produces wrong results and is a security concern (eBGP peer controlling local preference).

**How to avoid:** Track `RouteSource::Ebgp` vs `RouteSource::Ibgp` on each route. In `step_local_pref()`, use 100 as the LOCAL_PREF for all eBGP routes regardless of any LOCAL_PREF attribute present.

### Pitfall 7: RibCommand Channel Backpressure Ignored

**What goes wrong:** If the RIB manager falls behind processing RibCommands (e.g., during a large initial table dump from FRR), the mpsc channel fills. Session tasks sending `RibCommand::UpdateReceived` will block, eventually starving the session task event loop and causing hold timer expiry.

**How to avoid:** Use a bounded channel with a large enough buffer for initial table dumps (e.g., 10,000). Log a warning when the channel approaches capacity. This is a Phase 2 concern; the buffer size can be tuned later.

---

## Code Examples

Verified patterns from RFC text and Phase 1 established conventions:

### UPDATE Wire Format (RFC 4271 §4.3)

```
// Source: RFC 4271 §4.3
// UPDATE message body (after 19-byte BGP header):
//   2 bytes: Withdrawn Routes Length (W)
//   W bytes: Withdrawn Routes (list of prefixes, variable-length encoding)
//   2 bytes: Total Path Attribute Length (P)
//   P bytes: Path Attributes (TLV sequence)
//   remaining: NLRI (list of prefixes, variable-length encoding)

// Each Path Attribute TLV:
//   1 byte: Attr Flags  (bits: optional, transitive, partial, extended-length)
//   1 byte: Attr Type Code
//   1 or 2 bytes: Attr Length (2 bytes if EXT_LEN flag set)
//   N bytes: Attr Value

// Each NLRI prefix (RFC 4271 §4.3):
//   1 byte: prefix length (0-32 for IPv4)
//   ceil(prefix_length / 8) bytes: prefix (network address, host bits zeroed)
```

### Attribute Type Codes (RFC 4271)

```rust
// Source: RFC 4271 §5
pub mod attr_type {
    pub const ORIGIN: u8        = 1;   // Well-known mandatory; values: 0=IGP, 1=EGP, 2=INCOMPLETE
    pub const AS_PATH: u8       = 2;   // Well-known mandatory; segment types: 1=AS_SET, 2=AS_SEQUENCE
    pub const NEXT_HOP: u8      = 3;   // Well-known mandatory; 4 bytes IPv4
    pub const MED: u8           = 4;   // Optional non-transitive; 4-byte metric
    pub const LOCAL_PREF: u8    = 5;   // Well-known discretionary; 4 bytes
    pub const ATOMIC_AGGR: u8   = 6;   // Well-known discretionary; 0-byte value
    pub const AGGREGATOR: u8    = 7;   // Optional transitive; 2+4 bytes AS+addr
    pub const COMMUNITY: u8     = 8;   // Optional transitive; RFC 1997; n*4 bytes
}
```

### RFC 7606 Error Response Table

```
// Source: RFC 7606 §5
// Attribute Type Code -> Error Response
// ORIGIN (1)           -> Session reset (UpdateError, invalid origin)
// AS_PATH (2)          -> Session reset (UpdateError, malformed AS path)
// NEXT_HOP (3)         -> Treat-as-withdraw
// MED (4)              -> Attribute-discard
// LOCAL_PREF (5)       -> Treat-as-withdraw
// ATOMIC_AGGR (6)      -> Attribute-discard
// AGGREGATOR (7)       -> Attribute-discard
// COMMUNITY (8)        -> Attribute-discard
// Unknown optional-transitive -> Treat-as-withdraw
// Unknown optional-non-transitive -> Attribute-discard
```

### Community Well-Known Values (RFC 1997)

```rust
// Source: RFC 1997 §2
pub mod community {
    pub const NO_EXPORT: u32           = 0xFFFFFF01;
    pub const NO_ADVERTISE: u32        = 0xFFFFFF02;
    pub const NO_EXPORT_SUBCONFED: u32 = 0xFFFFFF03;
}
```

### BGP Path Selection Steps (RFC 4271 §9.1.2)

```
// Source: RFC 4271 §9.1.2
// Step 1:  Highest LOCAL_PREF (iBGP only; use 100 for eBGP)
// Step 2:  Shortest AS_PATH (AS_SEQUENCE segments only; AS_SET counts as 1)
// Step 3:  Lowest ORIGIN code (IGP=0 < EGP=1 < INCOMPLETE=2)
// Step 4:  Lowest MED — ONLY if routes have same neighboring AS (same first AS in AS_SEQUENCE)
// Step 5:  eBGP over iBGP
// Step 6:  Lowest IGP metric to NEXT_HOP (stub in Phase 2: all equal)
// Step 7:  Oldest route (first received — use insertion timestamp)
// Step 8:  Lowest BGP Identifier of peer
// Step 9:  Lowest peer IP address (tiebreaker)
```

### PeerEvent Extension for Phase 2

```rust
// Extend src/session.rs: replace opaque payload with ParsedUpdate
// Source: established Phase 1 pattern in session.rs
pub enum PeerEvent {
    SessionEstablished { ... },   // unchanged
    SessionDown { ... },          // unchanged
    UpdateReceived {              // Phase 1: payload: Vec<u8>
        peer_addr: SocketAddr,
        update: ParsedUpdate,     // Phase 2: fully parsed
    },
    WithdrawReceived {            // New in Phase 2
        peer_addr: SocketAddr,
        prefixes: Vec<Ipv4Network>,
    },
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Session reset on any UPDATE error | RFC 7606 treat-as-withdraw for optional attrs | RFC 7606, 2015 | Eliminates session-flap loops with malformed optional-transitive attributes |
| AS_PATH with 2-byte ASNs only | 4-byte ASN in AS_PATH; AS4_PATH fallback attribute | RFC 6793, 2012 | FRR always uses 4-byte ASNs; 2-byte-only breaks AS path for ASNs > 65535 |
| Per-thread RIB with Mutex | Actor-per-peer, central RIB manager, channel-based | Design pattern (no RFC change) | No lock contention; peer isolation; follows FRR, BIRD, GoBGP internal architecture |

**Deprecated/outdated:**
- Manual `BytesMut` slicing for attribute parsing: Use nom combinators; avoids off-by-one index errors in nested TLV structures.
- `unwrap()` on wire data: Zero tolerance; all wire parsing returns `Result`; panics are daemon crashes.

---

## Open Questions

1. **iptrie API: `RTrieMap<Ipv4Addr, V>` vs `RTrieSet<Ipv4Addr>` for prefix storage**
   - What we know: iptrie 0.11 provides both Patricia and LC-Trie variants; `RTrieMap` maps prefixes to values
   - What's unclear: Whether `RTrieMap` takes the network address (`Ipv4Addr`) as the key or an `Ipv4Network`-like type; needs API check during Wave 0
   - Recommendation: Check `iptrie::RTrieMap` type signature in docs before writing `adj_rib_in.rs`; may need to store `(Ipv4Addr, u8)` as prefix key

2. **PeerCommand for outbound UPDATEs**
   - What we know: Phase 1 defines `PeerCommand::SendUpdate(OpenMessage)` as a placeholder; the type is wrong for Phase 2
   - What's unclear: Whether to change `PeerCommand::SendUpdate` to carry `Vec<u8>` (pre-encoded UPDATE bytes) or a typed `EncodedUpdate`
   - Recommendation: Use `PeerCommand::SendUpdate(BgpMessage)` — let the session task encode via existing `BgpCodec`

3. **Route source classification (eBGP vs iBGP)**
   - What we know: Each route must be tagged eBGP or iBGP for correct LOCAL_PREF and step-5 decision
   - What's unclear: Whether to derive this from peer config (comparing ASNs) or from the session task at ParsedUpdate creation time
   - Recommendation: Derive in session task when creating `ParsedUpdate`; session task knows local_as and peer remote_as from the OPEN exchange

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`cargo test`) |
| Config file | none (built-in) |
| Quick run command | `cargo test --lib 2>&1` |
| Full suite command | `cargo test 2>&1` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| RTE-01 | Parse ORIGIN, AS_PATH, NEXT_HOP from well-formed UPDATE bytes | unit | `cargo test --lib bgp::update` | Wave 0 |
| RTE-01 | Parse UPDATE with 4-byte ASNs in AS_PATH (AS_TRANS interop) | unit | `cargo test --lib bgp::update::tests::as4_path_4byte` | Wave 0 |
| RTE-02 | Parse LOCAL_PREF and ATOMIC_AGGREGATE | unit | `cargo test --lib bgp::update::tests::discretionary_attrs` | Wave 0 |
| RTE-03 | Parse MED, COMMUNITY, AGGREGATOR | unit | `cargo test --lib bgp::update::tests::optional_attrs` | Wave 0 |
| RTE-03 | Parse COMMUNITY with well-known values (NO_EXPORT etc.) | unit | `cargo test --lib bgp::update::tests::community_well_known` | Wave 0 |
| RTE-04 | Malformed ORIGIN returns SessionReset | unit | `cargo test --lib bgp::update::tests::rfc7606_origin_error` | Wave 0 |
| RTE-04 | Malformed optional-transitive returns TreatAsWithdraw | unit | `cargo test --lib bgp::update::tests::rfc7606_treat_as_withdraw` | Wave 0 |
| RTE-04 | Malformed optional-non-transitive returns AttributeDiscard | unit | `cargo test --lib bgp::update::tests::rfc7606_attr_discard` | Wave 0 |
| RTE-05 | AdjRibIn insert/remove/withdraw preserves per-peer isolation | unit | `cargo test --lib rib::adj_rib_in` | Wave 0 |
| RTE-05 | Withdrawal removes ALL stored attributes, not just prefix | unit | `cargo test --lib rib::adj_rib_in::tests::withdraw_clears_attrs` | Wave 0 |
| RTE-05 | LocRib holds best-path after decision process | unit | `cargo test --lib rib::loc_rib` | Wave 0 |
| RTE-06 | Step 1: higher LOCAL_PREF wins | unit | `cargo test --lib decision::tests::step1_local_pref` | Wave 0 |
| RTE-06 | Step 2: shorter AS_PATH wins | unit | `cargo test --lib decision::tests::step2_as_path_length` | Wave 0 |
| RTE-06 | Step 3: lower ORIGIN wins | unit | `cargo test --lib decision::tests::step3_origin` | Wave 0 |
| RTE-06 | Step 4: lower MED wins (same AS only) | unit | `cargo test --lib decision::tests::step4_med_same_as` | Wave 0 |
| RTE-06 | Step 5: eBGP preferred over iBGP | unit | `cargo test --lib decision::tests::step5_ebgp_over_ibgp` | Wave 0 |
| RTE-06 | Step 7-9: BGP ID / peer IP tiebreakers | unit | `cargo test --lib decision::tests::step7_bgp_id_tiebreak` | Wave 0 |
| RTE-07 | MED NOT compared when routes from different ASes | unit | `cargo test --lib decision::tests::step4_med_skipped_diff_as` | Wave 0 |
| RTE-08 | Multiple NLRI with same attrs packed into one UPDATE | unit | `cargo test --lib rib::manager::tests::update_packing` | Wave 0 |
| RTE-09 | COMMUNITY attribute parsed and propagated | unit | `cargo test --lib bgp::update::tests::community_parsed` | Wave 0 |
| TST-02 | All 9 decision steps covered with distinct test routes | unit | `cargo test --lib decision::` | Wave 0 |
| TST-03 | Truncated UPDATE bytes return error, not panic | unit | `cargo test --lib bgp::update::tests::truncated_*` | Wave 0 |
| TST-03 | Zero-length attribute value handled without panic | unit | `cargo test --lib bgp::update::tests::zero_len_attr` | Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib 2>&1`
- **Per wave merge:** `cargo test 2>&1`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- [ ] `src/bgp/update.rs` — UPDATE wire parser + RFC 7606 error handling (new file)
- [ ] `src/bgp/attributes.rs` — `PathAttribute` enum + typed structs (new file)
- [ ] `src/rib/mod.rs`, `src/rib/types.rs` — RIB type definitions (new module)
- [ ] `src/rib/adj_rib_in.rs` — Adj-RIB-In implementation (new file)
- [ ] `src/rib/loc_rib.rs` — Loc-RIB implementation (new file)
- [ ] `src/rib/adj_rib_out.rs` — Adj-RIB-Out implementation (new file)
- [ ] `src/rib/manager.rs` — RibManager Tokio actor (new file)
- [ ] `src/decision/mod.rs`, `src/decision/select.rs` — 9-step comparator (new module)
- [ ] Add `iptrie = "0.11"` and `ipnetwork = "0.20"` to `Cargo.toml`

---

## Sources

### Primary (HIGH confidence)
- RFC 4271 §4.3 — UPDATE message wire format: https://www.rfc-editor.org/rfc/rfc4271#section-4.3
- RFC 4271 §5 — Path attributes (type codes, semantics): https://www.rfc-editor.org/rfc/rfc4271#section-5
- RFC 4271 §9.1 — BGP Decision Process (9 steps): https://www.rfc-editor.org/rfc/rfc4271#section-9.1
- RFC 7606 — Revised UPDATE Error Handling: https://www.rfc-editor.org/rfc/rfc7606
- RFC 1997 — BGP Communities Attribute: https://www.rfc-editor.org/rfc/rfc1997
- Phase 1 source code — `src/bgp/messages.rs`, `src/bgp/codec.rs`, `src/session.rs` (established patterns)
- Alice Ryhl "Actors with Tokio" — canonical Rust actor pattern: https://ryhl.io/blog/actors-with-tokio/

### Secondary (MEDIUM confidence)
- iptrie lib.rs listing — v0.11.1, Jan 2026: https://lib.rs/crates/iptrie
- ipnetwork docs.rs — v0.20.x API: https://docs.rs/ipnetwork
- Holo BGP Cargo.toml — production dependency reference: https://raw.githubusercontent.com/holo-routing/holo/master/holo-bgp/Cargo.toml
- Project research PITFALLS.md — pitfalls 1, 8, 17, 18, 19 all directly relevant to Phase 2
- Project research SUMMARY.md — Phase 2 architecture patterns and pitfall assignments

### Tertiary (LOW confidence)
- MikroTik BGP MED routing loop bug — documented real-world consequence of cross-AS MED comparison: https://forum.mikrotik.com/viewtopic.php?t=186823

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all core crates from Phase 1 (`nom`, `bitflags`, `bytes`, `tokio`); only new additions are `iptrie` (confirmed Jan 2026) and `ipnetwork` (confirmed via Holo Cargo.toml)
- Architecture: HIGH — three-table RIB and actor pattern are the standard approach used by FRR, BIRD, GoBGP, and Holo; all confirmed by production reference implementations
- UPDATE parsing: HIGH — RFC 4271 §4.3 is unambiguous; RFC 7606 error table is explicit; no ambiguity about treatment per attribute type
- Decision process: HIGH — RFC 4271 §9.1.2 steps are numbered and ordered; MED same-AS rule is explicit in RFC text (§9.1.2.2); confirmed by multiple sources including documented production bugs from ignoring it
- Pitfalls: HIGH — all relevant pitfalls sourced from RFC text, CVE databases, and documented production incidents

**Research date:** 2026-03-19
**Valid until:** 2026-04-19 (stable RFCs; iptrie version pin may need re-checking after 30 days)
