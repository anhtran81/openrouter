# Phase 17: Wire Codec - Context

**Gathered:** 2026-03-22
**Status:** Ready for planning

<domain>
## Phase Boundary

This phase adds MP-BGP wire codec support: parsing RFC 4760 MP_REACH_NLRI (type 14) and MP_UNREACH_NLRI (type 15) attributes for IPv6 unicast, encoding outbound IPv6 UPDATEs with correct next-hop lengths per RFC 2545, and ensuring no legacy type-3 NEXT_HOP appears in IPv6 UPDATEs.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — pure infrastructure phase. Key areas include:
- How to extend `PathAttribute` enum with `MpReachNlri` and `MpUnreachNlri` variants
- Whether to extend `ParsedUpdate` or create a new AF-aware update type
- How to handle next-hop length encoding (16-byte global vs 32-byte global+link-local)
- Parse/encode function organization within the existing `src/bgp/` module structure

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/bgp/attributes.rs` — `PathAttribute` enum, `AttrFlags`, `attr_type` constants, `UpdateParseError` enum
- `src/bgp/update.rs` — `ParsedUpdate` struct, `parse_nlri_list()` for IPv4, attribute parsing functions
- `src/bgp/codec.rs` — BGP message framing codec
- `src/bgp/messages.rs` — `NotificationMessage` type used for error handling

### Established Patterns
- Path attributes parsed via `attr_type` constant matching and per-attribute parser functions (e.g., `parse_origin`, `parse_as_path`)
- Error handling uses `UpdateParseError` with RFC 7606 treatment (SessionReset, TreatAsWithdraw, AttributeDiscard)
- Unknown optional-transitive attributes preserved as `PathAttribute::Unknown`
- NLRI parsing uses cursor-based byte walking with prefix-length encoding

### Integration Points
- `PathAttribute` enum needs new `MpReachNlri` and `MpUnreachNlri` variants
- `attr_type` module needs constants for type 14 and type 15
- UPDATE parsing dispatch in `update.rs` needs to handle the new attribute types
- Encoding path needs new functions to serialize IPv6 UPDATEs with MP attributes

</code_context>

<specifics>
## Specific Ideas

No specific requirements — infrastructure phase

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within phase scope

</deferred>
