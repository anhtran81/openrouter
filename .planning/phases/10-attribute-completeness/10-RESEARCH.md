# Phase 10: Attribute Completeness - Research

**Researched:** 2026-03-20
**Domain:** BGP path attribute parsing, encoding, and pipeline forwarding (RFC 4271, 4360, 8092, 6793)
**Confidence:** HIGH

---

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
None — all implementation choices are at Claude's discretion. RFCs define exact behavior:
- RFC 4271 §5.1.8 for PARTIAL bit handling on unknown optional-transitive attrs
- RFC 4360 for Extended Communities encoding (8-byte type+value)
- RFC 8092 for Large Communities encoding (12-byte global-admin+local-data-1+local-data-2)
- RFC 6793 §4.2.3 for AS4_PATH/AS4_AGGREGATOR canonical reconstruction
- ATOMIC_AGGREGATE and AGGREGATOR already implemented — verify re-advertisement path

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase.

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within phase scope.
</user_constraints>

---

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|-----------------|
| ATTR-01 | Router correctly forwards unknown optional-transitive attributes with PARTIAL bit set | Unknown branch in parse_update TLV loop must store in PathAttribute::Unknown and set PARTIAL bit; encode_attribute already handles Unknown round-trip |
| ATTR-02 | Router parses Extended Communities (RFC 4360, type 16) into typed variant | Add PathAttribute::ExtCommunity(Vec<[u8;8]>), parse_ext_community() function, type code 16 in attr_type module |
| ATTR-03 | Router passes Extended Communities through on re-advertisement | encode_attribute match arm for ExtCommunity; no stripping in apply_ebgp_outbound_attrs or apply_ibgp_outbound_attrs |
| ATTR-04 | Router parses Large Communities (RFC 8092, type 32) into typed variant | Add PathAttribute::LargeCommunity(Vec<LargeCommunity>), parse_large_community() function, type code 32 in attr_type module |
| ATTR-05 | Router passes Large Communities through on re-advertisement | encode_attribute match arm for LargeCommunity; no stripping in outbound path |
| ATTR-06 | Router encodes ATOMIC_AGGREGATE on UPDATE re-advertisement | Already parsed and encoded; need to verify it flows through Adj-RIB-In → Loc-RIB → Adj-RIB-Out without being dropped |
| ATTR-07 | Router encodes AGGREGATOR on UPDATE re-advertisement (4-byte/2-byte ASN aware) | Already parsed (8-byte with u32 ASN); verify same pass-through, plus 2-byte encoding for 2-byte-only eBGP peers |
| ATTR-08 | Router preserves PARTIAL bit on re-advertised attributes per RFC 4271 §5.1.8 | Current Unknown branch returns TreatAsWithdraw — must be corrected to store+forward with PARTIAL set |
| SESS-01 | Router parses AS4_PATH (type 17) and reconstructs canonical AS_PATH per RFC 6793 §4.2.3 | Add PathAttribute::As4Path(AsPath), parse using existing AsPath struct; reconstruct after both type 2 and type 17 are in attribute list |
| SESS-02 | Router parses AS4_AGGREGATOR (type 18) and uses it for AGGREGATOR reconstruction | Add PathAttribute::As4Aggregator { asn: u32, addr: Ipv4Addr }; reconstruct Aggregator by preferring As4Aggregator |
| SESS-03 | Router strips AS4_PATH/AS4_AGGREGATOR from Adj-RIB-Out to 4-byte peers | Filter As4Path and As4Aggregator variants in apply_ebgp_outbound_attrs for 4-byte-capable peers; retain for 2-byte-only peers |
</phase_requirements>

---

## Summary

Phase 10 completes the BGP attribute pipeline. Three independent problems are addressed:

**Problem 1 — Unknown optional-transitive forwarding (ATTR-01, ATTR-08):** The current `parse_update()` TLV dispatch `_ =>` arm incorrectly returns `TreatAsWithdraw` for unknown optional-transitive attributes. RFC 4271 §5.1.8 requires these to be forwarded with the PARTIAL bit set. The `PathAttribute::Unknown` variant and `encode_attr_tlv()` already handle encoding correctly; only the parse-side dispatch needs to be fixed.

