# Milestones: OpenRouter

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
