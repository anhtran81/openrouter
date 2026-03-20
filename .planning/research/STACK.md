# Stack Research

**Domain:** BGP Production Readiness (v1.1) — additions to existing BGP router
**Researched:** 2026-03-20
**Confidence:** HIGH

---

## Context

This document covers only NEW stack needs for v1.1. The existing stack (Rust, Tokio, bytes, tokio-util,
nom, bitflags, ipnetwork, iptrie, rtnetlink, tonic, mockall, anyhow, thiserror, tracing) is validated and
unchanged. The codebase already has: BGP FSM, UPDATE parser, RIB pipeline, policy engine, FIB sync,
eBGP/iBGP/RR, gRPC management, and capability negotiation for 4-byte ASN + route refresh.

The question is: what, if anything, needs to be ADDED to the Cargo.toml for v1.1?

---

## Verdict: No New Crates Required

After surveying what v1.1 needs and what the existing stack provides, **all v1.1 features can be built
using only crates already in Cargo.toml.** The rationale for each feature area is below.

---

## Feature-by-Feature Stack Analysis

### 1. Additional Path Attributes (ATOMIC_AGGREGATE, AGGREGATOR, Extended Communities, Large Communities)

**Existing support:** The codebase already has `PathAttribute::AtomicAggregate` and
`PathAttribute::Aggregator` variants in `attributes.rs`. These just need to be wired into the UPDATE
parser (`update.rs`).

**Extended communities (type 16, RFC 4360):** An 8-byte value per community entry. Parsing is:
read attribute body, split into 8-byte chunks, represent as `Vec<u64>` or `Vec<[u8;8]>`. No library
needed — `nom` (already present) handles this with `nom::multi::many0` + `nom::bytes::complete::take`.

**Large communities (type 32, RFC 8092):** A 12-byte value per community (Global Admin 4 bytes +
Local Data Part 1 4 bytes + Local Data Part 2 4 bytes). Same approach — `nom` parses fixed-size chunks.
No library needed.

**4-byte AS_PATH / AS4_PATH (type 17) / AS4_AGGREGATOR (type 18):** The existing `AsPath` struct already
stores ASNs as `u32` (4-byte). AS4_PATH is parsed identically to AS_PATH. No new data structures or
libraries needed.

**What to add to `PathAttribute` enum:**
```rust
ExtCommunity(Vec<[u8; 8]>),           // type 16, RFC 4360
LargeCommunity(Vec<LargeCommunity>),   // type 32, RFC 8092
As4Path(AsPath),                       // type 17, RFC 6793
As4Aggregator { asn: u32, addr: Ipv4Addr }, // type 18, RFC 6793
```

No new crate. `nom` + `bytes` + existing `bitflags` handle all parsing.

**Confidence: HIGH** — Verified against Holo BGP `holo-bgp/src/packet/attribute.rs`, which implements
all of these using only the same building-block crates.

---

### 2. 4-Byte ASN Capability Negotiation

**Status: Already implemented.** `capabilities.rs` already parses and encodes capability code 65
(FourOctetAsn). `messages.rs` already sets `my_as = AS_TRANS` when the local ASN > 65535. The v1.1
work is extending the UPDATE parser to correctly handle AS4_PATH/AS4_AGGREGATOR path attributes
when speaking with 2-byte-only peers — this is pure protocol logic with no new library dependency.

**Confidence: HIGH** — Code inspection confirms implementation is present.

---

### 3. Route Refresh (RFC 2918)

**Status: Capability already negotiated.** `capabilities.rs` already encodes/decodes capability code 2
(RouteRefresh). The v1.1 work is:
1. Add `BgpMessage::RouteRefresh` variant to `messages.rs` (type code 5, body = AFI 2 bytes + SAFI 1 byte)
2. Handle incoming ROUTE-REFRESH in the FSM: re-walk Adj-RIB-Out and re-advertise all routes to peer

Both are pure protocol logic. `bytes` already in use for encoding. No new crate needed.

**Confidence: HIGH** — RFC 2918 is simple (3-byte body). Tokio timers already handle FSM timing.

---

### 4. Graceful Restart (RFC 4724)

**Scope for v1.1:** Advertise the Graceful Restart capability in OPEN messages and handle the
Receiving Speaker role (retain stale routes when peer restarts, honor the restart timer).
Full Restarting Speaker role (preserving FIB across own restart) is out of scope for v1.1 per
PROJECT.md's "Out of Scope" list — "High availability / graceful restart — v2 concern."

