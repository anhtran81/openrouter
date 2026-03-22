# Phase 17: Wire Codec - Research

**Researched:** 2026-03-22
**Domain:** RFC 4760 MP_REACH_NLRI / MP_UNREACH_NLRI wire codec for IPv6 unicast in Rust
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions

None — all implementation choices are at Claude's discretion.

### Claude's Discretion

All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- How to extend `PathAttribute` enum with `MpReachNlri` and `MpUnreachNlri` variants
- Whether to extend `ParsedUpdate` or create a new AF-aware update type
- How to handle next-hop length encoding (16-byte global vs 32-byte global+link-local)
- Parse/encode function organization within the existing `src/bgp/` module structure

### Deferred Ideas (OUT OF SCOPE)

None — discussion stayed within phase scope.
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| CODEC-01 | Router can parse MP_REACH_NLRI (type 14) with IPv6 AFI/SAFI and variable-length next-hop | RFC 4760 §3 wire format documented below; `parse_mp_reach_nlri()` function in `update.rs` |
| CODEC-02 | Router can parse MP_UNREACH_NLRI (type 15) with IPv6 AFI/SAFI and withdrawn routes | RFC 4760 §4 wire format documented below; `parse_mp_unreach_nlri()` function in `update.rs` |
| CODEC-03 | Router can encode MP_REACH_NLRI with 16-byte (global) or 32-byte (global+link-local) next-hop per RFC 2545 | RFC 2545 §2 rules documented in Architecture Patterns section; `encode_attribute` match arm for `MpReachNlri` |
| CODEC-04 | Router can encode MP_UNREACH_NLRI for IPv6 route withdrawals | Symmetric to `MpReachNlri` encoding; no next-hop, only AFI+SAFI+prefix list |
| CODEC-05 | Router rejects type-3 NEXT_HOP attribute in UPDATEs carrying MP_REACH_NLRI per RFC 4760 | RFC 4760 §5 prohibition documented; validation step in `parse_update()` after attribute loop |
</phase_requirements>

---

## Summary

Phase 17 adds the wire-level building block for all IPv6 MP-BGP work that follows: parsing and encoding RFC 4760 MP_REACH_NLRI (type 14) and MP_UNREACH_NLRI (type 15) path attributes. This is a pure `src/bgp/` change — no RIB, FIB, or session-layer code changes. The existing `parse_update` / `encode_update` infrastructure in `update.rs` is extended by adding two new dispatch arms and two new `PathAttribute` enum variants.

The primary complexity is in the next-hop length encoding. RFC 2545 defines two valid next-hop lengths — 16 bytes (global address only, used for iBGP and multihop) and 32 bytes (global followed by link-local, used for eBGP on directly connected links). A third edge case documented in production routers: FRR and BIRD encode link-local-only sessions as `:: / fe80::X` in 32-byte form (zero-padded global slot). The parser must handle all three cases. For Phase 17 (codec only), the encoder only needs the 16-byte form since session context (iBGP vs eBGP direct) is not available at codec level — outbound next-hop selection is a Phase 18/19 concern.

The CODEC-05 requirement (reject type-3 NEXT_HOP alongside MP_REACH_NLRI) adds a post-attribute-loop validation step to `parse_update`: after all attributes are collected, if `MpReachNlri` is present AND `NextHop(Ipv4Addr)` is also present, return `UpdateParseError::TreatAsWithdraw` per RFC 4760 §5.

**Primary recommendation:** Add `MpReachNlri` and `MpUnreachNlri` as typed `PathAttribute` variants with `Ipv6Addr` next-hop fields (not raw bytes), add `attr_type::MP_REACH_NLRI = 14` and `attr_type::MP_UNREACH_NLRI = 15` constants, wire into `parse_update` and `encode_update`, and add the CODEC-05 conflict check. All work confined to `attributes.rs` and `update.rs`.

---

## Standard Stack

