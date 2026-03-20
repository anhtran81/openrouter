# Phase 10: Attribute Completeness - Context

**Gathered:** 2026-03-20
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase makes the BGP UPDATE attribute pipeline RFC-complete: unknown optional-transitive forwarding, Extended Communities (RFC 4360), Large Communities (RFC 8092), ATOMIC_AGGREGATE/AGGREGATOR re-advertisement, and AS4_PATH/AS4_AGGREGATOR reconstruction (RFC 6793).

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. RFCs define exact behavior:
- RFC 4271 §5.1.8 for PARTIAL bit handling on unknown optional-transitive attrs
- RFC 4360 for Extended Communities encoding (8-byte type+value)
- RFC 8092 for Large Communities encoding (12-byte global-admin+local-data-1+local-data-2)
- RFC 6793 §4.2.3 for AS4_PATH/AS4_AGGREGATOR canonical reconstruction
- ATOMIC_AGGREGATE and AGGREGATOR already implemented — verify re-advertisement path

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `PathAttribute::Unknown { flags, type_code, value }` variant exists in `src/bgp/attributes.rs`
- `encode_attr_tlv()` in `src/bgp/update.rs` handles Unknown encoding with EXT_LEN support
- `AttrFlags` bitflags with OPTIONAL, TRANSITIVE, PARTIAL, EXT_LEN
- `attr_type` constants for codes 1-10; needs 16, 17, 18, 32

### Established Patterns
- Each attribute type has a `parse_*()` function returning `Result<PathAttribute, UpdateParseError>`
- Encoding via `encode_attribute()` match arms
- TLV loop in `parse_update()` dispatches on `type_code`
- Round-trip tests validate encode/parse symmetry

### Integration Points
- `parse_update()` TLV match block — add new type codes
- `encode_attribute()` match block — add new encoding arms
- `PathAttribute` enum — add new variants
- RIB pipeline — attributes must flow through Adj-RIB-In → Loc-RIB → Adj-RIB-Out unchanged
- Policy engine — Extended/Large Communities need match/set support (Phase 12)

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase following RFC specifications.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope.

</deferred>