**Problem 2 — Extended and Large Community attribute types (ATTR-02..05):** Type codes 16 and 32 are not yet in the `attr_type` module and the `PathAttribute` enum has no corresponding variants. These must be added with parse and encode functions following the existing `parse_community()` / `encode_attribute` pattern. The wire formats are simple fixed-size structs: 8 bytes per Extended Community entry (RFC 4360), 12 bytes per Large Community entry (RFC 8092). No new crates needed.

**Problem 3 — AS4_PATH/AS4_AGGREGATOR reconstruction (SESS-01..03):** When our router receives a route from a 2-byte-only peer, the peer puts `AS_TRANS` (23456) placeholders in AS_PATH for ASNs > 65535 and carries the full path in AS4_PATH (type 17). RFC 6793 §4.2.3 specifies how to reconstruct the canonical path. The session layer needs to know whether the remote peer is 4-byte-capable so Adj-RIB-Out can decide whether to include or strip AS4_PATH/AS4_AGGREGATOR.

**Primary recommendation:** Implement in three waves: (1) fix unknown optional-transitive forwarding, (2) add Extended and Large Community types, (3) add AS4_PATH/AS4_AGGREGATOR with RFC 6793 reconstruction. Each wave is independently testable with unit tests before integration.

---

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| bitflags | 2.x | AttrFlags: OPTIONAL, TRANSITIVE, PARTIAL, EXT_LEN | Already present; flags manipulation exactly right for attribute flag byte |
| std byte slices | built-in | Attribute value parsing via index/slice/try_into | All existing attribute parsers use this pattern; nom not needed at attribute scale |

### No New Crates Required
All Phase 10 work is pure protocol logic. The existing stack (`bitflags`, `bytes`, `nom`, `thiserror`) is sufficient. Verified against project STACK.md research.

**Installation:** No changes to Cargo.toml needed.

---

## Architecture Patterns

### Recommended Project Structure
No new files needed. All changes go into existing files:

```
src/
├── bgp/
│   ├── attributes.rs    # Add new PathAttribute variants + attr_type constants
│   └── update.rs        # Add parse_* functions, fix _ => arm, add encode arms
└── rib/
    └── manager.rs       # Strip As4Path/As4Aggregator in apply_ebgp_outbound_attrs
                         # Add reconstruct_as4_path() helper for inbound
```

### Pattern 1: Attribute Type Addition
**What:** Each new attribute type follows the same three-step pattern established by all existing types.
**When to use:** Every new attribute type (ExtCommunity, LargeCommunity, As4Path, As4Aggregator).
**Steps:**
1. Add constant to `attr_type` module in `attributes.rs`
2. Add variant to `PathAttribute` enum in `attributes.rs`
3. Add `parse_*()` function and `encode_attribute()` match arm in `update.rs`

```rust
// Step 1: attributes.rs — attr_type module
pub const EXT_COMMUNITY: u8   = 16;
pub const AS4_PATH: u8        = 17;
pub const AS4_AGGREGATOR: u8  = 18;
pub const LARGE_COMMUNITY: u8 = 32;

// Step 2: attributes.rs — PathAttribute enum
pub struct LargeCommunity {
    pub global_admin: u32,
    pub local_data_1: u32,
    pub local_data_2: u32,
}

pub enum PathAttribute {
    // ... existing variants ...
    ExtCommunity(Vec<[u8; 8]>),               // type 16, RFC 4360
    LargeCommunity(Vec<LargeCommunity>),       // type 32, RFC 8092
    As4Path(AsPath),                           // type 17, RFC 6793
    As4Aggregator { asn: u32, addr: Ipv4Addr }, // type 18, RFC 6793
}
```