### Core (all already in Cargo.toml — zero new dependencies)

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `std::net::Ipv6Addr` | stdlib | IPv6 address type for next-hop fields in `MpReachNlri` | Already in std; `[u8; 16]` ↔ `Ipv6Addr` via `from` / `octets()` |
| `ipnetwork::Ipv6Network` | 0.20 (installed) | IPv6 prefix type for `nlri` and `withdrawn` vectors in the new variants | Same crate already used for `Ipv4Network` throughout; `Ipv6Network::new(addr, prefix_len)` API is identical to `Ipv4Network::new` |
| `crate::bgp::attributes::{AttrFlags, PathAttribute, UpdateParseError}` | internal | Extend `PathAttribute` enum; reuse flags and error types | Already the canonical attribute model in this codebase |

### Supporting (same file, no new crate)

| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| `ipnetwork::IpNetwork` | 0.20 | Enum over both families — useful in `ParsedUpdate` helper accessors if added | Use if `ParsedUpdate` grows unified accessor methods; not needed for Phase 17 minimal scope |

**Installation:** No new packages — `ipnetwork` 0.20 is already in `Cargo.toml` and exposes `Ipv6Network`. `std::net::Ipv6Addr` is stdlib.

---

## Architecture Patterns

### Recommended File Changes

```
src/bgp/
├── attributes.rs     ADD: MpReachNlri, MpUnreachNlri variants; MP_REACH_NLRI/MP_UNREACH_NLRI type constants
└── update.rs         ADD: parse_mp_reach_nlri(), parse_mp_unreach_nlri(), parse_nlri_list_v6()
                      EXTEND: parse_update() attribute dispatch + CODEC-05 conflict check
                      EXTEND: encode_attribute() with MpReachNlri and MpUnreachNlri arms
```

No other files need to change in this phase. `codec.rs`, `fsm.rs`, `capabilities.rs`, `messages.rs` are untouched.

### Pattern 1: New `PathAttribute` Variants (attributes.rs)

**What:** Add two typed enum variants. Use `Ipv6Addr` for the next-hop fields rather than raw `Vec<u8>`. This is consistent with how `NextHop(Ipv4Addr)` stores the IPv4 next-hop as a typed address rather than raw bytes.

**When to use:** Always — typed fields prevent length errors at the encoder and produce readable match arms in downstream RIB code.

```rust
// Source: RFC 4760 §3-4 wire format, architectural decision in ARCHITECTURE.md §1
use std::net::Ipv6Addr;
use ipnetwork::Ipv6Network;

pub enum PathAttribute {
    // ... existing variants unchanged ...

    /// RFC 4760 §3: MP_REACH_NLRI — carries IPv6 next-hop and advertised prefixes.
    /// Flags: OPTIONAL | NON-TRANSITIVE (0x80).
    MpReachNlri {
        afi: u16,
        safi: u8,
        next_hop_global: Ipv6Addr,
        /// RFC 2545 §2: present only for eBGP on directly connected IPv6 link.
        /// Absent (None) for iBGP and multihop sessions.
        next_hop_link_local: Option<Ipv6Addr>,
        nlri: Vec<Ipv6Network>,
    },

    /// RFC 4760 §4: MP_UNREACH_NLRI — carries withdrawn IPv6 prefixes.
    /// Flags: OPTIONAL | NON-TRANSITIVE (0x80).
    MpUnreachNlri {
        afi: u16,
        safi: u8,
        withdrawn: Vec<Ipv6Network>,
    },
}
```

Add to `attr_type` module:

```rust
// Source: RFC 4760 §2
pub const MP_REACH_NLRI: u8   = 14;
pub const MP_UNREACH_NLRI: u8 = 15;
```

### Pattern 2: RFC 4760 Wire Layout (parse logic)

**What:** Exact byte layout for parsing. Both attributes use the TLV framing that `parse_update` already handles (flags byte, type code, length, value). The value bytes have this structure:

**MP_REACH_NLRI value (type 14):**
```
Bytes 0-1:  AFI (big-endian u16)
Byte 2:     SAFI
Byte 3:     Next-Hop Length (16 or 32 for IPv6)
Bytes 4..3+nhlen: Next-hop address bytes
  - nhlen=16: 16 bytes global IPv6 address
  - nhlen=32: 16 bytes global + 16 bytes link-local
Byte 4+nhlen:  Reserved (SNPA count, always 0 for unicast — RFC 4760 §3)
Bytes 5+nhlen..: NLRI prefix list (same variable-length encoding as IPv4)
```

**MP_UNREACH_NLRI value (type 15):**
```
Bytes 0-1:  AFI (big-endian u16)
Byte 2:     SAFI
Bytes 3..:  Withdrawn prefix list (variable-length IPv6 NLRI format)
```

**IPv6 NLRI prefix encoding** (same scheme as IPv4, different max prefix-len):
```
For each prefix:
  Byte 0:   prefix_len (0..=128)
  Bytes 1..: ceil(prefix_len/8) address bytes (minimal encoding)
```

### Pattern 3: `parse_mp_reach_nlri` Function

**What:** Dedicated parser function added to `update.rs`, parallel to `parse_origin`, `parse_as_path`, etc.

```rust
// Source: RFC 4760 §3, RFC 2545 §2, PITFALLS.md §Pitfall 8 (FRR/BIRD :: / fe80::X pattern)
fn parse_mp_reach_nlri(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    // Minimum: AFI(2) + SAFI(1) + nhlen(1) + SNPA(1) = 5 bytes
    if value.len() < 5 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let afi = u16::from_be_bytes([value[0], value[1]]);
    let safi = value[2];
    let nh_len = value[3] as usize;
    if value.len() < 4 + nh_len + 1 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let nh_bytes = &value[4..4 + nh_len];

    let (next_hop_global, next_hop_link_local) = match nh_len {
        16 => {
            let addr = Ipv6Addr::from(<[u8; 16]>::try_from(nh_bytes)
                .map_err(|_| UpdateParseError::AttributeDiscard)?);
            (addr, None)
        }
        32 => {
            let global_bytes: [u8; 16] = nh_bytes[..16].try_into()
                .map_err(|_| UpdateParseError::AttributeDiscard)?;
            let ll_bytes: [u8; 16] = nh_bytes[16..].try_into()
                .map_err(|_| UpdateParseError::AttributeDiscard)?;
            let global = Ipv6Addr::from(global_bytes);
            let ll = Ipv6Addr::from(ll_bytes);
            // FRR/BIRD link-local-only sessions: global slot is :: (unspecified).
            // Treat the link-local slot as the effective primary next-hop.
            if global == Ipv6Addr::UNSPECIFIED {
                (ll, None)  // link-local becomes the sole next-hop
            } else {
                (global, Some(ll))
            }
        }
        _ => return Err(UpdateParseError::AttributeDiscard),
    };

    // Skip SNPA count byte (must be 0 for IPv6 unicast; presence is mandatory per RFC 4760 §3)
    let snpa_offset = 4 + nh_len;
    // _snpa = value[snpa_offset]; // always 0 for unicast, not validated here
    let nlri_start = snpa_offset + 1;
    let nlri = parse_nlri_list_v6(&value[nlri_start..])?;

    Ok(PathAttribute::MpReachNlri { afi, safi, next_hop_global, next_hop_link_local, nlri })
}
```

### Pattern 4: `parse_nlri_list_v6` Function

**What:** IPv6 variant of the existing `parse_nlri_list`. Validates prefix_len <= 128, reads up to 16 address bytes.

