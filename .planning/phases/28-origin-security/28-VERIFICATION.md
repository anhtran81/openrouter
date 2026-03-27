---
phase: 28-origin-security
verified: 2026-03-27T08:00:00Z
status: passed
score: 14/14 must-haves verified
gaps: []
---

# Phase 28: Origin Security Verification Report

**Phase Goal:** Routes are annotated with RPKI validation state (Valid/Invalid/NotFound) derived from a live RTR cache connection, and configurable per-peer policy acts on that state
**Verified:** 2026-03-27
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

| #  | Truth                                                                                               | Status     | Evidence                                                                                                         |
|----|-----------------------------------------------------------------------------------------------------|------------|------------------------------------------------------------------------------------------------------------------|
| 1  | ValidationState enum exists with Valid/Invalid/NotFound variants and Default=NotFound               | VERIFIED   | `src/rpki/types.rs:12` — `pub enum ValidationState`, Default=NotFound confirmed by test `validation_state_default_is_not_found` |
| 2  | Route and RouteV6 structs have rpki_validity field                                                  | VERIFIED   | `src/rib/types.rs:52,149` — `pub rpki_validity: ValidationState` on both structs                                |
| 3  | Decision process prefers Valid over NotFound over Invalid as tiebreaker after eBGP/iBGP step        | VERIFIED   | `src/decision/select.rs:15,36` — `step_rpki_validity` inserted after `step_ebgp_over_ibgp`, before `step_oldest_route`; preference() comparison at lines 123-124, 204-205 |
| 4  | origin_as() method returns last AS in last AS_SEQUENCE segment                                      | VERIFIED   | `src/rpki/types.rs:227` — free function `pub fn origin_as`, tests `origin_as_returns_none_for_set_only_path` etc. pass |
| 5  | PeerConfig has rpki_policy field, RouterConfig has rpki_cache field                                 | VERIFIED   | `src/config/types.rs:62,150` — `rpki_cache: Option<String>` on RouterConfig, `rpki_policy: Option<RpkiPolicy>` on PeerConfig |
| 6  | VrpEntry and VrpTable types exist with validate_ipv4/validate_ipv6 methods                         | VERIFIED   | `src/rpki/types.rs:57,170,198` — `pub struct VrpTable`, `pub fn validate_ipv4`, `pub fn validate_ipv6`          |
| 7  | RTR codec decodes all 8 PDU types from binary TCP stream                                            | VERIFIED   | `src/rpki/codec.rs:7-63` — RtrPdu enum with 8 variants; `impl Decoder for RtrCodec` at line 63; 11 codec tests pass |
| 8  | RpkiManager connects to RTR cache, sends Reset Query, receives VRP data, populates shared VrpTable | VERIFIED   | `src/rpki/manager.rs:75,103-233` — run() loop sends ResetQuery or SerialQuery, inserts VRP data; 4 integration tests with mock TCP server all pass |
| 9  | On disconnect, VrpTable is retained with stale=true (not flushed)                                   | VERIFIED   | `src/rpki/manager.rs:298-301` — comment "RETAINED", `table.stale = true`; test `test_stale_retention_on_disconnect` passes |
| 10 | On reconnect with same session_id, Serial Query is sent; different session_id triggers Reset Query  | VERIFIED   | `src/rpki/manager.rs:104-128` — `if known_session_id.is_some() && known_serial.is_some()` → SerialQuery else ResetQuery; CacheResponse with different id clears known state; test `test_reconnect_with_same_session_id_sends_serial_query` passes |
| 11 | VrpTable is shared via Arc<RwLock<VrpTable>> between RpkiManager and RibManager                    | VERIFIED   | `src/router.rs:53,61,76` — Arc created unconditionally, `Arc::clone(&vrp_table)` passed to both RpkiManager and RibManager via `with_vrp_table()` |
| 12 | RpkiManager sends RibCommand::RpkiVrpUpdate after EndOfData                                        | VERIFIED   | `src/rpki/manager.rs:233` — `self.rib_tx.send(RibCommand::RpkiVrpUpdate).await`; confirmed by test `test_reconnect_with_same_session_id_sends_serial_query` |
| 13 | When VRP table changes, all Adj-RIB-In routes are re-validated and Loc-RIB best paths updated      | VERIFIED   | `src/rib/manager.rs:1289-1354` — `handle_rpki_vrp_update()` iterates all Adj-RIB-In via `update_rpki_validity()`, collects changed prefixes, re-runs decision for affected prefixes; `src/rib/adj_rib_in.rs:107`, `src/rib/adj_rib_in_v6.rs:107` — `update_rpki_validity()` helpers present |
| 14 | Per-peer rpki_policy=reject-invalid drops routes with Invalid state before Adj-RIB-In insertion     | VERIFIED   | `src/rib/manager.rs:730-808` — `RejectInvalid` check after `validate_route_rpki` call, before adj_rib_in insert; test coverage in rib manager tests |