**What v1.1 needs (Receiving Speaker only):**
- Add capability code 64 to `capabilities.rs` (Graceful Restart capability encoding)
- Add a `stale` flag to RIB route entries to mark routes from a restarting peer
- Use `tokio::time::sleep` (already available via `tokio = { version = "1", features = ["full"] }`)
  for the restart timer — no additional timer library needed

No new crate needed. The graceful restart capability wire format (capability code 64, RFC 4724 §3)
is a simple TLV with a 2-byte restart flags+time field plus per-AFI entries.

**Confidence: HIGH** — RFC 4724 capability is straightforward. Tokio timers are already present.
Full GR (Restarting Speaker) is correctly deferred to v2.

---

### 5. Enhanced Error Handling (RFC 7606)

**Status: Partially implemented.** `attributes.rs` already defines `UpdateParseError` with
`TreatAsWithdraw`, `AttributeDiscard`, and `SessionReset(NotificationMessage)` variants — exactly
the three RFC 7606 error handling outcomes.

The v1.1 work is ensuring the UPDATE parser correctly applies these outcomes per RFC 7606 §7:
- `ORIGIN`, `AS_PATH`, `NEXT_HOP`, `MULTI_EXIT_DISC`, `LOCAL_PREF` malformation → `TreatAsWithdraw`
- `ATOMIC_AGGREGATE`, `AGGREGATOR` malformation → `AttributeDiscard`
- Unknown optional transitive → forward with PARTIAL bit set (already handled by `Unknown` variant)

**What to add:**
- Extend `parse_path_attributes()` in `update.rs` to return per-attribute error disposition
- Correct CEASE NOTIFICATION subcodes (RFC 4486) for the FSM

No new crate needed. `thiserror` (already present) handles typed error propagation.

**Confidence: HIGH** — The error type framework already exists; implementation is protocol logic.

---

### 6. FRR/BIRD Interoperability Improvements

**Common interop failures (from FRR issue tracker and BGP community reports):**

1. **Capability handling in OPEN:** Peers send capabilities that the implementation doesn't recognize.
   Fix: ensure unknown capabilities are silently ignored (RFC 5492) — already implemented in
   `capabilities.rs` with `tracing::debug!` for unknowns.

2. **MP-BGP capability (code 1):** FRR always advertises multiprotocol extensions even for IPv4 unicast.
   The `capabilities.rs` already parses code 1 (`MultiprotocolExtensions`). The FSM needs to handle
   receiving this capability without erroring.

3. **Route Refresh negotiation:** FRR sends ROUTE-REFRESH messages when it wants a full re-advertisement.
   This requires the Route Refresh message handler (see item 3 above).

4. **4-byte ASN interop:** Peers that only support 2-byte ASNs need AS4_PATH handling. Already partly
   covered by the AS_TRANS mechanism.

No new crate needed. All interop improvements are protocol logic fixes.

**Confidence: MEDIUM** — Based on documented FRR behavior and RFC 5492. Specific interop bugs
may be discovered in lab testing that require additional investigation.

---

## Recommended Cargo.toml Delta

```toml
# No additions required for v1.1 features.
# All implementation is pure protocol logic using existing building blocks.
```

The existing `Cargo.toml` is sufficient:

```toml
[dependencies]
tokio       = { version = "1", features = ["full"] }   # timers for GR restart timer
tokio-util  = { version = "0.7", features = ["codec"] } # BGP framing
bytes       = "1"                                        # byte manipulation
nom         = "7"                                        # attribute parsing
bitflags    = "2"                                        # attribute flags
ipnetwork   = "0.20"                                     # IP prefix types
thiserror   = "2"                                        # typed errors
tracing     = "0.1"                                      # structured logging
```

---

## Alternatives Considered

### num_enum / num-derive for type codes

**Option:** Add `num_enum = "0.7"` to derive `TryFromPrimitive` / `IntoPrimitive` for BGP type code
enums (attribute types, capability codes, error codes).

**Decision: Not needed.** The codebase uses `match` on raw `u8` values for type dispatch, which is
idiomatic Rust for protocol parsers. The existing approach (constants in `pub mod attr_type { ... }`)
is clear and requires no additional dependency. The `num_enum` crate adds value when you have many
numeric enum conversions with complex fallback logic — not the case here.

**If the codebase grows to 20+ attribute types:** `num_enum = "0.7"` would reduce boilerplate in
`TryFrom<u8>` conversions. This is a nice-to-have, not a requirement.

