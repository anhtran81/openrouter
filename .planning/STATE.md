---
gsd_state_version: 1.0
milestone: v2.1
milestone_name: IPv6 Unicast MP-BGP
status: unknown
stopped_at: Completed 18-02-PLAN.md
last_updated: "2026-03-22T05:46:30.940Z"
progress:
  total_phases: 6
  completed_phases: 2
  total_plans: 4
  completed_plans: 4
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-22)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 18 — Capability Negotiation

## Current Position

Phase: 18 (Capability Negotiation) — EXECUTING
Plan: 2 of 2

## Performance Metrics

**Velocity (v2.0 reference):**

- Total plans completed: 9
- Average duration: unknown
- Total execution time: ~1 day

**By Phase (v2.1):**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| 17-22 | TBD | - | - |

*Updated after each plan completion*
| Phase 17 P01 | 3m | 1 tasks | 2 files |
| Phase 17 P02 | 2m | 1 tasks | 1 files |
| Phase 18 P01 | 5 | 1 tasks | 6 files |
| Phase 18 P02 | 8 | 1 tasks | 12 files |

## Accumulated Context

### Decisions

Recent decisions affecting v2.1 (full log in PROJECT.md):

- Additive parallel V6 structs, not generics — preserves 364-test IPv4 suite untouched
- AFI dispatch at RibManager boundary — session/FSM actors stay fully AFI-agnostic
- TCP-MD5 short-circuited for IPv6 peers — TCP-AO is the proper IPv6 auth solution (v2.2)
- [Phase 17]: Stub encoding arms for MpReachNlri/MpUnreachNlri: inbound-only codec in phase 17, outbound advertisement in future phases
- [Phase 17]: FRR/BIRD :: / fe80::X normalization: when 32-byte next-hop global is UNSPECIFIED, promote link-local to global with next_hop_link_local=None
- [Phase 17]: MP attributes use OPTIONAL (0x80) only — not TRANSITIVE per RFC 4760 §5
- [Phase 17]: 16-byte next-hop for link-local=None, 32-byte for Some — RFC 2545 §2 wire form
- [Phase 17]: SNPA count byte=0x00 required even when empty — RFC 4760 §3
- [Phase 18]: enable_ipv6 defaults false via serde(default) — all existing IPv4-only peers unaffected
- [Phase 18]: build_open() uses mutable caps vec with conditional push for clean per-AFI capability insertion
- [Phase 18]: GR AFI list extends (not replaces) when IPv6 enabled — both (1,1,false) and (2,1,false) present
- [Phase 18]: IPv6 gating guard uses _supports_ipv6 with underscore prefix to avoid dead-code warnings until Phase 19 adds IPv6 RIBs
- [Phase 18]: Capability extraction follows same one-liner pattern as peer_supports_gr using matches! macro for consistency

### Pending Todos

None.

### Blockers/Concerns

- [Phase 21]: Interface index resolution for link-local next-hops needs implementation spike — exact rtnetlink call sequence not in research files
- [Phase 22]: FRR dual-stack behavior may send IPv4 NLRI over IPv6 TCP session uninvited — RibManager must handle mixed-family UPDATEs on same session
- [Phase 22]: TOML backward compat: `PeerConfig::address` Ipv4Addr→IpAddr and `PrefixListEntry::prefix` Ipv4Network→IpNetwork must be tested with real config fixtures before merge

## Session Continuity

Last session: 2026-03-22T05:46:30.935Z
Stopped at: Completed 18-02-PLAN.md
Resume file: None