```rust
// Source: RFC 4760 §4, RFC 4271 §4.3 (NLRI encoding pattern, extended to IPv6)
fn parse_nlri_list_v6(data: &[u8]) -> Result<Vec<Ipv6Network>, UpdateParseError> {
    let mut prefixes = Vec::new();
    let mut cursor = 0;
    while cursor < data.len() {
        let prefix_len = data[cursor];
        cursor += 1;
        if prefix_len > 128 {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let octets = ((prefix_len as usize) + 7) / 8;
        if cursor + octets > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let mut addr_bytes = [0u8; 16];
        addr_bytes[..octets].copy_from_slice(&data[cursor..cursor + octets]);
        cursor += octets;
        let addr = Ipv6Addr::from(addr_bytes);
        let net = Ipv6Network::new(addr, prefix_len)
            .map_err(|_| UpdateParseError::TreatAsWithdraw)?;
        prefixes.push(net);
    }
    Ok(prefixes)
}
```

### Pattern 5: CODEC-05 Conflict Check in `parse_update`

**What:** After the attribute parsing loop, check for the illegal combination of `MpReachNlri` + `NextHop` in the same UPDATE.

```rust
// Source: RFC 4760 §5
// After the attribute loop, before parsing NLRI:
let has_mp_reach = attributes.iter().any(|a| matches!(a, PathAttribute::MpReachNlri { .. }));
let has_next_hop = attributes.iter().any(|a| matches!(a, PathAttribute::NextHop(_)));
if has_mp_reach && has_next_hop {
    return Err(UpdateParseError::TreatAsWithdraw);
}
```

### Pattern 6: `encode_attribute` arms for MP attributes

**What:** Encoding of `MpReachNlri` and `MpUnreachNlri`. Flags for both are `OPTIONAL` (0x80) only — non-transitive.

```rust
// Source: RFC 4760 §3-4
PathAttribute::MpReachNlri { afi, safi, next_hop_global, next_hop_link_local, nlri } => {
    let nh_bytes: Vec<u8> = match next_hop_link_local {
        Some(ll) => {
            let mut v = Vec::with_capacity(32);
            v.extend_from_slice(&next_hop_global.octets());
            v.extend_from_slice(&ll.octets());
            v
        }
        None => next_hop_global.octets().to_vec(),
    };
    let nh_len = nh_bytes.len() as u8; // 16 or 32

    let nlri_bytes: Vec<u8> = nlri.iter().flat_map(|net| {
        let plen = net.prefix();
        let octets = ((plen as usize) + 7) / 8;
        let mut prefix_bytes = vec![plen];
        prefix_bytes.extend_from_slice(&net.ip().octets()[..octets]);
        prefix_bytes
    }).collect();

    let mut value = Vec::new();
    value.extend_from_slice(&afi.to_be_bytes());
    value.push(*safi);
    value.push(nh_len);
    value.extend_from_slice(&nh_bytes);
    value.push(0u8); // SNPA count = 0
    value.extend_from_slice(&nlri_bytes);

    encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_REACH_NLRI, &value)
}

PathAttribute::MpUnreachNlri { afi, safi, withdrawn } => {
    let withdrawn_bytes: Vec<u8> = withdrawn.iter().flat_map(|net| {
        let plen = net.prefix();
        let octets = ((plen as usize) + 7) / 8;
        let mut prefix_bytes = vec![plen];
        prefix_bytes.extend_from_slice(&net.ip().octets()[..octets]);
        prefix_bytes
    }).collect();

    let mut value = Vec::new();
    value.extend_from_slice(&afi.to_be_bytes());
    value.push(*safi);
    value.extend_from_slice(&withdrawn_bytes);

    encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_UNREACH_NLRI, &value)
}
```

### Anti-Patterns to Avoid

- **Storing next-hop as `Vec<u8>`:** Raw bytes in the `PathAttribute` variant require all consumers to re-parse the length and interpret the bytes. Use `Ipv6Addr` fields — the type carries the format. The `:: / fe80::X` normalization happens once at parse time.