### Pattern 2: Unknown Optional-Transitive Forwarding (RFC 4271 §5.1.8)
**What:** The `_ =>` catch-all in the TLV loop must store unknown attributes in `PathAttribute::Unknown` with the PARTIAL bit set if the attribute is optional-transitive. The PARTIAL bit is set by the *forwarding* router (the one that doesn't understand the attribute), not by the originator.
**When to use:** Any attribute with OPTIONAL=1 and TRANSITIVE=1 that has an unknown type code.

```rust
// In parse_update() TLV loop, replace the _ => arm:
_ => {
    let is_optional   = flags.contains(AttrFlags::OPTIONAL);
    let is_transitive = flags.contains(AttrFlags::TRANSITIVE);
    if is_optional && is_transitive {
        // RFC 4271 §5.1.8: forward with PARTIAL bit set
        let forwarding_flags = flags_byte | AttrFlags::PARTIAL.bits();
        PathAttribute::Unknown {
            flags: forwarding_flags,
            type_code,
            value: value.to_vec(),
        }
    } else if is_optional && !is_transitive {
        // Non-transitive unknown optional: discard silently
        continue; // skip adding to attributes vec
    } else {
        // Well-known unknown: treat as session reset (RFC 7606)
        return Err(UpdateParseError::TreatAsWithdraw);
    }
}
```

Note: `continue` requires restructuring the loop slightly — the current code pushes `attr` after the match, so the skip must either use a sentinel or restructure the match to return `Option<PathAttribute>`.

### Pattern 3: Extended Community Wire Format (RFC 4360)
**What:** Type 16. Attribute body is N × 8 bytes. Each 8-byte unit is an opaque community value. The high 2 bytes are type/subtype; the low 6 bytes are value. For forwarding purposes, the entire 8-byte unit is preserved as `[u8; 8]`.

```rust
fn parse_ext_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() % 8 != 0 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let communities: Vec<[u8; 8]> = value
        .chunks(8)
        .map(|c| c.try_into().unwrap())
        .collect();
    Ok(PathAttribute::ExtCommunity(communities))
}

// Encoding:
PathAttribute::ExtCommunity(communities) => {
    let value: Vec<u8> = communities.iter().flat_map(|c| c.iter().cloned()).collect();
    encode_attr_tlv(
        (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
        attr_type::EXT_COMMUNITY,
        &value,
    )
}
```

### Pattern 4: Large Community Wire Format (RFC 8092)
**What:** Type 32. Attribute body is N × 12 bytes. Each 12-byte unit is: Global Administrator (4 bytes, u32) + Local Data Part 1 (4 bytes, u32) + Local Data Part 2 (4 bytes, u32).

```rust
fn parse_large_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() % 12 != 0 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let communities = value.chunks(12).map(|c| LargeCommunity {
        global_admin: u32::from_be_bytes(c[0..4].try_into().unwrap()),
        local_data_1: u32::from_be_bytes(c[4..8].try_into().unwrap()),
        local_data_2: u32::from_be_bytes(c[8..12].try_into().unwrap()),
    }).collect();
    Ok(PathAttribute::LargeCommunity(communities))
}
```

RFC 8092 §3: flags are OPTIONAL | TRANSITIVE (0xC0). Length is always a multiple of 12. Malformed (non-multiple-of-12): AttributeDiscard per RFC 7606.

### Pattern 5: AS4_PATH Reconstruction (RFC 6793 §4.2.3)
**What:** When both AS_PATH (type 2) and AS4_PATH (type 17) are present in an UPDATE, a 4-byte-capable router must reconstruct the canonical AS_PATH. The algorithm:
1. Count the number of AS_TRANS (23456) occurrences in AS_PATH.
2. Replace trailing AS_PATH segments with AS4_PATH segments, matching count.
3. The resulting merged path is the canonical AS_PATH stored in Adj-RIB-In.
4. The As4Path attribute variant is discarded after reconstruction.

**When to use:** At inbound UPDATE processing time, after parsing the full attribute list — not during TLV parsing.

```rust
/// RFC 6793 §4.2.3: merge AS_PATH + AS4_PATH into canonical AS_PATH.
/// Called after parse_update() returns, before storing to Adj-RIB-In.
fn reconstruct_as4_path(attributes: &mut Vec<PathAttribute>) {
    // Find positions of As4Path and AsPath
    let as4_path = attributes.iter().find_map(|a| {
        if let PathAttribute::As4Path(p) = a { Some(p.clone()) } else { None }
    });
    let as4_path = match as4_path {
        Some(p) => p,
        None => return, // No AS4_PATH — nothing to reconstruct
    };

    // Count AS_TRANS in AS_PATH
    let as_path_pos = attributes.iter().position(|a| matches!(a, PathAttribute::AsPath(_)));
    if let Some(pos) = as_path_pos {
        if let PathAttribute::AsPath(ref mut path) = attributes[pos] {
            // RFC 6793 §4.2.3: replace the rightmost N segments of AS_PATH
            // where N = number of AS in AS4_PATH
            merge_as4_path(path, &as4_path);
        }
    }

    // Remove As4Path after reconstruction
    attributes.retain(|a| !matches!(a, PathAttribute::As4Path(_)));
}
```

The exact merge algorithm: count total ASNs in AS4_PATH. Walk AS_PATH from right to left, replacing 2-byte placeholder ASNs with 4-byte values from AS4_PATH right-to-left. RFC 6793 §4.2.3 paragraph 3 specifies this precisely.

### Pattern 6: AGGREGATOR 2-byte/4-byte Awareness (ATTR-07)
**What:** AGGREGATOR is already parsed as `Aggregator { asn: u32, addr: Ipv4Addr }` with an 8-byte body (4-byte ASN). When re-advertising to a 2-byte-only peer, the AGGREGATOR must be encoded with only a 2-byte ASN field (6-byte total). For 4-byte peers, keep the 8-byte encoding.

This requires knowing the target peer's capability at encode time. The `apply_ebgp_outbound_attrs` function needs a `peer_is_4byte_capable: bool` parameter, or encoding must happen after per-peer capability lookup.

### Pattern 7: AS4_PATH/AS4_AGGREGATOR Stripping (SESS-03)
**What:** When advertising to a 4-byte-capable peer, strip As4Path and As4Aggregator (they are implementation artifacts). When advertising to a 2-byte-only peer, include As4Path if the path contains ASNs > 65535.

This logic lives in `apply_ebgp_outbound_attrs`. It currently has no awareness of peer capability. A `peer_is_4byte` flag must be threaded through.

### Anti-Patterns to Avoid
- **Parsing AS4_PATH inside the TLV loop with reconstruction:** Do reconstruction as a post-parse step after the full attribute list is available. Doing it mid-parse would require lookahead.
- **Storing both AS_PATH and As4Path in Adj-RIB-In after reconstruction:** After reconstruction, only the canonical AsPath should remain. Strip As4Path.
- **Silently discarding unknown optional-transitive attributes:** This is the current bug. MUST be forwarded with PARTIAL bit set.
- **Using nom combinators for fixed-size attribute parsing:** The existing style (slice + try_into) is simpler and faster for attributes with known fixed field sizes.
- **Modifying attributes in-place in Loc-RIB:** The apply_*_outbound_attrs functions already clone routes. Do not change this pattern.

---

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| PARTIAL bit setting | Custom flag computation | `flags_byte \| AttrFlags::PARTIAL.bits()` | AttrFlags bitflags already define PARTIAL = 0x20 |
| Extended Community type decode | Custom type/subtype parser for Phase 10 | Store as `[u8; 8]` opaque | Phase 12 (policy) will add type-aware matching; Phase 10 only needs forwarding |
| Large Community display | Custom Display impl | Defer to Phase 12 | Phase 10 only needs parse/encode for forwarding |
| AS4 reconstruction | Custom path merge algorithm | Follow RFC 6793 §4.2.3 exactly | The RFC specifies the exact algorithm; no room for creativity |

**Key insight:** Extended and Large Communities are opaque byte arrays for Phase 10. Phase 12 (policy) will add type-aware matching and set operations. Don't decode community type/subtype fields now.

---

## Common Pitfalls

### Pitfall 1: PARTIAL Bit — Who Sets It?
**What goes wrong:** Thinking the originator sets PARTIAL; actually the forwarding router sets it.
**Why it happens:** RFC 4271 §5.1.8 is subtly written: "if the router is not the originator of this attribute, then the Partial bit ... MUST be set to 1."
**How to avoid:** When storing an unknown optional-transitive attribute in `PathAttribute::Unknown`, always OR the PARTIAL bit into the flags field before storing. The `encode_attribute` Unknown arm re-encodes with whatever flags were stored, so the bit propagates correctly.
**Warning signs:** Test showing unknown optional-transitive received with PARTIAL=0 is re-advertised with PARTIAL=0. Should be PARTIAL=1.

### Pitfall 2: AS_PATH Reconstruction — When No AS4_PATH Is Present
**What goes wrong:** Calling reconstruction code when the peer is already 4-byte-capable (no AS4_PATH will be present) and tripping on missing data.
**Why it happens:** AS4_PATH is only sent by 2-byte peers. 4-byte peers carry full ASNs in AS_PATH natively.
**How to avoid:** `reconstruct_as4_path()` is a no-op when no As4Path variant is present in the attribute list. Guard with an early return.
**Warning signs:** Panics when processing routes from normal FRR peers (all ASNs < 65535, no AS4_PATH).

### Pitfall 3: AS4_PATH Is Not Stripped Before Re-advertising to 4-byte Peers
**What goes wrong:** As4Path variant leaks into Adj-RIB-Out for 4-byte peers.
**Why it happens:** `apply_ebgp_outbound_attrs` doesn't know peer capability.
**How to avoid:** Add `peer_is_4byte: bool` to `apply_ebgp_outbound_attrs` signature. Strip As4Path/As4Aggregator when peer is 4-byte-capable.
**Warning signs:** Wireshark shows type-17 attribute in UPDATE to FRR peer with 4-byte ASN capability.

### Pitfall 4: AGGREGATOR Wire Format — 6 bytes vs 8 bytes
**What goes wrong:** Always encoding AGGREGATOR as 8 bytes (4-byte ASN + 4-byte IP) even to 2-byte peers.
**Why it happens:** The current `parse_aggregator` only accepts exactly 8 bytes. This is correct for 4-byte peers. But 2-byte peers send and expect 6 bytes (2-byte ASN + 4-byte IP).
**How to avoid:** In `parse_aggregator`, accept both 6 bytes (2-byte ASN) and 8 bytes (4-byte ASN). In `encode_attribute`, check peer capability at encode time.
**Warning signs:** AGGREGATOR parse errors in Wireshark when receiving from FRR configured with 2-byte ASN.

### Pitfall 5: EXT_LEN Flag on Extended/Large Community Attributes
**What goes wrong:** Extended communities with > 255 bytes (> 31 communities) not encoded with 2-byte length.
**Why it happens:** Forgetting that EXT_LEN applies to any attribute whose value exceeds 255 bytes.
**How to avoid:** Always use `encode_attr_tlv()` for ExtCommunity and LargeCommunity — it handles EXT_LEN automatically.
**Warning signs:** UPDATE parse failure on routes with many Extended Communities.

### Pitfall 6: Unknown Attribute `continue` — Loop Structure
**What goes wrong:** Compiler error when trying to `continue` inside a match arm that produces a value used after the match.
**Why it happens:** The current parse loop is: `let attr = match type_code { ... }; attributes.push(attr);`. A `continue` inside the match arm is not valid when the match is an expression.
**How to avoid:** Restructure the dispatch to return `Option<PathAttribute>` — `None` means skip (non-transitive unknown optional), `Some(attr)` means push. Or use a helper enum. Either pattern is idiomatic.

### Pitfall 7: Lab Topology — 2-byte ASN Gap
**What goes wrong:** AS4_PATH bugs are invisible because all current lab ASNs are < 65535.
**Why it happens:** The Containerlab topology uses ASNs 65001–65004 (all 2-byte range). AS4_PATH is only generated when a 2-byte-only intermediate peer encounters ASNs > 65535.
**How to avoid:** For SESS-01..03 acceptance testing, configure one FRR node in the lab as 2-byte-only (disable 4-byte ASN capability in frr.conf) and set the openrouter local_as > 65535. This forces AS_TRANS in the UPDATE and exercises the reconstruction path.
**Warning signs:** Tests pass but AS4 reconstruction code is never executed.

---

## Code Examples

### Extended Community Parse and Encode (RFC 4360)
```rust
// Source: RFC 4360 §3 (8-byte per community, OPTIONAL | TRANSITIVE)
fn parse_ext_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() % 8 != 0 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let communities: Vec<[u8; 8]> = value
        .chunks(8)
        .map(|c| c.try_into().expect("chunk is exactly 8"))
        .collect();
    Ok(PathAttribute::ExtCommunity(communities))
}
```

### Large Community Parse (RFC 8092)
```rust
// Source: RFC 8092 §3 (12-byte per community: global_admin(4) + ld1(4) + ld2(4))
fn parse_large_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() % 12 != 0 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let communities = value.chunks(12).map(|c| LargeCommunity {
        global_admin: u32::from_be_bytes(c[0..4].try_into().unwrap()),
        local_data_1: u32::from_be_bytes(c[4..8].try_into().unwrap()),
        local_data_2: u32::from_be_bytes(c[8..12].try_into().unwrap()),
    }).collect();
    Ok(PathAttribute::LargeCommunity(communities))
}
```

### Unknown Optional-Transitive Forwarding Fix
```rust
// Replaces the current _ => arm in parse_update() TLV dispatch
// Source: RFC 4271 §5.1.8
_ => {
    let is_optional   = flags.contains(AttrFlags::OPTIONAL);
    let is_transitive = flags.contains(AttrFlags::TRANSITIVE);
    if is_optional && is_transitive {
        // Set PARTIAL bit for forwarded unknown optional-transitive attrs
        let forwarding_flags = flags_byte | AttrFlags::PARTIAL.bits();
        Some(PathAttribute::Unknown {
            flags: forwarding_flags,
            type_code,
            value: value.to_vec(),
        })
    } else if is_optional {
        // Non-transitive unknown optional: discard (RFC 4271 §5.1.8)
        None  // caller skips push
    } else {
        // Well-known unknown: treat as session reset
        return Err(UpdateParseError::TreatAsWithdraw);
    }
}
```

### AS4_PATH Canonical Reconstruction (RFC 6793 §4.2.3)
```rust
// Source: RFC 6793 §4.2.3
// Called after parse_update(), before Adj-RIB-In insertion
fn reconstruct_as4_path(attributes: &mut Vec<PathAttribute>) {
    let as4 = match attributes.iter().find_map(|a| {
        if let PathAttribute::As4Path(p) = a { Some(p.clone()) } else { None }
    }) {
        Some(p) => p,
        None => return,
    };

    if let Some(PathAttribute::AsPath(ref mut path)) = attributes
        .iter_mut()
        .find(|a| matches!(a, PathAttribute::AsPath(_)))
    {
        // RFC 6793 §4.2.3: count ASNs in AS4_PATH
        let as4_count: usize = as4.0.iter().map(|seg| match seg {
            AsPathSegment::Sequence(v) => v.len(),
            AsPathSegment::Set(v) => v.len(),
        }).sum();

        // Replace the rightmost as4_count entries in AS_PATH with AS4_PATH
        // Implementation: rebuild path segments from AS4_PATH for replaced portion
        // (exact merge logic depends on segment boundaries — see RFC 6793 §4.2.3 para 3)
        merge_as4_into_as_path(path, &as4, as4_count);
    }

    // Strip As4Path after reconstruction
    attributes.retain(|a| !matches!(a, PathAttribute::As4Path(_)));
}
```

### Stripping AS4_PATH/AS4_AGGREGATOR for 4-byte Peers
```rust
// In apply_ebgp_outbound_attrs, add peer_is_4byte parameter:
fn apply_ebgp_outbound_attrs(
    mut route: Route,
    local_as: u32,
    local_address: Ipv4Addr,
    peer_is_4byte: bool,
) -> Route {
    // ... existing AS_PATH and NEXT_HOP logic ...

    if peer_is_4byte {
        // 4-byte peer: strip AS4_PATH/AS4_AGGREGATOR (they understand native 4-byte ASNs)
        route.attributes.retain(|a| !matches!(
            a,
            PathAttribute::As4Path(_) | PathAttribute::As4Aggregator { .. }
        ));
    }
    // For 2-byte peers: As4Path is forwarded as-is (they need it for reconstruction)
    route
}
```

---

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Silently drop unknown optional-transitive | Forward with PARTIAL bit set | RFC 4271 original spec | This is what ATTR-01/ATTR-08 fix |
| 2-byte AS_PATH only | 4-byte AS_PATH with AS4_PATH for 2-byte peers | RFC 6793 (2012) | SESS-01..03 |
| Community (type 8) only | Extended (type 16), Large (type 32), standard (type 8) | RFC 4360 (2006), RFC 8092 (2017) | ATTR-02..05 |

**Current codebase state:**
- `PathAttribute::Unknown` variant: EXISTS — encode side already works
- `PathAttribute::AtomicAggregate` and `PathAttribute::Aggregator`: EXISTS and parsed/encoded — verify pass-through
- Unknown optional-transitive dispatch: BROKEN — returns TreatAsWithdraw instead of forwarding
- ExtCommunity, LargeCommunity, As4Path, As4Aggregator variants: MISSING
- AS4 reconstruction: MISSING
- AGGREGATOR 6-byte parse (2-byte peer): MISSING (only 8-byte accepted)

---

## ATOMIC_AGGREGATE and AGGREGATOR Pass-Through Verification

From code inspection of `manager.rs`, the `apply_ebgp_outbound_attrs` function only explicitly strips `LocalPref`, `OriginatorId`, and `ClusterList`. The `_ => {}` arm means all other attributes (including `AtomicAggregate` and `Aggregator`) pass through unchanged. Similarly, `apply_ibgp_outbound_attrs` only rewrites `NextHop`.

**ATTR-06 and ATTR-07 are effectively already implemented** at the pipeline level — the attributes flow through. The verification task is to confirm this with a unit test in `manager.rs` that builds a route with `AtomicAggregate` and `Aggregator` and checks they survive `apply_ebgp_outbound_attrs`. No code changes needed for these two requirements, only tests.

---

## Open Questions

1. **AGGREGATOR 2-byte encoding for 2-byte-only peers**
   - What we know: Current `parse_aggregator` rejects 6-byte AGGREGATOR bodies. FRR in 2-byte mode sends 6-byte AGGREGATOR.
   - What's unclear: Whether the current lab topology has any FRR node configured as 2-byte-only (lab uses ASNs < 65535 but FRR still advertises 4-byte capability by default).
   - Recommendation: Accept both 6-byte and 8-byte in `parse_aggregator`. Defer per-peer encode logic if no 2-byte peer is in the lab.

2. **Where to call `reconstruct_as4_path`**
   - What we know: It must run after `parse_update()` returns and before the route is inserted into Adj-RIB-In.
   - What's unclear: The session.rs code calls `parse_update()` and sends `RibCommand::UpdateReceived`. The reconstruction could happen in session.rs (just after parse) or in `rib/manager.rs` (when handling UpdateReceived).
   - Recommendation: Put it in `rib/manager.rs` where UPDATE processing logic lives; keep session.rs as a thin message pump.

3. **Lab topology 2-byte ASN scenario**
   - What we know: STATE.md documents the gap: "current Containerlab uses ASNs < 65535, making AS4_PATH bugs invisible."
   - What's unclear: Whether adding a topology variant or reconfiguring an existing FRR node is cleaner.
   - Recommendation: Add a `frr.conf` variant for frr-1 that disables 4-byte ASN capability (`no bgp capability as4`) and uses a 2-byte ASN, to test the AS_TRANS path.

---

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in (`cargo test`) |
| Config file | `Cargo.toml` — `[dev-dependencies]` section |
| Quick run command | `cargo test -p openrouter bgp::update` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| ATTR-01 | Unknown optional-transitive is stored as PathAttribute::Unknown | unit | `cargo test -p openrouter unknown_optional_transitive_forwarded` | ❌ Wave 0 |
| ATTR-02 | ExtCommunity parses 8-byte entries | unit | `cargo test -p openrouter parse_ext_community` | ❌ Wave 0 |
| ATTR-03 | ExtCommunity round-trips through encode_update/parse_update | unit | `cargo test -p openrouter ext_community_round_trip` | ❌ Wave 0 |
| ATTR-04 | LargeCommunity parses 12-byte entries | unit | `cargo test -p openrouter parse_large_community` | ❌ Wave 0 |
| ATTR-05 | LargeCommunity round-trips through encode_update/parse_update | unit | `cargo test -p openrouter large_community_round_trip` | ❌ Wave 0 |
| ATTR-06 | AtomicAggregate survives apply_ebgp_outbound_attrs | unit | `cargo test -p openrouter atomic_aggregate_passes_through` | ❌ Wave 0 |
| ATTR-07 | Aggregator survives apply_ebgp_outbound_attrs | unit | `cargo test -p openrouter aggregator_passes_through` | ❌ Wave 0 |
| ATTR-08 | PARTIAL bit is set on forwarded unknown optional-transitive | unit | `cargo test -p openrouter partial_bit_set_on_forwarded` | ❌ Wave 0 |
| SESS-01 | As4Path parsed as PathAttribute::As4Path | unit | `cargo test -p openrouter parse_as4_path` | ❌ Wave 0 |
| SESS-01 | Canonical AS_PATH reconstructed per RFC 6793 §4.2.3 | unit | `cargo test -p openrouter as4_path_reconstruction` | ❌ Wave 0 |
| SESS-02 | As4Aggregator parsed; AGGREGATOR reconstructed | unit | `cargo test -p openrouter as4_aggregator_reconstruction` | ❌ Wave 0 |
| SESS-03 | As4Path/As4Aggregator stripped from outbound to 4-byte peers | unit | `cargo test -p openrouter strip_as4_for_4byte_peer` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test -p openrouter bgp::update`
- **Per wave merge:** `cargo test`
- **Phase gate:** Full suite green before `/gsd:verify-work`

### Wave 0 Gaps
- All test functions listed above are new — they must be added within the relevant `#[cfg(test)]` modules in `src/bgp/update.rs` and `src/rib/manager.rs`
- No new test files needed — use existing test module structure

---

## Sources

### Primary (HIGH confidence)
- Code inspection: `src/bgp/attributes.rs` — existing PathAttribute enum, AttrFlags, attr_type constants
- Code inspection: `src/bgp/update.rs` — existing TLV loop, encode_attribute, Unknown arm bug confirmed
- Code inspection: `src/rib/manager.rs` — apply_ebgp_outbound_attrs, ATOMIC_AGGREGATE/AGGREGATOR pass-through confirmed
- Code inspection: `src/bgp/messages.rs` — AS_TRANS = 23456, confirmed
- Code inspection: `src/bgp/capabilities.rs` — FourOctetAsn capability already negotiated
- RFC 4271 §5.1.8 — unknown optional-transitive attribute forwarding with PARTIAL bit
- RFC 4360 §3 — Extended Communities 8-byte wire format
- RFC 8092 §3 — Large Communities 12-byte wire format
- RFC 6793 §4.2.3 — AS4_PATH/AS4_AGGREGATOR reconstruction algorithm
- `.planning/research/STACK.md` — no new crates required, verified 2026-03-20

### Secondary (MEDIUM confidence)
- STATE.md documented concern: 2-byte ASN lab gap (AS4_PATH bugs invisible with current topology)
- CONTEXT.md: AGGREGATOR already implemented, verify re-advertisement path

### Tertiary (LOW confidence)
- None

---

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — no new crates, all logic uses existing bitflags/slice patterns
- Architecture: HIGH — extends established patterns (attr_type constants, parse_* functions, encode_attribute arms)
- Pitfalls: HIGH — confirmed from direct code inspection (unknown arm bug is visible in update.rs line 325, AGGREGATOR 8-byte-only is visible in parse_aggregator)
- AS4 reconstruction algorithm: HIGH — RFC 6793 §4.2.3 is precise and unambiguous

**Research date:** 2026-03-20
**Valid until:** 2026-06-20 (stable RFCs; code patterns don't change)