**Score:** 14/14 truths verified

### Required Artifacts

| Artifact                          | Expected                                               | Status     | Details                                                         |
|-----------------------------------|--------------------------------------------------------|------------|-----------------------------------------------------------------|
| `src/rpki/mod.rs`                 | Module declarations                                    | VERIFIED   | Contains `pub mod codec; pub mod manager; pub mod types;`       |
| `src/rpki/types.rs`               | ValidationState, VrpEntry, VrpTable, RpkiPolicy        | VERIFIED   | All types present; 19 unit tests; validate_ipv4/v6, origin_as  |
| `src/rib/types.rs`                | rpki_validity field on Route and RouteV6               | VERIFIED   | Lines 52, 149; use crate::rpki::types::ValidationState at line 5 |
| `src/decision/select.rs`          | step_rpki_validity tiebreaker in chain                 | VERIFIED   | step_rpki_validity and step_rpki_validity_v6 both wired in chains |
| `src/config/types.rs`             | rpki_cache and rpki_policy config fields               | VERIFIED   | Lines 62 (rpki_cache), 150 (rpki_policy)                       |
| `src/rpki/codec.rs`               | RtrPdu enum and tokio_util Decoder/Encoder             | VERIFIED   | pub enum RtrPdu (8 variants), impl Decoder for RtrCodec        |
| `src/rpki/manager.rs`             | RpkiManager actor with RTR state machine               | VERIFIED   | pub struct RpkiManager, pub async fn run, stale retention, serial/reset query |
| `src/router.rs`                   | RpkiManager spawn and VrpTable wiring                  | VERIFIED   | RpkiManager spawned on rpki_cache, Arc<RwLock<VrpTable>> shared |
| `src/rib/manager.rs`              | RpkiVrpUpdate handler, validation on insert, policy gate | VERIFIED | validate_route_rpki, RejectInvalid gate, handle_rpki_vrp_update |
| `proto/openrouter.proto`          | rpki_validity in RibEntry, GetRpkiState RPC            | VERIFIED   | Lines 82 (rpki_validity), 14 (GetRpkiState RPC), 159-168 (messages) |
| `src/management/commands.rs`      | GetRpkiState management command                        | VERIFIED   | Line 70 — GetRpkiState variant with reply_tx                   |
| `src/management/server.rs`        | get_rpki_state handler, rpki_validity in RibEntry      | VERIFIED   | Lines 208-224 (handler), 324-325 (rpki_validity in RibEntry mapping) |

### Key Link Verification

| From                          | To                        | Via                                          | Status     | Details                                                              |
|-------------------------------|---------------------------|----------------------------------------------|------------|----------------------------------------------------------------------|
| `src/decision/select.rs`      | `src/rpki/types.rs`       | ValidationState::preference() comparison     | WIRED      | Lines 123-124, 204-205: `a.rpki_validity.preference()` called       |
| `src/rib/types.rs`            | `src/rpki/types.rs`       | use crate::rpki::types::ValidationState      | WIRED      | Line 5: `use crate::rpki::types::ValidationState;`                  |
| `src/rpki/manager.rs`         | `src/rpki/types.rs`       | VrpTable insert/clear via vrp_table.write()  | WIRED      | Lines 180,183,188,195,197,200 — insert_v4/v6 and remove_v4/v6 calls |
| `src/rpki/manager.rs`         | `src/rib/manager.rs`      | RibCommand::RpkiVrpUpdate                    | WIRED      | Line 233: `self.rib_tx.send(RibCommand::RpkiVrpUpdate).await`       |
| `src/router.rs`               | `src/rpki/manager.rs`     | Arc::clone(&vrp_table) shared to both        | WIRED      | Lines 61, 76: Arc::clone passed to RpkiManager and with_vrp_table() |
| `src/rib/manager.rs`          | `src/rpki/types.rs`       | validate_ipv4/validate_ipv6 calls            | WIRED      | Lines 724, 804 (insert path), 1305, 1316 (re-validation path)       |
| `src/management/server.rs`    | `src/rpki/manager.rs`     | RpkiCommand::GetState for show rpki          | WIRED      | Line 363: `tx.send(RpkiCommand::GetState { reply_tx: state_tx })`   |
| `src/router.rs`               | `src/management/commands.rs` | ManagementCommand::GetRpkiState dispatch  | WIRED      | Lines 359-379: full match arm with RpkiCommand dispatch             |

### Requirements Coverage

