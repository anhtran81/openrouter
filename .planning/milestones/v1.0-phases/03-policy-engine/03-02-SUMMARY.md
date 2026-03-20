---
phase: 03-policy-engine
plan: "02"
subsystem: rib
tags: [bgp, policy, rfc8212, rib-manager, frr]

# Dependency graph
requires:
  - phase: 03-01
    provides: "PolicyDb, apply_inbound, apply_outbound, PeerPolicyConfig — policy engine logic"
  - phase: 02-04
    provides: "RibManager Tokio actor, handle_update, handle_peer_down, AdjRibIn/LocRib/AdjRibOut"
provides:
  - "RibManager wired to policy engine: apply_inbound gates all NLRI insertions into Adj-RIB-In"
  - "populate_adj_rib_out pipeline: Loc-RIB → apply_outbound → Adj-RIB-Out for all connected peers"
  - "RFC 8212 eBGP policy enforcement live in route processing pipeline (both inbound and outbound)"
  - "FRR lab config with Phase 1-2 workaround removed — no bgp ebgp-requires-policy gone"
affects:
  - "04-fib-forwarding"
  - "05-ebgp-peering"
  - "06-ibgp-peering"

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "peer_policy_config() helper: resolves PeerPolicyConfig from SocketAddr by looking up config.peers"
    - "populate_adj_rib_out: full Loc-RIB scan → apply_outbound filter → AdjRibOut.set_routes per peer"
    - "RibManager::new accepts RouterConfig; builds PolicyDb at construction time"

key-files:
  created: []
  modified:
    - src/rib/manager.rs
    - labs/frr/frr.conf

key-decisions:
  - "populate_adj_rib_out does full Loc-RIB rebuild per call (acceptable at lab scale; per-change trigger deferred)"
  - "AdjRibOut uses set_routes(peer, Vec<Route>) API — outbound pipeline builds Vec then calls set_routes (not per-prefix insert)"
  - "handle_peer_down removes peer from peer_senders before calling populate_adj_rib_out so downed peer gets no new adj_rib_out entry"
  - "Unknown peer in peer_policy_config defaults to eBGP (conservative RFC 8212 enforcement)"

patterns-established:
  - "Policy enforcement at RibManager boundary: inbound at handle_update NLRI loop, outbound at populate_adj_rib_out"
  - "Test helpers: config_with_ibgp_peer_a(), config_for_outbound_tests() — explicit RouterConfig fixtures for policy tests"

requirements-completed: [POL-03]

# Metrics
duration: 2min
completed: 2026-03-19
---

# Phase 3 Plan 02: Policy Engine Integration Summary

**RibManager wired to policy engine: RFC 8212 eBGP enforcement live via apply_inbound in handle_update and apply_outbound in populate_adj_rib_out pipeline; FRR Phase 1-2 workaround removed**

## Performance

- **Duration:** 2 min
- **Started:** 2026-03-19T07:58:10Z
- **Completed:** 2026-03-19T08:00:28Z
- **Tasks:** 2
- **Files modified:** 2

## Accomplishments

- RFC 8212 inbound enforcement: eBGP routes without inbound policy are silently rejected before entering Adj-RIB-In
- RFC 8212 outbound enforcement: populate_adj_rib_out rebuilds Adj-RIB-Out from Loc-RIB via apply_outbound after every Loc-RIB change
- FRR lab config updated: `no bgp ebgp-requires-policy` workaround removed from labs/frr/frr.conf
- 7 new tests covering RFC 8212 inbound and outbound enforcement scenarios
- 163 total tests pass with zero regressions

## Task Commits

Each task was committed atomically:

1. **Task 1: Extend RibManager with config/policy_db fields and apply_inbound in handle_update** - `0d6a1eb` (feat)
2. **Task 2: FRR lab config update — remove RFC 8212 workaround** - `38bebf6` (feat)

**Plan metadata:** (pending final commit)

## Files Created/Modified

- `src/rib/manager.rs` - Added config/policy_db fields, peer_policy_config() helper, apply_inbound call in handle_update NLRI loop, populate_adj_rib_out() method with calls at end of handle_update and handle_peer_down; updated all tests to use iBGP peer configs; added 7 new RFC 8212 tests
- `labs/frr/frr.conf` - Removed `no bgp ebgp-requires-policy` line and Phase 1-2 workaround comments; updated description to openrouter-phase3

## Decisions Made

- `populate_adj_rib_out` does a full Loc-RIB rebuild on every call rather than incremental updates — acceptable at lab scale, simpler to reason about correctness
- `AdjRibOut.set_routes(peer, Vec<Route>)` API means outbound pipeline builds a Vec per peer then replaces atomically — no per-prefix insert method exists
- `handle_peer_down` removes the peer from `peer_senders` before calling `populate_adj_rib_out` so the downed peer gets no adj_rib_out entry
- Unknown peers (not found in config.peers) default to eBGP = true in `peer_policy_config()` — conservative RFC 8212 enforcement

## Deviations from Plan

None — plan executed exactly as written. The `populate_adj_rib_out` used `set_routes` (the actual AdjRibOut API) instead of `insert` as described in the plan pseudocode, but this is the correct implementation given the existing API.

## Issues Encountered

None.

## User Setup Required

None — no external service configuration required.

## Next Phase Readiness

- Policy engine is fully wired into the route processing pipeline
- RFC 8212 enforcement active on both inbound (Adj-RIB-In gate) and outbound (Adj-RIB-Out population)
- FRR lab is ready for eBGP peering tests once a router binary with RouterConfig loading is implemented
- Phase 4 (FIB and Packet Forwarding) can consume Loc-RIB routes that have already been policy-filtered

---
*Phase: 03-policy-engine*
*Completed: 2026-03-19*