### chrono for timestamps

**Option:** Add `chrono = "0.4"` for route age tracking (used by Holo BGP).

**Decision: Not needed for v1.1.** Route age / uptime tracking is useful for operational state
reporting but is not required for protocol correctness features targeted in v1.1. Defer to v1.2
or later when the management interface needs route timestamps.

### serde_with for IP address serialization

**Option:** Add `serde_with = "3"` for ergonomic serde of IP addresses and community values.

**Decision: Not needed for v1.1.** The management interface uses gRPC/protobuf (not JSON/serde)
for operational state. Serde is only used for config file parsing (TOML), where `Ipv4Addr`'s
default `Display`/`FromStr` via the toml crate is sufficient.

---

## What NOT to Add

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| bgp-rs | Last updated 2022, no extended community / large community support, codec-only | Implement in-tree with nom |
| bgpkit-parser | MRT file parser — wrong use case | N/A |
| zettabgp | Stale (2022), no active maintenance | Implement in-tree with nom |
| num_enum | Overkill for current scale; adds proc-macro compile time | match on u8 constants |
| chrono | Not needed until operational timestamps are required | std::time::Instant for timers |

---

## Integration Constraints

### nom version

The existing `nom = "7"` (not `nom = "8"`) should be maintained. `nom` 8 is a significant rewrite
with different API surface. There is no compelling reason to upgrade for v1.1 features — `nom` 7
has all required combinators (`take`, `map`, `many0`, `all_consuming`).

**Confidence: HIGH** — nom 7 API is sufficient for all planned attribute parsing.

### tokio features

`tokio = { version = "1", features = ["full"] }` already includes `tokio::time` (needed for graceful
restart timer), `tokio::sync` (channels for RIB pipeline), and `tokio::net` (TCP sockets). No feature
additions needed.

**Confidence: HIGH** — Verified against tokio 1.x feature documentation.

### rtnetlink / netlink-packet-route

`rtnetlink = "0.20"` and `netlink-packet-route = "0.28"` are the current versions confirmed in
Cargo.toml. These are not affected by v1.1 BGP features (FIB sync is unchanged).

---

## Sources

- Holo BGP Cargo.toml — `https://raw.githubusercontent.com/holo-routing/holo/master/holo-bgp/Cargo.toml` — verified v1.1 attribute set; HIGH confidence
- Holo workspace Cargo.toml — `https://raw.githubusercontent.com/holo-routing/holo/master/Cargo.toml` — workspace dependency versions (num-traits 0.2, num-derive 0.4, chrono 0.4, serde_with 3.16); HIGH confidence
- Holo BGP attribute.rs — `https://github.com/holo-routing/holo/blob/master/holo-bgp/src/packet/attribute.rs` — confirmed EXT_COMMUNITY, LARGE_COMMUNITY, AS4_PATH, AS4_AGGREGATOR all implemented without new crates; HIGH confidence
- RFC 4360 — BGP Extended Communities Attribute — `https://www.rfc-editor.org/rfc/rfc4360` — wire format verified; HIGH confidence
- RFC 8092 — BGP Large Communities — `https://www.rfc-editor.org/rfc/rfc8092` — 12-byte encoding confirmed; HIGH confidence
- RFC 6793 — BGP 4-Byte ASN — `https://www.rfc-editor.org/rfc/rfc6793.html` — AS4_PATH / AS4_AGGREGATOR semantics; HIGH confidence
- RFC 2918 — Route Refresh — `https://datatracker.ietf.org/doc/html/rfc2918` — type code 5, 3-byte body; HIGH confidence
- RFC 4724 — Graceful Restart — `https://www.rfc-editor.org/rfc/rfc4724.html` — capability wire format; HIGH confidence
- RFC 7606 — Revised Error Handling — `https://www.rfc-editor.org/rfc/rfc7606` — treat-as-withdraw / attribute discard rules; HIGH confidence
- num_enum docs.rs — `https://docs.rs/num_enum/latest/num_enum/` — v0.7.6, considered and rejected; MEDIUM confidence
- Codebase inspection — `src/bgp/attributes.rs`, `src/bgp/capabilities.rs`, `src/bgp/messages.rs`, `src/bgp/update.rs` — confirmed existing implementation state; HIGH confidence

---

*Stack research for: BGP Production Readiness (v1.1)*
*Researched: 2026-03-20*
