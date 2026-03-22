# Milestones: OpenRouter

## v2.0 Graceful Restart & Session Hardening (Shipped: 2026-03-22)

**Phases completed:** 4 phases (13–16), 9 plans, 15 tasks
**Tests:** 306 → 364 (+58 new tests)
**LOC:** 11,209 → 13,530 Rust (+2,321 LOC)
**Timeline:** 3 days (2026-03-19 → 2026-03-22)
**Git range:** `feat(13-01)` → `feat(16-01)`

**Key accomplishments:**

- TCP-MD5 session authentication (RFC 2385) — per-peer password, socket2 setsockopt, FRR+BIRD interop
- Graceful Restart helper role (RFC 4724) — stale route retention, stalepath timer, EoR detection
- GR capability (code 64) and Enhanced Route Refresh (code 70) advertised atomically
- Graceful Restart restarting speaker (RFC 4724) — R bit, Selection Deferral Timer, EoR broadcast
- NOTIFICATION-based GR (RFC 8538) — Hard Reset distinction, graceful CEASE handling
- GR/Auth observability — per-peer GR state and TCP-MD5 status in gRPC GetOperationalState

**Known gaps (tech debt):**

- GR-15: BoRR/EoRR handler doesn't gate on peer_supports_enhanced_route_refresh (operationally benign per RFC 7313 §4)
- Containerlab GR integration tests deferred (test infrastructure complete)

---

## v1.1 BGP Production Readiness (Shipped: 2026-03-20)

**Phases completed:** 3 phases, 9 plans, 10 tasks

**Key accomplishments:**

- (none recorded)

---

## v1.0 — BGP Router in ISP Lab Topology

**Completed:** 2026-03-19

**What shipped:**

- BGP-4 FSM + wire codec (RFC 4271)
- UPDATE parsing with RFC 7606 error handling
- RIB pipeline (Adj-RIB-In, Loc-RIB, Adj-RIB-Out) with 9-step decision process
- Policy engine (prefix lists, route maps, RFC 8212 enforcement)
- FIB sync to kernel via Netlink
- eBGP peering (AS_PATH prepend, NEXT_HOP rewrite, multi-peer)
- iBGP peering (LOCAL_PREF, next-hop-self, split horizon)
- Route Reflector (RFC 4456, loop prevention)
- gRPC management interface (GetOperationalState, ApplyConfig, soft-reconfig)
- Containerlab integration lab with FRR peers + automated test suite

**Phases:** 1–9 (24 plans)
**Requirements:** 55 v1 requirements

---
*Last updated: 2026-03-20*