- **Emitting `NextHop(Ipv4Addr)` for IPv6 routes:** `PathAttribute::NextHop` encodes as type-3 (4-byte IPv4 only). For IPv6 routes the next-hop is exclusively inside `MpReachNlri`. Never widen `NextHop` to carry `IpAddr`.

- **Merging IPv6 NLRI into `ParsedUpdate.nlri: Vec<Ipv4Network>`:** The `MpReachNlri` variant is stored in `attributes` alongside other path attributes. The existing `ParsedUpdate` struct does NOT need new fields for Phase 17 — downstream (Phase 19 RIB) extracts `MpReachNlri` from `attributes` by matching on the variant. Do not add `mp_reach: Option<MpReachDecoded>` as a parallel field at this stage.

- **Always sending 32-byte next-hop with `::` global placeholder:** RFC 2545 §2 prohibits this when there is no real link-local to send. The encoder must only include `next_hop_link_local` when `Some`. For Phase 17 unit tests the encoder encodes whatever is in the struct fields; callers are responsible for setting them correctly.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| IPv6 prefix type | Custom `Ipv6Prefix` struct | `ipnetwork::Ipv6Network` | Already in Cargo.toml; has `new(addr, prefix_len)`, `ip()`, `prefix()` identical to `Ipv4Network` API |
| IPv6 address type | `[u8; 16]` stored directly in enum | `std::net::Ipv6Addr` | stdlib; `from([u8; 16])` and `octets()` conversions; human-readable Debug; `Ipv6Addr::UNSPECIFIED` constant for the `::` check |
| Attribute TLV framing | New encode function | Existing `encode_attr_tlv()` in `update.rs` | Handles EXT_LEN automatically; already tested |
| NLRI byte packing for IPv6 | New general NLRI encoder | Inline in `encode_attribute` arm | IPv6 NLRI encoding is structurally identical to IPv4 — 10 lines; no abstraction needed at this stage |

**Key insight:** The codebase already has the entire codec infrastructure — TLV framing, EXT_LEN handling, the attribute dispatch loop. Phase 17 is strictly additive: two new attribute parsers, one new prefix list parser, two new encode arms, two new `PathAttribute` variants, two new constants.

---

## Common Pitfalls

### Pitfall 1: Next-Hop Length 32 with `::` Global Placeholder
**What goes wrong:** FRR and BIRD encode link-local-only IPv6 sessions as 32-byte next-hop with the first 16 bytes zeroed (`::`) and the link-local address in bytes 16-31. An implementation that reads bytes 0-15 as the primary next-hop stores `::` and produces an unresolvable route.

**Why it happens:** RFC 2545 §3 does not explicitly call out this pattern. It is documented in FRR issue #4940 and confirmed in BIRD 2.x behavior.

**How to avoid:** In `parse_mp_reach_nlri`: if `nh_len == 32` and `global == Ipv6Addr::UNSPECIFIED`, use the link-local bytes (16-31) as the sole effective next-hop stored in `next_hop_global`. The `next_hop_link_local` field becomes `None` in this normalized form.

**Warning signs:** Parsed routes show `next_hop_global == ::` in unit tests or debug output.

### Pitfall 2: Sending Type-3 NEXT_HOP for IPv6 Routes
**What goes wrong:** RFC 4760 §5 prohibits `NEXT_HOP` (type code 3) when `MP_REACH_NLRI` is present. The existing `encode_attribute` for `NextHop(Ipv4Addr)` produces a type-3 TLV. If a future caller mistakenly adds both `NextHop` and `MpReachNlri` to the same `attributes` vector and passes it to `encode_update`, the peer sends a NOTIFICATION.

**Why it happens:** `PathAttribute::NextHop` is the existing IPv4 next-hop variant. It looks tempting to reuse.

**How to avoid:** CODEC-05 tests that the *parser* rejects the combination on inbound. The encoder itself does not need to suppress anything — it encodes whatever attributes it is given. The constraint is enforced by testing that callers never construct an `attributes` Vec with both variants for IPv6 routes. A unit test verifying the CODEC-05 parse-rejection path is the primary guard.

