---
phase: 27-route-leak-prevention
plan: 01
subsystem: bgp
tags: [rfc9234, bgp-role, otc, route-leak-prevention, codec, capabilities]

# Dependency graph
requires:
  - phase: 26-session-hardening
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
  - "OTC match arm placed BEFORE the _ => Unknown fallthrough arm — critical correctness constraint per RFC 9234"
  - "OnlyToCustomer encodes with flags=0xC0 (OPTIONAL|TRANSITIVE) per RFC 9234 §4"
  - "PeerConfig::bgp_role uses Option<BgpRole> with #[serde(default)] — None means no role advertised"

patterns-established:
  - "New PeerConfig fields use #[serde(default)] for TOML backward compatibility"
  - "All PeerConfig struct literals across codebase updated when new fields added (38 locations in manager.rs)"

requirements-completed: [ROLE-01, ROLE-04]

# Metrics
duration: 7min
completed: 2026-03-24
---

# Phase 27 Plan 01: Route Leak Prevention Wire Codec Summary

**BGP Role capability (code 9) and OTC attribute (type 35) wire codec with RFC 9234 config fields — all round-trip tests passing**

## Performance

- **Duration:** 7 min
- **Started:** 2026-03-24T02:56:13Z
- **Completed:** 2026-03-24T03:02:47Z
- **Tasks:** 2
- **Files modified:** 8

## Accomplishments

- BgpRole enum with serde support (Provider/Rs/RsClient/Customer/Peer), Capability::BgpRole variant encoding code 9 — all 5 values round-trip; unknown value (5) silently skipped
- OTC attribute (type 35) parsed explicitly before Unknown fallthrough — OnlyToCustomer(u32) with 0xC0 flags; wrong-length returns AttributeDiscard
- NotificationMessage::role_mismatch() with error_code=2, error_subcode=11 per RFC 9234
- PeerConfig gains bgp_role and strict_mode fields with TOML deserialization — 38 struct literals updated codebase-wide

## Task Commits

1. **Task 1: BgpRole enum, Capability::BgpRole codec, OTC attr type, config fields** - `78337c89` (feat)
2. **Task 2: OTC parse/encode in update.rs and role_mismatch NOTIFICATION helper** - `7ae2aec5` (feat)

## Files Created/Modified

- `src/bgp/capabilities.rs` - Added BgpRole import, Capability::BgpRole variant, parse arm (code 9), encode arm, 7 tests
- `src/bgp/attributes.rs` - Added attr_type::OTC=35, PathAttribute::OnlyToCustomer(u32) variant
- `src/bgp/update.rs` - Added OTC parse arm (before _ fallthrough), OnlyToCustomer encode arm, 5 OTC tests
- `src/bgp/messages.rs` - Added role_mismatch() helper, 2 tests
- `src/config/types.rs` - Added BgpRole enum, bgp_role/strict_mode fields in PeerConfig, 5 tests
- `src/rib/manager.rs` - Updated 38 PeerConfig struct literals with bgp_role: None, strict_mode: false
- `src/config/persistence.rs` - Updated PeerConfig struct literal
- `src/management/server.rs` - Updated PeerConfig struct literal

## Decisions Made

- BgpRole enum placed in config::types (not bgp::capabilities) to avoid circular dependency — capabilities.rs already imports config
- OTC match arm BEFORE _ => fallthrough — critical correctness requirement ("OTC must NOT flow through unknown-transitive passthrough path")
- Flags 0xC0 = OPTIONAL|TRANSITIVE for OTC encoding, matching RFC 9234 §4

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Added OnlyToCustomer encode arm to resolve non-exhaustive match**
- **Found during:** Task 1 (first cargo build after adding PathAttribute::OnlyToCustomer variant)
- **Issue:** Compiler error E0004 — encode_attribute match missing OnlyToCustomer arm; Task 1 wouldn't compile without it
- **Fix:** Added encode arm for PathAttribute::OnlyToCustomer with flags=0xC0, type=OTC, 4-byte BE ASN (logically part of Task 2 but required for Task 1 to compile)
- **Files modified:** src/bgp/update.rs
- **Verification:** cargo build clean, all OTC tests pass
- **Committed in:** 78337c89 (Task 1 commit)

**2. [Rule 3 - Blocking] Manually fixed server.rs PeerConfig literal (sed pattern didn't match comment line)**
- **Found during:** Task 1 (cargo build showed missing bgp_role/strict_mode in server.rs)
- **Issue:** sed pattern `"            ttl_security: false,"` didn't match line with trailing comment
- **Fix:** Used Edit tool to add new fields manually after ttl_security in server.rs
- **Files modified:** src/management/server.rs
- **Verification:** cargo build clean
- **Committed in:** 78337c89 (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (both Rule 3 - blocking compile errors)
**Impact on plan:** Required for compilation. Zero scope creep.

## Issues Encountered

None beyond the two auto-fixed blocking compile errors above.

## Next Phase Readiness

- Wire codec layer complete: BgpRole capability (code 9), OTC attribute (type 35), role_mismatch NOTIFICATION
- Plan 02 can implement BGP Role capability negotiation in session handshake using Capability::BgpRole
- Plan 03 can implement OTC enforcement logic using PathAttribute::OnlyToCustomer and NotificationMessage::role_mismatch()
- Full test suite: 553 unit + 50 CLI + 1 integration = 604 tests passing (no regressions)

---
*Phase: 27-route-leak-prevention*
*Completed: 2026-03-24*
