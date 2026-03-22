---
gsd_state_version: 1.0
milestone: v2.1
milestone_name: IPv6 Unicast MP-BGP
status: ready_to_plan
stopped_at: null
last_updated: "2026-03-22"
progress:
  total_phases: 6
  completed_phases: 0
  total_plans: 0
  completed_plans: 0
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-22)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 17 — Wire Codec (MP_REACH/UNREACH)

## Current Position

Phase: 17 of 22 (Wire Codec)
Plan: — of — (not yet planned)
Status: Ready to plan
Last activity: 2026-03-22 — Roadmap created for v2.1; 22 requirements mapped to 6 phases

Progress: [░░░░░░░░░░] 0% (0/6 phases complete)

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

## Accumulated Context

### Decisions

Recent decisions affecting v2.1 (full log in PROJECT.md):
- Additive parallel V6 structs, not generics — preserves 364-test IPv4 suite untouched
- AFI dispatch at RibManager boundary — session/FSM actors stay fully AFI-agnostic
- TCP-MD5 short-circuited for IPv6 peers — TCP-AO is the proper IPv6 auth solution (v2.2)

### Pending Todos

None.

### Blockers/Concerns

- [Phase 21]: Interface index resolution for link-local next-hops needs implementation spike — exact rtnetlink call sequence not in research files
- [Phase 22]: FRR dual-stack behavior may send IPv4 NLRI over IPv6 TCP session uninvited — RibManager must handle mixed-family UPDATEs on same session
- [Phase 22]: TOML backward compat: `PeerConfig::address` Ipv4Addr→IpAddr and `PrefixListEntry::prefix` Ipv4Network→IpNetwork must be tested with real config fixtures before merge

## Session Continuity

Last session: 2026-03-22
Stopped at: Roadmap created — v2.1 phases 17-22 defined, all 22 requirements mapped
Resume file: None