**Warning signs:** Peers responding with `NOTIFICATION: UPDATE Message Error / Malformed Attribute List`.

### Pitfall 3: SNPA Count Byte Not Consumed
**What goes wrong:** RFC 4760 §3 mandates a `Number of SNPAs` byte between the next-hop and the NLRI. For unicast this is always 0, but it must still be consumed from the buffer. Skipping it causes the NLRI prefix list parser to interpret the `0x00` byte as a prefix_len of 0, producing a valid `/0` prefix that the router then considers as a default route withdrawal.

**Why it happens:** SNPA (Sub-Network Point of Attachment) is a legacy concept from multipoint NBMA networks. Implementors reading RFC 4760 quickly scan past it.

**How to avoid:** After reading next-hop bytes, advance `cursor` by 1 to skip the SNPA count byte before calling `parse_nlri_list_v6`. The code example in Pattern 3 above includes this skip (`let nlri_start = snpa_offset + 1`).

**Warning signs:** Parsed NLRI contains a `2001:db8::/0` route (prefix_len = 0) when the wire has a real 48-bit prefix.

### Pitfall 4: `Ipv6Network::new` Returns Error for Host Bits Set
**What goes wrong:** Unlike `Ipv4Network::new`, the `ipnetwork` crate's `Ipv6Network::new` may return an error if host bits are set (non-canonical address). Some BGP speakers send non-canonical prefixes (e.g., `2001:db8::1/48` instead of `2001:db8::/48`).

**Why it happens:** The `ipnetwork` 0.20 API mirrors the IPv4 behavior for most cases, but IPv6 prefix canonicalization behavior at the boundary deserves testing.

**How to avoid:** After constructing `Ipv6Network::new(addr, prefix_len)`, propagate the error as `TreatAsWithdraw`, consistent with the IPv4 `parse_nlri_list` approach. Add a unit test with a non-canonical address to confirm the behavior.

---

## Code Examples

### RFC 4760 §3 — MP_REACH_NLRI Wire Layout for IPv6/Unicast (16-byte next-hop)

```
Attribute flags: 0x80 (OPTIONAL, non-transitive)
Type code:       14
Length:          variable

Value layout:
  0x00 0x02     AFI = 2 (IPv6)
  0x01          SAFI = 1 (unicast)
  0x10          Next-Hop Length = 16 (decimal)
  [16 bytes]    Global IPv6 next-hop address
  0x00          Number of SNPAs = 0 (mandatory, always 0 for unicast)
  [prefix list] Variable-length NLRI

Example for 2001:db8::/32 with next-hop 2001:db8::1:
  00 02 01 10
  20 01 0d b8 00 00 00 00 00 00 00 00 00 00 00 01  (next-hop: 2001:db8::1)
  00                                               (SNPA count)
  20 20 01 0d b8                                   (prefix: /32, 2001:db8:: in 4 bytes)
```

### RFC 4760 §4 — MP_UNREACH_NLRI Wire Layout for IPv6/Unicast

```
Attribute flags: 0x80 (OPTIONAL, non-transitive)
Type code:       15
Length:          variable

Value layout:
  0x00 0x02     AFI = 2 (IPv6)
  0x01          SAFI = 1 (unicast)
  [prefix list] Variable-length withdrawn NLRI (same format as reach)

IPv6 EoR marker (RFC 4724 §2) = MP_UNREACH_NLRI with empty prefix list:
  00 02 01       (AFI=2, SAFI=1, zero withdrawn prefixes)
```

### RFC 2545 §2 — Next-Hop Length Decision

