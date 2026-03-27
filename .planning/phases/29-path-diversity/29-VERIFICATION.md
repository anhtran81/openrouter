---
phase: 29-path-diversity
verified: 2026-03-27T09:30:00Z
status: passed
score: 12/12 must-haves verified
re_verification: false
---

# Phase 29: Path Diversity Verification Report

**Phase Goal:** Multiple paths per prefix are advertised to and received from Add-Path-capable peers, preventing path hiding in route-reflector topologies
**Verified:** 2026-03-27T09:30:00Z
**Status:** PASSED
**Re-verification:** No — initial verification

---

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | OPEN messages include Add-Path capability (code 69) with per-AFI/SAFI direction when add_path_send or add_path_receive is configured | VERIFIED | `fsm.rs:548-559` — `build_open()` emits `Capability::AddPath{entries}` gated on `self.add_path_send \|\| self.add_path_receive`; 4 FSM tests confirm all direction combos |
| 2 | Received OPEN messages with Add-Path capability are parsed and negotiated direction is computed | VERIFIED | `session.rs:195-229` — `ReportSessionEstablished` computes mutual direction agreement (local config AND peer capability must agree); `peer_add_path_recv_ipv4` set on `SessionState` |
| 3 | Inbound UPDATEs from Add-Path receive-negotiated peers are decoded with 4-byte path IDs prepended to each NLRI | VERIFIED | `session.rs:458-459` — `parse_update_add_path()` dispatched when `session_state.peer_add_path_recv_ipv4` is true; `update.rs:99-131` — `parse_nlri_list_with_path_id` decodes path_id+prefix pairs |
| 4 | Non-Add-Path peers continue to work unchanged with no path IDs in wire format | VERIFIED | `adj_rib_in.rs:22-24` — `insert()` wraps `insert_with_path_id(..., 0, ...)` for backward compat; `manager.rs:385-402` — non-Add-Path peers use `encode_update`/`pack_updates` path unchanged |
| 5 | Multiple paths per prefix from the same Add-Path peer are stored as distinct entries in Adj-RIB-In | VERIFIED | `adj_rib_in.rs:12` — inner key `HashMap<(Ipv4Addr, u8, u32), Route>`; 8 AdjRibIn add-path tests including `insert_with_path_id_stores_two_paths_for_same_prefix` |
| 6 | Path IDs are allocated per (peer, AFI, SAFI) starting at 1 — never reusing upstream path IDs | VERIFIED | `path_id.rs:7-37` — `PathIdAllocator` with per-(peer,afi,safi) counters starting at 1; `manager.rs:674-679` — `reset_peer` then `next_id(peer, 1, 1)` per populate cycle |
| 7 | Withdrawal with a specific path_id removes only that path, not all paths for the prefix | VERIFIED | `adj_rib_in.rs:41-48` — `withdraw_path()` removes only `(addr, len, path_id)`; `manager.rs:803-808` — dispatches `withdraw_path` vs `withdraw_all_paths` based on `path_id == 0` |
| 8 | UPDATE messages sent to Add-Path send-capable peers include 4-byte path ID prepended to each NLRI | VERIFIED | `manager.rs:362-384` — `send_announcements_to_peer` branches on `peer_add_path_send_ipv4` and calls `encode_update_add_path`; `update.rs:1045-1055` — `encode_nlri_with_path_id` prepends 4-byte BE path_id |
| 9 | Non-Add-Path peers receive normal NLRI with no path ID bytes | VERIFIED | `manager.rs:385-402` — else branch uses `pack_updates` with standard `encode_update` |
| 10 | The best path is always included in the set of paths advertised to Add-Path peers | VERIFIED | `manager.rs:629-683` — `populate_adj_rib_out_add_path` collects ALL AdjRibIn routes (which includes the best-path source peer's route); test `populate_adj_rib_out_add_path_peer_always_includes_best_path` asserts best path present |
| 11 | Path IDs assigned to outbound paths are locally allocated, never reusing upstream path IDs | VERIFIED | `manager.rs:674` — `reset_peer` called before each populate cycle; `path_id.rs` starts counters at 1; upstream `path_id` from inbound `nlri_add_path` is not reused on outbound |
| 12 | Inbound Add-Path withdrawals and NLRI from Add-Path peers use the full policy pipeline (RPKI, RFC 8212, route-map) | VERIFIED | `manager.rs:803-972` — sections 1b and 2b share identical pipeline to standard NLRI processing |

**Score:** 12/12 truths verified

---

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `src/bgp/capabilities.rs` | `Capability::AddPath` variant with encode/parse | VERIFIED | Line 24: `AddPath { entries: Vec<(u16, u8, u8)> }`; line 97: parse arm for code 69; line 194: encode arm; 4 round-trip tests |
| `src/bgp/update.rs` | `parse_nlri_list_with_path_id` and `parse_nlri_list_v6_with_path_id` | VERIFIED | Lines 99 and 133; `parse_update_add_path` at line 588; `encode_nlri_with_path_id` at line 1045; `encode_nlri_v6_with_path_id` at line 1059; `encode_update_add_path` at line 1078 |
| `src/config/types.rs` | `add_path_send` and `add_path_receive` fields on PeerConfig | VERIFIED | Lines 154 and 158 with `#[serde(default)]` |
| `src/rib/types.rs` | PeerInfo add-path negotiation bools (4) | VERIFIED | Lines 39-45: `peer_add_path_send_ipv4`, `peer_add_path_recv_ipv4`, `peer_add_path_send_ipv6`, `peer_add_path_recv_ipv6` |
| `src/bgp/fsm.rs` | `Capability::AddPath` emitted in `build_open()` | VERIFIED | Lines 548-559: gated on `add_path_send \|\| add_path_receive`; 4 tests |
| `src/session.rs` | Session negotiation + UPDATE dispatch | VERIFIED | Lines 195-229: negotiation; line 382-383: `Fsm::new` receives `add_path_send/receive` from config; line 458-459: dispatch gated on `peer_add_path_recv_ipv4` |
| `src/rib/path_id.rs` | `PathIdAllocator` struct | VERIFIED | Lines 7-37: per-(peer,AFI,SAFI) counters, `next_id` starts at 1, `reset_peer` removes all counters for peer; 6 tests |
| `src/rib/adj_rib_in.rs` | 3-tuple key + multi-path methods | VERIFIED | Line 12: `(Ipv4Addr, u8, u32)` key; `insert_with_path_id`, `withdraw_path`, `withdraw_all_paths` at lines 28/41/49; 8 add-path tests |
| `src/rib/adj_rib_in_v6.rs` | IPv6 3-tuple key + multi-path methods | VERIFIED | Line 12: `(Ipv6Addr, u8, u32)` key; same method set; 5 add-path tests |
| `src/rib/mod.rs` | `pub mod path_id` registered | VERIFIED | Line 9 |
| `src/rib/adj_rib_out.rs` | `add_path_tables` parallel storage | VERIFIED | Line 14: `add_path_tables: HashMap<SocketAddr, Vec<(u32, Route)>>`; `set_routes_add_path`/`get_routes_add_path` at lines 37-43; `remove_peer` clears both tables; 6 tests |
| `src/rib/adj_rib_out_v6.rs` | IPv6 parallel storage | VERIFIED | Matching structure for `RouteV6`; 3 tests |
| `src/rib/manager.rs` | Full wiring: handle_update, populate, send | VERIFIED | `PathIdAllocator` at line 129; sections 1b+2b in handle_update (lines 803, 918); `populate_adj_rib_out_add_path` at line 629; `send_announcements_to_peer` gating at line 362; `reset_peer` on teardown at lines 674, 1159 |

---

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| `src/bgp/fsm.rs` | `src/bgp/capabilities.rs` | `build_open()` pushes `Capability::AddPath` | WIRED | `fsm.rs:559`: `caps.push(Capability::AddPath { entries })` gated on config fields |
| `src/session.rs` | `src/rib/types.rs` | `ReportSessionEstablished` populates PeerInfo add_path fields | WIRED | `session.rs:241-244`: `peer_add_path_send_ipv4`, `peer_add_path_recv_ipv4`, `peer_add_path_send_ipv6`, `peer_add_path_recv_ipv6` passed to `PeerInfo` construction |
| `src/session.rs` | `src/bgp/update.rs` | UPDATE dispatch uses `parse_update_add_path` when negotiated | WIRED | `session.rs:12`: import; `session.rs:458-459`: dispatch on `peer_add_path_recv_ipv4` |
| `src/rib/manager.rs` | `src/rib/adj_rib_in.rs` | `handle_update()` calls `insert_with_path_id()` for Add-Path NLRI | WIRED | `manager.rs:972`: `adj_rib_in.insert_with_path_id(peer, *prefix, *path_id, route)` for section 2b |
| `src/rib/manager.rs` | `src/rib/path_id.rs` | `RibManager` owns `PathIdAllocator`, resets on disconnect | WIRED | `manager.rs:129`: field; `manager.rs:166`: `PathIdAllocator::new()`; `manager.rs:674,1159`: `reset_peer` on teardown |
| `src/rib/manager.rs` | `src/rib/adj_rib_out.rs` | `populate_adj_rib_out_add_path` stores via `set_routes_add_path` | WIRED | `manager.rs:683`: `adj_rib_out.set_routes_add_path(peer_addr, add_path_with_ids)` |
| `src/rib/manager.rs` | `src/bgp/update.rs` | `send_announcements_to_peer` uses `encode_update_add_path` for Add-Path peers | WIRED | `manager.rs:8`: import; `manager.rs:381`: `encode_update_add_path(routes, &[])` in Add-Path branch |
| `src/rib/manager.rs` | `src/rib/path_id.rs` | `PathIdAllocator::next_id` assigns fresh local IDs at encode time | WIRED | `manager.rs:678`: `self.path_id_allocator.next_id(peer_addr, 1, 1)` inside `populate_adj_rib_out_add_path` |

---

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|----------|
| APATH-01 | 29-01 | Router negotiates Add-Path capability (code 69) per-AFI/SAFI with send/receive/both modes | SATISFIED | `capabilities.rs:24,97,194` — codec; `fsm.rs:548-559` — advertisement; `session.rs:195-229` — negotiation |
| APATH-02 | 29-03 | Router encodes 4-byte path identifier prepended to NLRI when sending to Add-Path-capable peers | SATISFIED | `update.rs:1045-1100` — `encode_nlri_with_path_id` + `encode_update_add_path`; `manager.rs:362-384` — send gating |
| APATH-03 | 29-01 | Router decodes path-ID-prefixed NLRI from Add-Path-capable peers | SATISFIED | `update.rs:99-131` — `parse_nlri_list_with_path_id`; `update.rs:588-725` — `parse_update_add_path`; `session.rs:458-459` — dispatch |
| APATH-04 | 29-02 | Router allocates path IDs per (peer, AFI, SAFI) — not reusing upstream path IDs | SATISFIED | `path_id.rs:7-37` — `PathIdAllocator` per-(peer,AFI,SAFI); `manager.rs:674,678` — reset+assign fresh IDs each cycle |
| APATH-05 | 29-03 | Router always includes best path in the advertised path set | SATISFIED | `manager.rs:629-683` — `populate_adj_rib_out_add_path` iterates all AdjRibIn routes; test `populate_adj_rib_out_add_path_peer_always_includes_best_path` at line 8209 |
| APATH-06 | 29-02 | Router stores multiple paths per prefix in Adj-RIB-In from Add-Path peers | SATISFIED | `adj_rib_in.rs:12,28` — 3-tuple key + `insert_with_path_id`; `manager.rs:918-972` — section 2b processing |

All 6 requirements from REQUIREMENTS.md Phase 29 mapping are satisfied. No orphaned requirements detected.

---

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| `src/rib/manager.rs` | 6533 | `FIXME-V6-NH` in test comment | Info | Pre-existing from commit `a5abd41e` (v2.1 era) — not introduced by phase 29; documents a known V6 next-hop rewrite issue tracked separately |

No blockers. No stubs. No placeholder implementations found in phase 29 files.

---

### Human Verification Required

#### 1. RFC 7911 Wire Compatibility with Real BGP Peers

**Test:** Establish a session between OpenRouter (configured with `add_path_send: true`, `add_path_receive: true`) and GoBGP or FRR with Add-Path enabled. Inject multiple routes for the same prefix from different peers.
**Expected:** The Add-Path-capable peer receives multiple paths for the same prefix in separate UPDATE messages, each with a distinct 4-byte path ID. Withdrawing one path_id leaves others intact.
**Why human:** Requires live BGP session with a real Add-Path-capable peer; cannot verify wire format compatibility from unit tests alone.

#### 2. Route-Reflector Path Hiding Prevention

**Test:** Set up a 3-node topology: RR (OpenRouter), client-A, client-B. Both clients advertise the same prefix. Verify client-A receives both paths from the RR (one from itself via RR reflection, one from client-B), not just the best path.
**Expected:** Add-Path prevents the RR from suppressing the second path; both paths appear in client-A's Adj-RIB-In from the RR.
**Why human:** Requires a multi-speaker containerlab topology; the unit tests verify the data model and encoding but not the end-to-end RR path-hiding prevention.

---

### Summary

Phase 29 achieves its goal. All three plans delivered their declared outputs:

- **Plan 29-01** establishes the wire foundation: `Capability::AddPath` codec (code 69), `parse_nlri_list_with_path_id` / `parse_nlri_list_v6_with_path_id`, `parse_update_add_path` dispatch, PeerConfig fields, FSM advertisement, session negotiation populating 4 PeerInfo bools.

- **Plan 29-02** delivers the multi-path data model: `PathIdAllocator` (per-(peer,AFI,SAFI) monotonic IDs starting at 1), AdjRibIn/V6 upgraded to `(addr, len, path_id)` 3-tuple keys, `insert_with_path_id` / `withdraw_path` / `withdraw_all_paths`, RibManager `handle_update` sections 1b+2b with full policy pipeline.

- **Plan 29-03** completes the outbound path: `encode_nlri_with_path_id` / `encode_update_add_path`, AdjRibOut parallel `add_path_tables`, `populate_adj_rib_out_add_path` with best-path guarantee (APATH-05), `send_announcements_to_peer` gating on `peer_add_path_send_ipv4`.

All 685 unit tests pass (0 failures). 28 new Add-Path-specific tests added across the 3 plans. All 6 APATH requirements satisfied. Non-Add-Path peers are unaffected (path_id=0 wrapper, standard encode path). The sole `FIXME-V6-NH` comment is pre-existing from v2.1 and unrelated to Add-Path.

---

_Verified: 2026-03-27T09:30:00Z_
_Verifier: Claude (gsd-verifier)_
