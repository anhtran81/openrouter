---
phase: 11-capability-tracking-and-session-state
verified: 2026-03-20T00:00:00Z
status: passed
score: 7/7 must-haves verified
re_verification: false
---

# Phase 11: Capability Tracking and Session State Verification Report

**Phase Goal:** Each BGP session tracks what the peer actually negotiated — Route Refresh support, 4-byte ASN support, and hold time — so that per-session encoding decisions and operational queries reflect real negotiated state rather than assumptions.
**Verified:** 2026-03-20
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

| #  | Truth                                                                                      | Status     | Evidence                                                                            |
|----|--------------------------------------------------------------------------------------------|------------|-------------------------------------------------------------------------------------|
| 1  | PeerInfo carries peer_supports_route_refresh derived from OPEN capabilities                | VERIFIED   | `src/rib/types.rs:28` field present; `src/session.rs:174-181` derived from `Capability::RouteRefresh` in OPEN |
| 2  | Outbound eBGP encoding uses actual per-peer peer_is_4byte instead of hardcoded true        | VERIFIED   | `src/rib/manager.rs:203-207` lookup from `self.peer_capabilities`, fallback to true; hardcoded comment removed |
| 3  | GetOperationalState gRPC response includes negotiated_hold_time for each peer              | VERIFIED   | `proto/openrouter.proto:59` field 4 present; `src/router.rs:91` stores actual hold time; `src/management/server.rs:144` populates proto |
| 4  | Per-peer connect-retry interval is configurable via TOML and used for FSM timer and PeerManager reconnect loop | VERIFIED | `src/config/types.rs:51-52` field + default; `src/session.rs:157` StartConnectRetryTimer uses it; `src/peer_manager.rs:274` reconnect loop uses it |
| 5  | Default connect-retry interval is 30 seconds when not specified in config                  | VERIFIED   | `src/config/types.rs:55` `default_connect_retry_interval() -> u64 { 30 }`; test `connect_retry_interval_defaults_to_30` passes |
| 6  | When always_compare_med is false (default), MED is only compared for routes from same neighboring AS | VERIFIED | `src/decision/select.rs:43-54` step_med guard; test `step4_med_skipped_different_as` passes |
| 7  | When always_compare_med is true, MED is compared across routes from different ASes         | VERIFIED   | `src/decision/select.rs:44-46` always_compare_med=true path; test `always_compare_med_lower_med_wins_across_different_as` passes |

**Score:** 7/7 truths verified

### Required Artifacts

| Artifact                        | Expected                                               | Status     | Details                                                          |
|---------------------------------|--------------------------------------------------------|------------|------------------------------------------------------------------|
| `src/rib/types.rs`              | PeerInfo with peer_supports_route_refresh field        | VERIFIED   | Line 28: `pub peer_supports_route_refresh: bool`                 |
| `proto/openrouter.proto`        | BgpNeighborSummary with negotiated_hold_time field     | VERIFIED   | Line 59: `uint32 negotiated_hold_time = 4`                       |
| `src/management/commands.rs`    | OperationalState neighbors tuple with hold_time        | VERIFIED   | Line 7: 4-tuple doc comment; tuple type is `(String, String, u64, u32)` |
| `src/router.rs`                 | Per-peer hold time tracking via PeerRuntimeState       | VERIFIED   | Lines 73-100: `PeerRuntimeState` struct with `negotiated_hold_time_secs`; SessionEstablished stores real value |
| `src/config/types.rs`           | connect_retry_interval on PeerConfig, always_compare_med on RouterConfig | VERIFIED | Lines 51-52 (connect_retry_interval), line 28 (always_compare_med) |
| `src/decision/select.rs`        | step_med with always_compare_med parameter             | VERIFIED   | Line 43: `fn step_med(a, b, always_compare_med: bool)`; compare_routes and select_best also carry it |

### Key Link Verification

| From                    | To                                          | Via                                                     | Status     | Details                                           |
|-------------------------|---------------------------------------------|---------------------------------------------------------|------------|---------------------------------------------------|
| `src/session.rs`        | `PeerEvent::SessionEstablished`             | peer_supports_route_refresh from peer_open.capabilities | WIRED      | Lines 174-181: capability detection and PeerInfo construction |
| `src/rib/manager.rs`    | `apply_ebgp_outbound_attrs`                 | per-peer PeerInfo lookup via peer_capabilities          | WIRED      | Lines 203-207: HashMap lookup, fallback true      |
| `src/router.rs`         | `src/management/commands.rs`                | negotiated_hold_time stored per peer via PeerRuntimeState | WIRED    | Lines 89-91: stored on Established; line 154: passed in tuple |
| `src/config/types.rs`   | `src/session.rs`                            | connect_retry_interval threaded to execute_actions      | WIRED      | Lines 282, 315, 364-432: parameter computed and passed to all 11 call sites |
| `src/config/types.rs`   | `src/peer_manager.rs`                       | connect_retry_interval in outer reconnect sleep         | WIRED      | Line 274: `Duration::from_secs(config.connect_retry_interval)` |
| `src/config/types.rs`   | `src/decision/select.rs`                    | always_compare_med threaded through compare_routes and select_best | WIRED | `src/rib/manager.rs` lines 266, 316, 345, 409: all 4 call sites pass `self.config.always_compare_med` |
| `src/peer_manager.rs`   | `RibCommand::PeerUp`                        | PeerInfo constructed from peer_open data                | WIRED      | Lines 321-335: capabilities extracted from peer_open, PeerInfo built and sent |

### Requirements Coverage

| Requirement | Source Plan | Description                                                          | Status    | Evidence                                                                     |
|-------------|-------------|----------------------------------------------------------------------|-----------|------------------------------------------------------------------------------|
| SESS-04     | 11-01       | Router tracks negotiated capabilities per session (route refresh, 4-byte ASN) | SATISFIED | PeerInfo.peer_supports_route_refresh derived in session.rs; peer_capabilities HashMap in RibManager |
| SESS-05     | 11-01       | Router exposes negotiated hold time via gRPC GetOperationalState      | SATISFIED | proto field 4, PeerRuntimeState, server.rs mapping all verified              |
| SESS-06     | 11-02       | User can configure per-peer connect-retry interval                    | SATISFIED | PeerConfig.connect_retry_interval with serde default 30, threaded to both retry paths |
| SESS-07     | 11-02       | Router compares MED across different ASes when always-compare-med is enabled | SATISFIED | always_compare_med on RouterConfig, step_med gate, new cross-AS test passes  |

No orphaned requirements. All four SESS-04 through SESS-07 are claimed by plans and verified in code.

### Anti-Patterns Found

| File                         | Line | Pattern                            | Severity | Impact                                              |
|------------------------------|------|------------------------------------|----------|-----------------------------------------------------|
| `src/peer_manager.rs`        | 279  | "placeholder" comment/variable     | Info     | Legitimate placeholder for cmd_tx before real session established — architectural necessity, not a stub |

No blocker anti-patterns found. The "placeholder" in peer_manager.rs is a deliberate pre-session channel placeholder documented in comments, not a stub implementation.

### Human Verification Required

None. All phase behaviors are verifiable programmatically through code inspection and test execution.

### Gaps Summary

No gaps. All 7 observable truths verified, all 6 artifacts substantive and wired, all 7 key links confirmed, all 4 requirement IDs satisfied, 266 tests pass (265 unit + 1 integration).

---

_Verified: 2026-03-20_
_Verifier: Claude (gsd-verifier)_
