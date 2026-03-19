# Project State: OpenRouter

## Current Phase
Phase 2: UPDATE Parsing and RIB Pipeline — **Not Started** (Phase 1 complete)

## Progress
- [x] PROJECT.md created
- [x] Research completed (Stack, Features, Architecture, Pitfalls)
- [x] REQUIREMENTS.md defined (55 v1 requirements)
- [x] ROADMAP.md created (9 phases)
- [x] Phase 1 planned
- [x] Phase 1 Plan 01 executed (BGP wire types, BgpCodec, capabilities)
- [x] Phase 1 Plan 02 executed (BGP FSM — pure state machine with 21 tests)
- [x] Phase 1 Plan 03 executed (Session task + Peer Manager + collision detection)
- [x] Phase 1 executed

## Phase Status

| Phase | Status | Started | Completed |
|-------|--------|---------|-----------|
| 1 - BGP Types, Codec, and FSM | Complete | 2026-03-19 | 2026-03-19 |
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
| 2026-03-19 | Single binary crate with lib.rs (not workspace) | Keeps it simple; lib.rs needed for cargo test --lib |
| 2026-03-19 | anyhow pinned to 1.x (plan said 2.x) | anyhow v2 does not exist on crates.io; 1.x is current stable |
| 2026-03-19 | UPDATE opaque Vec<u8> in Phase 1 | Phase 2 will parse UPDATE path attributes |
| 2026-03-19 | FSM clones state at top of handle() | Avoids Rust borrow conflicts in exhaustive match on (State, Event) |
| 2026-03-19 | ManualStop in Idle is a no-op | No TCP connection exists, so no messages or cleanup needed |
| 2026-03-19 | TcpConnectionFails in OpenSent → Active | Preserves retry possibility per RFC 4271 (not → Idle) |
| 2026-03-19 | futures = 0.3 added for StreamExt/SinkExt on Framed | tokio-util 0.7 Framed implements Stream via futures-core but .next() requires external StreamExt |
| 2026-03-19 | CloseTcpConnection deferred to end of action batch | FSM already orders Notification before Close; deferred close guarantees async send completes first |
| 2026-03-19 | InitiateTcpConnect no-op in session task | PeerManager retry loop owns reconnect; session task does not self-reconnect |

## Notes
- Phase 8 (NETCONF/YANG) flagged for deeper research — no off-the-shelf Rust NETCONF server
- FRR enforces RFC 8212 by default — policy engine (Phase 3) must be complete before useful eBGP testing
- Holo routing suite (holo-routing/holo) is the primary Rust reference implementation
- Rust toolchain installed during Plan 01 execution (was not pre-installed)

## Last Session
- **Stopped at:** Completed Phase 1 Plan 03 (01-03-PLAN.md) — Phase 1 complete
- **Timestamp:** 2026-03-19T06:27:53Z

---
*Last updated: 2026-03-19*
