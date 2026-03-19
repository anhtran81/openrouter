# Project State: OpenRouter

## Current Phase
Phase 1: BGP Types, Codec, and FSM — **Not Started**

## Progress
- [x] PROJECT.md created
- [x] Research completed (Stack, Features, Architecture, Pitfalls)
- [x] REQUIREMENTS.md defined (55 v1 requirements)
- [x] ROADMAP.md created (9 phases)
- [ ] Phase 1 planned
- [ ] Phase 1 executed

## Phase Status

| Phase | Status | Started | Completed |
|-------|--------|---------|-----------|
| 1 - BGP Types, Codec, and FSM | Not Started | — | — |
| 2 - UPDATE Parsing and RIB Pipeline | Not Started | — | — |
| 3 - Policy Engine | Not Started | — | — |
| 4 - FIB and Packet Forwarding | Not Started | — | — |
| 5 - eBGP Peering | Not Started | — | — |
| 6 - iBGP Peering | Not Started | — | — |
| 7 - Route Reflector | Not Started | — | — |
| 8 - NETCONF/YANG Management Interface | Not Started | — | — |
| 9 - Integration Lab Validation | Not Started | — | — |

## Decisions Log

| Date | Decision | Rationale |
|------|----------|-----------|
| 2026-03-19 | BGP first, other protocols later | Most interesting for ISP work, manageable scope |
| 2026-03-19 | Rust implementation | Memory safety + performance + learning goal |
| 2026-03-19 | Software-only on commodity hardware | Keeps scope to code |
| 2026-03-19 | 9-phase fine granularity | Split at natural seams: UPDATE/Policy, FIB/eBGP, iBGP/RR |
| 2026-03-19 | NETCONF/YANG deferred to Phase 8 | Highest-risk component, needs stable BGP data structures first |

## Notes
- Phase 8 (NETCONF/YANG) flagged for deeper research — no off-the-shelf Rust NETCONF server
- FRR enforces RFC 8212 by default — policy engine (Phase 3) must be complete before useful eBGP testing
- Holo routing suite (holo-routing/holo) is the primary Rust reference implementation

---
*Last updated: 2026-03-19*
