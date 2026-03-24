---
phase: 27-route-leak-prevention
plan: 01
subsystem: bgp
tags: [rfc9234, bgp-role, otc, route-leak-prevention, codec, capabilities]

# Dependency graph
requires:
  - phase: 25-bfd-bgp-integration
    provides: PeerConfig fields pattern (bfd, ttl_security) — same struct literal update pattern applied for bgp_role/strict_mode

provides:
  - BgpRole enum in config::types with serde support (5 values: Provider/Rs/RsClient/Customer/Peer)
  - Capability::BgpRole(BgpRole) variant with encode (code=9) and parse
  - attr_type::OTC = 35 constant
  - PathAttribute::OnlyToCustomer(u32) variant
  - OTC parse arm in parse_update (before Unknown fallthrough)
  - OTC encode arm in encode_attribute (flags=0xC0)
  - NotificationMessage::role_mismatch() — error_code=2, error_subcode=11
  - PeerConfig::bgp_role (Option<BgpRole>) and strict_mode (bool) fields

affects:
  - 27-02-PLAN (BGP Role negotiation in session handshake — builds on BgpRole capability codec)
  - 27-03-PLAN (OTC enforcement logic — builds on PathAttribute::OnlyToCustomer and role_mismatch)

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "BgpRole enum in config::types imported by bgp::capabilities (avoids circular dependency)"
    - "OTC match arm placed BEFORE _ fallthrough to prevent passthrough to Unknown"
    - "All PeerConfig struct literals updated with new fields — same pattern as ttl_security/bfd additions"

key-files:
  created: []
  modified:
    - src/bgp/capabilities.rs
    - src/bgp/attributes.rs
    - src/bgp/update.rs
    - src/bgp/messages.rs
    - src/config/types.rs
    - src/rib/manager.rs
    - src/config/persistence.rs
    - src/management/server.rs

key-decisions:
  - "BgpRole enum lives in config::types, imported by bgp::capabilities — avoids circular dependency since capabilities.rs is in bgp module which already imports config"
  - "OTC match arm placed BEFORE the _ => Unknown fallthrough arm — this is the critical correctness constraint per STATE.md"
  - "OnlyToCustomer encodes with flags=0xC0 (OPTIONAL|TRANSITIVE) per RFC 9234 §4"
  - "PeerConfig::bgp_role uses Option<BgpRole> with #[serde(default)] — None means no role advertised"

patterns-established:
  - "New PeerConfig fields use #[serde(default)] for TOML backward compatibility"
  - "All PeerConfig struct literals across codebase updated when new fields added (38+ locations in manager.rs)"

requirements-completed: [ROLE-01, ROLE-04]

# Metrics
duration: 11min
completed: 2026-03-24
---

# Phase 27 Plan 01: Route Leak Prevention Wire Codec Summary

**BGP Role capability (code 9) and OTC attribute (type 35) wire codec with RFC 9234 config fields — all round-trip tests passing**

## Performance

- **Duration:** 11 min
- **Started:** 2026-03-24T07:41:48Z
- **Completed:** 2026-03-24T07:52:51Z
- **Tasks:** 2
- **Files modified:** 8

## Accomplishments
- BgpRole enum with serde support (Provider/Rs/RsClient/Customer/Peer), Capability::BgpRole variant encoding code 9 — all 5 values round-trip
- OTC attribute (type 35) parsed explicitly before Unknown fallthrough — OnlyToCustomer(u32) with 0xC0 flags, wrong-length returns AttributeDiscard
- NotificationMessage::role_mismatch() with error_code=2, error_subcode=11 per RFC 9234
- PeerConfig gains bgp_role and strict_mode fields with TOML deserialization — 38+ struct literals updated codebase-wide

## Task Commits

1. **Task 1: BgpRole enum, Capability::BgpRole codec, OTC attr type, config fields** - `6bbf8c64` (feat)
2. **Task 2: OTC parse/encode in update.rs and role_mismatch NOTIFICATION helper** - `3c50b827` (feat)

## Files Created/Modified
- `src/bgp/capabilities.rs` - Added BgpRole import, Capability::BgpRole variant, parse arm (code 9), encode arm, 4 tests
- `src/bgp/attributes.rs` - Added attr_type::OTC=35, PathAttribute::OnlyToCustomer(u32) variant
- `src/bgp/update.rs` - Added OTC parse arm (before _ fallthrough), OnlyToCustomer encode arm, 5 OTC tests
- `src/bgp/messages.rs` - Added role_mismatch() helper, 2 tests
- `src/config/types.rs` - Added BgpRole enum, bgp_role/strict_mode fields in PeerConfig, 6 tests
- `src/rib/manager.rs` - Updated 38+ PeerConfig struct literals with bgp_role/strict_mode
- `src/config/persistence.rs` - Updated PeerConfig struct literal
- `src/management/server.rs` - Updated PeerConfig struct literal

## Decisions Made
- BgpRole enum placed in config::types (not bgp::types) to avoid circular dependency — capabilities.rs already imports config
- OTC match arm BEFORE _ => fallthrough — critical correctness requirement from CONTEXT.md ("OTC must NOT flow through unknown-transitive passthrough path")
- Flags 0xC0 = OPTIONAL|TRANSITIVE for OTC encoding, matching RFC 9234 §4

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Updated 40+ PeerConfig struct literals codebase-wide**
- **Found during:** Task 1 (BgpRole enum + PeerConfig fields)
- **Issue:** Adding bgp_role and strict_mode fields to PeerConfig caused compile errors in all existing struct literal initializations across rib/manager.rs, persistence.rs, server.rs
- **Fix:** Used sed pattern to add `bgp_role: None, strict_mode: false` after every `bfd: false,` occurrence; manually fixed server.rs (comment on same line prevented sed match)
- **Files modified:** src/rib/manager.rs, src/config/persistence.rs, src/management/server.rs
- **Verification:** cargo build completes with zero errors
- **Committed in:** 6bbf8c64 (Task 1 commit)

---

**Total deviations:** 1 auto-fixed (Rule 1 - struct literal updates, same pattern as ttl_security/bfd field additions in prior phases)
**Impact on plan:** Required for compilation correctness. Zero scope creep.

## Issues Encountered
None.

## Next Phase Readiness
- Wire codec layer complete: BgpRole capability (code 9), OTC attribute (type 35), role_mismatch NOTIFICATION
- Plan 02 can implement BGP Role capability negotiation in session handshake using Capability::BgpRole
- Plan 03 can implement OTC enforcement logic using PathAttribute::OnlyToCustomer and NotificationMessage::role_mismatch()
- All 537+43+1 = 581 tests pass (up from 561 at v2.2 — 20 new tests added in this plan)

---
*Phase: 27-route-leak-prevention*
*Completed: 2026-03-24*
