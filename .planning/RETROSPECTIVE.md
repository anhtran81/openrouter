# Project Retrospective

*A living document updated after each milestone. Lessons feed forward into future planning.*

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

### Cumulative Quality

| Milestone | Tests | LOC | New Tests |
|-----------|-------|-----|-----------|
| v1.0 | 253 | ~8,800 | 253 |
| v1.1 | 306 | 11,209 | +53 |
| v2.0 | 364 | 13,530 | +58 |

### Top Lessons (Verified Across Milestones)

1. Ship capabilities atomically — half-implemented features cause production issues (verified v1.1 Route Refresh deferral, v2.0 GR+ERR co-shipping)
2. Separate test topologies for independent features — avoids cross-contamination of test baselines (verified v1.1 BIRD addition, v2.0 auth topology)
3. Interop bugs in peer implementations (FRR, BIRD) shape design decisions as much as RFCs do