```
Session type            NH length   Content
-------------------     ---------   -------
iBGP                    16 bytes    global IPv6 address only
eBGP multihop           16 bytes    global IPv6 address only
eBGP directly connected 32 bytes    global (16B) + link-local (16B)
link-local-only session 32 bytes    :: (16B, zeroed) + link-local (16B)
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Store MP_REACH/UNREACH as raw `Unknown { value: Vec<u8> }` | Typed `MpReachNlri` / `MpUnreachNlri` enum variants | This phase | RIB consumers get typed access, no re-parsing |
| No CODEC-05 check | `TreatAsWithdraw` on type-3 + MP_REACH_NLRI combination | This phase | RFC 4760 §5 compliance |

**Deprecated/outdated:**
- `MP_REACH_NLRI` as `Unknown` optional-transitive: before this phase it would be forwarded with the PARTIAL bit set; after this phase it is fully parsed. This is correct behavior — type 14 is OPTIONAL NON-TRANSITIVE (0x80 flags), not transitive, so the pre-existing `Unknown` path would have discarded it silently anyway.

---

## Open Questions

1. **`ParsedUpdate` struct: should new fields be added for Phase 17?**
   - What we know: ARCHITECTURE.md §1 recommends keeping MP_REACH/UNREACH in `attributes` and letting RIB dispatch inspect them. The PITFALLS.md §Pitfall 4 recommends adding `mp_reach` / `mp_unreach` fields to avoid family mixing.
   - What's unclear: Phase 17 is codec-only with no RIB. Adding `mp_reach`/`mp_unreach` helper fields to `ParsedUpdate` now would make Phase 19 easier but is not strictly required by CODEC-01 through CODEC-05.
   - Recommendation: Do NOT add new `ParsedUpdate` fields in Phase 17. Keep the two variants in `attributes`. This avoids breaking any existing tests that pattern-match on `ParsedUpdate`. Phase 19 can add the helper fields (or not) based on RIB dispatch needs.

2. **IPv6 NLRI prefix canonicalization on encode:**
   - What we know: Outbound encoding calls `net.ip().octets()[..octets]` to get the packed prefix bytes. If the `Ipv6Network` was stored non-canonically, this may emit extra host bits.
   - What's unclear: Whether `ipnetwork 0.20` canonicalizes on construction (`Ipv6Network::new`) or stores as-is.
   - Recommendation: Test with a non-canonical address (e.g., `Ipv6Network::new("2001:db8::1".parse().unwrap(), 32)`) in unit tests. If canonicalization is not automatic, add a mask step in `parse_nlri_list_v6`.

---

## Validation Architecture

### Test Framework

| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` (cargo test) |
| Config file | `Cargo.toml` (no separate test runner config) |
| Quick run command | `cargo test bgp::update` |
| Full suite command | `cargo test --lib` |

### Phase Requirements → Test Map

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CODEC-01 | `parse_update` produces `PathAttribute::MpReachNlri` with correct `afi`, `safi`, `next_hop_global`, `next_hop_link_local=None` and `nlri` from 16-byte next-hop wire bytes | unit | `cargo test bgp::update::tests::parse_mp_reach_nlri_16byte_nexthop` | ❌ Wave 0 |
| CODEC-01 | `parse_update` handles 32-byte next-hop (global + link-local) | unit | `cargo test bgp::update::tests::parse_mp_reach_nlri_32byte_nexthop` | ❌ Wave 0 |
| CODEC-01 | `parse_update` normalizes FRR/BIRD `:: / fe80::X` 32-byte pattern | unit | `cargo test bgp::update::tests::parse_mp_reach_nlri_ll_only_pattern` | ❌ Wave 0 |
| CODEC-02 | `parse_update` produces `PathAttribute::MpUnreachNlri` with correct prefix list | unit | `cargo test bgp::update::tests::parse_mp_unreach_nlri_with_prefixes` | ❌ Wave 0 |
| CODEC-02 | IPv6 EoR marker (empty MP_UNREACH_NLRI) parses without error | unit | `cargo test bgp::update::tests::parse_ipv6_eor_marker` | ❌ Wave 0 |
| CODEC-03 | `encode_attribute` for `MpReachNlri` with `next_hop_link_local=None` emits 16-byte next-hop | unit | `cargo test bgp::update::tests::encode_mp_reach_nlri_16byte_nexthop` | ❌ Wave 0 |
| CODEC-03 | `encode_attribute` for `MpReachNlri` with `next_hop_link_local=Some(...)` emits 32-byte next-hop | unit | `cargo test bgp::update::tests::encode_mp_reach_nlri_32byte_nexthop` | ❌ Wave 0 |
| CODEC-03/01 | Round-trip: encode then parse `MpReachNlri` produces identical struct | unit | `cargo test bgp::update::tests::mp_reach_nlri_round_trip` | ❌ Wave 0 |
| CODEC-04 | `encode_attribute` for `MpUnreachNlri` produces correct AFI+SAFI+prefix bytes | unit | `cargo test bgp::update::tests::encode_mp_unreach_nlri` | ❌ Wave 0 |
| CODEC-04/02 | Round-trip: encode then parse `MpUnreachNlri` produces identical struct | unit | `cargo test bgp::update::tests::mp_unreach_nlri_round_trip` | ❌ Wave 0 |
| CODEC-05 | `parse_update` returns `TreatAsWithdraw` when both `NextHop` (type 3) and `MpReachNlri` are present | unit | `cargo test bgp::update::tests::next_hop_and_mp_reach_nlri_rejected` | ❌ Wave 0 |

