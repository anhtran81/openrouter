---
phase: 01-bgp-types-codec-and-fsm
plan: "01"
subsystem: bgp
tags: [rust, tokio, tokio-util, bytes, nom, bitflags, thiserror, serde, toml, bgp, codec, framed]

# Dependency graph
requires: []
provides:
  - BgpMessage enum (Open, Update, Keepalive, Notification) with encode/decode
  - OpenMessage, NotificationMessage structs with full wire-format encode/decode (RFC 4271 §4)
  - BgpCodec implementing tokio_util::codec Decoder + Encoder for cancel-safe Framed usage
  - Capability enum (FourOctetAsn, RouteRefresh) with parse_capabilities + encode_capabilities
  - RouterConfig, PeerConfig structs with serde Deserialize for TOML config loading
  - BGP constants: BGP_MARKER, BGP_HEADER_LEN, BGP_MAX_MSG_LEN, AS_TRANS
  - Typed error types: BgpMessageError, BgpCodecError, CapabilityError
affects:
  - 01-02 (FSM plan — consumes BgpMessage variants, NotificationMessage constructors)
  - 01-03 (session plan — wraps Framed<TcpStream, BgpCodec>)
  - all subsequent phases using BGP message types

# Tech tracking
tech-stack:
  added:
    - tokio 1.50 (async runtime, TCP, timers, channels)
    - tokio-util 0.7 with codec feature (Framed cancel-safe codec)
    - bytes 1.x (BytesMut/Bytes zero-copy buffers)
    - nom 7.x (binary parser combinators)
    - bitflags 2.x (BGP path attribute flags)
    - thiserror 2.x (typed protocol errors)
    - anyhow 1.x (application boundary errors)
    - tracing + tracing-subscriber 0.3 (structured async logging)
    - serde 1.x with derive feature
    - toml 0.8 (config file parsing)
    - clap 4.x with derive feature
    - mockall 0.12 (dev dependency for mocking)
  patterns:
    - BgpCodec as tokio_util::codec::Decoder + Encoder — cancel-safe framing via Framed
    - BgpMessage encode/decode dispatch on type byte
    - RFC 5492 silent ignore of unknown capability codes
    - AS_TRANS (23456) in 2-byte my_as field when local_as > 65535 (RFC 6793)
    - lib.rs + main.rs split: library target for cargo test --lib, binary for execution

key-files:
  created:
    - Cargo.toml
    - src/lib.rs
    - src/main.rs
    - src/bgp/mod.rs
    - src/bgp/messages.rs
    - src/bgp/codec.rs
    - src/bgp/capabilities.rs
    - src/config/mod.rs
    - src/config/types.rs
  modified: []

key-decisions:
  - "Single binary crate with lib.rs library target (not a Cargo workspace) for Phase 1 — keeps it simple, enables cargo test --lib"
  - "anyhow version pinned to 1.x (plan specified 2.x which doesn't exist on crates.io yet)"
  - "src/lib.rs added (not in plan) to provide library target so cargo test --lib works per acceptance criteria"
  - "Update opaque in Phase 1 (Vec<u8>) — Phase 2 will parse UPDATE path attributes"

patterns-established:
  - "Pattern: BgpCodec::decode returns Ok(None) for partial frames without advancing buffer — cancel-safe"
  - "Pattern: Unknown BGP capabilities silently ignored per RFC 5492 (tracing::debug only)"
  - "Pattern: NotificationMessage constructors for RFC-defined error codes (hold_timer_expired, cease, fsm_error)"

requirements-completed:
  - SES-02
  - SES-03
  - SES-04
  - SES-11

# Metrics
duration: 5min
completed: 2026-03-19
---

# Phase 01 Plan 01: Workspace Scaffold and BGP Wire Types Summary

**BGP-4 wire types (RFC 4271) with cancel-safe BgpCodec (tokio_util::codec::Framed) and capabilities parsing (RFC 5492/6793) — 18 unit tests passing**

## Performance

- **Duration:** ~5 min
- **Started:** 2026-03-19T06:09:35Z
- **Completed:** 2026-03-19T06:14:13Z
- **Tasks:** 2
- **Files modified:** 9 created

