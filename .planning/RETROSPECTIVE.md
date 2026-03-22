# Project Retrospective

*A living document updated after each milestone. Lessons feed forward into future planning.*

## Milestone: v2.1 — IPv6 Unicast MP-BGP

**Shipped:** 2026-03-22
**Phases:** 6 | **Plans:** 12 | **Tasks:** 18

### What Was Built
- IPv6 wire codec — MP_REACH_NLRI/MP_UNREACH_NLRI parse+encode (RFC 4760/2545) with 32-byte next-hop handling
- IPv6 capability negotiation — AFI=2/SAFI=1 with per-peer enable_ipv6 flag, GR AFI tuple extension
- Parallel IPv6 RIB pipeline — AdjRibInV6/LocRibV6/AdjRibOutV6 with 9-step decision process
- IPv6 policy engine — AF-guarded prefix lists, route maps with NextHopV6, RFC 8212 enforcement
- IPv6 FIB sync — NetlinkFibV6 with link-local next-hop OIF resolution
- Dual-stack transport — IPv4+IPv6 listeners with IPV6_V6ONLY, AF-dispatched connect

### What Worked
- Additive parallel V6 structs instead of generics — zero IPv4 regressions across 364 existing tests
- AFI dispatch at RibManager boundary — session/FSM actors stayed fully AFI-agnostic, no protocol-level changes needed
- Phase ordering (codec → capability → RIB → policy → FIB → transport) — each phase had clean compilation after merge
- enable_ipv6 defaults false via serde(default) — all existing IPv4-only configs worked unchanged
- Milestone audit before completion caught 2 HIGH integration gaps (populate_adj_rib_out_v6 on PeerUp, FIB snapshot link-local) — 2-line fixes each

### What Was Inefficient
- Containerlab live validation deferred again (same pattern as v2.0) — test configs committed but manual lab not run
- Some summary one-liners left blank during execution — had to reconstruct from code changes
- Nyquist VALIDATION.md flags never updated from partial → compliant across all 6 phases

### Patterns Established
- `_v6` suffix convention for parallel address-family types and functions (RouteV6, AdjRibInV6, populate_adj_rib_out_v6)
- AF guard pattern: check `prefix_lists_v6` map for name existence — no cross-family fallback
- `apply_set_actions_v6` omits IPv4-only SetAction arms entirely — compile-time safety against NH injection
- `interface_index` on PeerConfig (TOML-configured) for link-local OIF — no runtime netlink needed
- `trigger_fib_sync_v6` called alongside `trigger_fib_sync` at all sync points — lockstep dual-stack FIB

### Key Lessons
1. Parallel structs over generics for address family extension — generics would have infected every RIB consumer with type parameters, parallel keeps blast radius contained
2. Milestone audit is high-value even for fast milestones — the 2 integration gaps found would have caused real failures in lab testing
3. Link-local IPv6 next-hops need explicit OIF resolution — unlike IPv4 where global next-hops are directly routable, IPv6 link-local addresses are ambiguous without interface binding

### Cost Observations
- Model mix: ~30% opus (planning), ~70% sonnet (execution)
- Sessions: ~2 sessions in 1 day
- Notable: 12 plans executed rapidly; 4,532 LOC added with 122 new tests, highest LOC/plan ratio so far

---

## Milestone: v2.0 — Graceful Restart & Session Hardening

**Shipped:** 2026-03-22
**Phases:** 4 | **Plans:** 9 | **Tasks:** 15

### What Was Built
- TCP-MD5 session authentication (RFC 2385) with kernel setsockopt, FRR + BIRD interop
- Graceful Restart helper role (RFC 4724) — stale route retention, stalepath timer, EoR detection/clearance
- Graceful Restart restarting speaker (RFC 4724) — R bit, Selection Deferral Timer, EoR broadcast
- NOTIFICATION-based GR (RFC 8538) — Hard Reset distinction, graceful CEASE handling
- Enhanced Route Refresh (code 70) advertised atomically with GR (code 64)
- GR/Auth observability via gRPC GetOperationalState

### What Worked
- TCP-MD5 first as independent foundation — validated socket2 listener infrastructure before complex GR work
- Atomic capability shipping (code 64 + code 70 together) — prevented half-implemented capability states
- GrState in RibManager (not PeerManager) — stalepath timer fires route flushes, natural placement
- Separate auth topology (topology-auth.clab.yml) — avoided contaminating 306-test baseline
- Phase 14 combining helper + Enhanced Route Refresh — FRR bug #16126 forced co-shipping, turned constraint into clean design

### What Was Inefficient
- Containerlab integration tests written but deferred in both Phase 14 and 15 — test infrastructure ready but manual verification not yet done
- GR-15 (BoRR/EoRR gating) left as tech debt — operationally benign but incomplete implementation

### Patterns Established
- `handle_*_with_reason()` wrapper pattern for intercepting events before existing handlers (used for Hard Reset)
- `serde(skip)` for runtime-only config fields that shouldn't be deserialized from TOML
- Stalepath deadline as `std::time::Instant` (not tokio Sleep) — enables sync unit tests without Tokio runtime
- Deferral pending peers from PeerUp events only (not config) — prevents non-reconnecting peers from blocking indefinitely

### Key Lessons
1. Advertising a capability without the backing behavior is worse than not advertising — always ship code + behavior atomically
2. FRR bugs shape real-world implementation order (bug #16126 forced code 64 before code 70; bug #20995 requires double restart cycle in tests)
3. Named struct fields (NeighborState) over tuples — extensibility cost is near-zero, tuple debugging cost is high

### Cost Observations
- Model mix: ~30% opus (planning), ~70% sonnet (execution)
- Sessions: ~4 sessions across 3 days
- Notable: 9 plans executed in ~2 hours total wall-clock execution time; planning overhead roughly equal

---

## Cross-Milestone Trends

### Process Evolution

| Milestone | Phases | Plans | Key Change |
|-----------|--------|-------|------------|
| v1.0 | 9 | 24 | Initial project setup, GSD workflow established |
| v1.1 | 3 | 9 | Production hardening, BIRD added as second interop target |
| v2.0 | 4 | 9 | RFC-focused milestone, atomic capability shipping pattern |
| v2.1 | 6 | 12 | Multiprotocol extension, parallel V6 structs pattern, milestone audit value proven |

### Cumulative Quality

| Milestone | Tests | LOC | New Tests |
|-----------|-------|-----|-----------|
| v1.0 | 253 | ~8,800 | 253 |
| v1.1 | 306 | 11,209 | +53 |
| v2.0 | 364 | 13,530 | +58 |
| v2.1 | 486 | 18,062 | +122 |

### Top Lessons (Verified Across Milestones)

1. Ship capabilities atomically — half-implemented features cause production issues (verified v1.1 Route Refresh deferral, v2.0 GR+ERR co-shipping)
2. Separate test topologies for independent features — avoids cross-contamination of test baselines (verified v1.1 BIRD addition, v2.0 auth topology)
3. Interop bugs in peer implementations (FRR, BIRD) shape design decisions as much as RFCs do
4. Milestone audits catch integration gaps that unit tests miss — verified v2.1 PeerUp/FIB bugs found by audit, not by 486 unit tests
5. Parallel address-family types over generics — keeps blast radius contained and existing test suites untouched (verified v2.1 zero IPv4 regressions)