### Sampling Rate

- **Per task commit:** `cargo test bgp::update bgp::attributes`
- **Per wave merge:** `cargo test --lib`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps

- [ ] All 11 test functions above — all live in `src/bgp/update.rs` `#[cfg(test)]` module, none exist yet

*(No framework install needed — cargo test is already functional with the existing 306+ tests.)*

---

## Sources

### Primary (HIGH confidence)

- RFC 4760 — Multiprotocol Extensions for BGP-4, §3 (MP_REACH_NLRI wire format), §4 (MP_UNREACH_NLRI), §5 (NEXT_HOP prohibition), §2 (type codes 14/15)
- RFC 2545 — Use of BGP-4 Multiprotocol Extensions for IPv6, §2 (next-hop length rules 16 vs 32 bytes), §3 (no type-3 NEXT_HOP for IPv6)
- RFC 4724 §2 — IPv6 EoR = MP_UNREACH_NLRI{AFI=2,SAFI=1,withdrawn=[]}
- `.planning/research/ARCHITECTURE.md` §1 (Wire Codec / PathAttribute design) — direct codebase research
- `.planning/research/PITFALLS.md` §Pitfall 2, 3, 4, 8 — verified pitfalls with exact FRR issue numbers
- `src/bgp/attributes.rs` — current `PathAttribute` enum, `AttrFlags`, `attr_type` module (direct code read)
- `src/bgp/update.rs` — current `parse_update`, `parse_nlri_list`, `encode_update`, `encode_attr_tlv` (direct code read)
- `ipnetwork` 0.20 docs — `Ipv6Network::new(addr, prefix)` API confirmation

### Secondary (MEDIUM confidence)

- FRR issue #4940 — confirmed `::` placeholder pattern for link-local-only sessions (referenced in PITFALLS.md, verified as real production behavior)
- FRR issue #6259 — BIRD-to-FRR link-local peering issue confirming `:: / fe80::X` 32-byte encoding

### Tertiary (LOW confidence)

- None applicable for this phase — all key claims have RFC or codebase backing.

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — zero new dependencies; `ipnetwork 0.20` and `Ipv6Addr` stdlib confirmed
- Architecture: HIGH — derived from direct codebase reading + RFC text + prior ARCHITECTURE.md research
- Pitfalls: HIGH — RFC-verified + FRR issue tracker + prior PITFALLS.md research

**Research date:** 2026-03-22
**Valid until:** 2026-06-22 (stable domain — RFC 4760/2545 are final RFCs; `ipnetwork` 0.20 API is stable)