## Accomplishments

- BgpMessage enum with all 4 RFC 4271 message types, full encode/decode round-trip
- BgpCodec implementing Decoder + Encoder for tokio_util::codec::Framed — cancel-safe partial frame handling
- Capability parsing (FourOctetAsn, RouteRefresh) with RFC 5492-compliant silent ignore of unknown codes
- RouterConfig/PeerConfig with serde Deserialize from TOML
- 18 unit tests across bgp::messages (5), bgp::codec (7), bgp::capabilities (4), config::types (2)

## Task Commits

Each task was committed atomically:

1. **Task 1: Workspace scaffold and BGP message types** - `4f1ed21` (feat)
2. **Task 2: BgpCodec and capabilities** - included in `4f1ed21` (all files written together in one pass)

## Files Created/Modified

- `Cargo.toml` - Single-crate manifest with all Phase 1 dependencies
- `src/lib.rs` - Library target enabling `cargo test --lib`
- `src/main.rs` - Minimal binary entry point (tracing init, tokio::main)
- `src/bgp/mod.rs` - BGP module with messages, codec, capabilities submodules
- `src/bgp/messages.rs` - BgpMessage enum, OpenMessage, NotificationMessage with encode/decode + 5 tests
- `src/bgp/codec.rs` - BgpCodec Decoder/Encoder implementation + 7 tests
- `src/bgp/capabilities.rs` - Capability enum, parse_capabilities, encode_capabilities + 4 tests
- `src/config/mod.rs` - Config module re-exports
- `src/config/types.rs` - RouterConfig, PeerConfig with serde Deserialize + 2 tests

## Decisions Made

- Single binary crate with `lib.rs` (not a Cargo workspace): keeps it simple, avoids premature workspace complexity per research recommendation
- `anyhow = "1"` instead of plan's `anyhow = "2"`: v2 does not exist on crates.io; 1.x is the current stable
- Added `src/lib.rs` not in original plan: required to support `cargo test --lib` per plan acceptance criteria
- UPDATE message stored as `Vec<u8>` (opaque bytes) in Phase 1; Phase 2 will parse path attributes

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Fixed anyhow version from 2 to 1**
- **Found during:** Task 1 (initial cargo build)
- **Issue:** Cargo.toml specified `anyhow = "2"` but v2 does not exist on crates.io (latest is 1.0.x)
- **Fix:** Changed to `anyhow = "1"` — resolves to latest 1.x stable (1.0.102)
- **Files modified:** Cargo.toml
- **Verification:** `cargo build` exits 0
- **Committed in:** 4f1ed21 (Task 1 commit)

**2. [Rule 3 - Blocking] Added src/lib.rs library target**
- **Found during:** Task 1 (running acceptance criteria `cargo test --lib`)
- **Issue:** Binary-only crate has no library target; `cargo test --lib` errors with "no library targets found"
- **Fix:** Created `src/lib.rs` re-exporting `bgp` and `config` modules; updated `main.rs` to remove module declarations (they come from lib)
- **Files modified:** src/lib.rs (created), src/main.rs (modules removed)
- **Verification:** `cargo test --lib -- bgp::messages` exits 0, "test result: ok. 5 passed"
- **Committed in:** 4f1ed21 (Task 1 commit)

---

**Total deviations:** 2 auto-fixed (2 blocking)
**Impact on plan:** Both fixes necessary for correct build and test execution. No scope creep.

## Issues Encountered

None — all issues handled automatically via deviation rules.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- BgpMessage, BgpCodec, Capability types ready for FSM (Plan 02) to consume
- `BgpMessage::Open(OpenMessage)` variant ready for FSM `BgpOpen` event matching
- `NotificationMessage` constructors (`hold_timer_expired`, `cease`, `fsm_error`) ready for FSM actions
- `BgpCodec` ready for `Framed<TcpStream, BgpCodec>` in session task (Plan 03)
- No blockers for Phase 1 Plan 02

---
*Phase: 01-bgp-types-codec-and-fsm*
*Completed: 2026-03-19*