| Requirement | Source Plan | Description                                                                                  | Status    | Evidence                                                                                   |
|-------------|-------------|----------------------------------------------------------------------------------------------|-----------|--------------------------------------------------------------------------------------------|
| RPKI-01     | 28-02       | Router connects to external RPKI cache via RTR protocol (RFC 8210) over TCP                | SATISFIED | RpkiManager TCP connect loop in src/rpki/manager.rs:75+; 4 integration tests with mock TCP |
| RPKI-02     | 28-02       | Router sends Reset Query on startup and Serial Query for incremental updates                | SATISFIED | src/rpki/manager.rs:103-128 — Reset vs Serial Query decision logic; test `test_reconnect_with_same_session_id_sends_serial_query` |
| RPKI-03     | 28-02       | Router maintains in-memory VRP table from received IPv4/IPv6 Prefix PDUs                   | SATISFIED | VrpTable populated via insert_v4/insert_v6 on Ipv4Prefix/Ipv6Prefix PDUs; HashMap storage |
| RPKI-04     | 28-01       | Router assigns Valid/Invalid/NotFound validation state to each route using VRP table lookup | SATISFIED | validate_ipv4/validate_ipv6 in src/rpki/types.rs; rpki_validity field on Route/RouteV6; initial validation in handle_update |
| RPKI-05     | 28-03       | Router re-validates routes when VRP table changes                                           | SATISFIED | handle_rpki_vrp_update() in src/rib/manager.rs:1289-1354; update_rpki_validity() on AdjRibIn/V6 |
| RPKI-06     | 28-01,28-03 | Router supports configurable RPKI policy per-peer (prefer-valid, reject-invalid)           | SATISFIED | PeerConfig::rpki_policy, RpkiPolicy enum; RejectInvalid gate in handle_update at lines 730, 808 |
| RPKI-07     | 28-02       | Router retains stale VRP table during RTR cache reconnection (does not flush on disconnect) | SATISFIED | src/rpki/manager.rs:298-301 — sets stale=true, retains table; test `test_stale_retention_on_disconnect` |
| RPKI-08     | 28-03       | Router exposes RPKI validation state via gRPC and CLI show commands                        | SATISFIED | GetRpkiState RPC in proto + server + router; rpki_validity field in RibEntry (show bgp output) |

All 8 required requirements are satisfied. No orphaned requirements found.

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| `src/rib/manager.rs` | 6128 | FIXME-V6-NH comment about V6 next-hop re-advertisement | Info | Pre-existing comment unrelated to Phase 28 RPKI work; does not affect RPKI goal |

No blocker or warning anti-patterns found in Phase 28 files.

### Human Verification Required

#### 1. Live RTR Cache Integration

**Test:** Configure `rpki_cache = "127.0.0.1:3323"` pointing to a running Routinator instance, start the router, wait for EoD, then inspect `show rpki` output.
**Expected:** connection_state="connected", vrp_count > 0, stale=false.
**Why human:** Requires a live RPKI cache process; cannot be verified with unit tests.

#### 2. reject-invalid Policy End-to-End

**Test:** Configure a peer with `rpki_policy = "reject-invalid"`, announce a prefix whose origin AS does not match the covering VRP, verify the prefix does not appear in `show bgp`.
**Expected:** Prefix absent from Loc-RIB; debug log shows "RPKI reject-invalid: dropping Invalid route".
**Why human:** Requires a live BGP peer and RPKI cache for end-to-end flow.

#### 3. Stale Table Behavior Under Real Disconnect

**Test:** Tear down RTR cache while router is running; wait for reconnect retry; verify `show rpki` shows stale=true and vrp_count unchanged.
**Expected:** Routes retain their previous validity state; no flap in Loc-RIB due to RPKI state loss.
**Why human:** Real network timing and connection state; mock tests cover logic but not production OS networking.

### Gaps Summary

No gaps. All automated checks pass. Phase 28 goal is fully achieved:

- Routes carry `rpki_validity: ValidationState` (Valid/Invalid/NotFound) on both IPv4 and IPv6 Route structs.
- Validation state is derived from a live RTR cache connection (RpkiManager actor, RFC 8210) populating a shared VrpTable via TCP.
- Per-peer `rpki_policy` configuration acts on validation state: `reject-invalid` drops Invalid routes before Adj-RIB-In insertion, `prefer-valid` influences best-path selection via the decision process tiebreaker.
- All 8 RPKI requirements (RPKI-01 through RPKI-08) are satisfied.
- 626 tests pass (45 RPKI-specific tests covering all RFC 6811/8210 behaviors).

---

_Verified: 2026-03-27T08:00:00Z_
_Verifier: Claude (gsd-verifier)_
