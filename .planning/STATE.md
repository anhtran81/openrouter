---
gsd_state_version: 1.0
milestone: v2.1
milestone_name: IPv6 Unicast MP-BGP
status: unknown
stopped_at: Completed 22-02-PLAN.md (Task 3 deferred to manual lab)
last_updated: "2026-03-22T08:09:51.644Z"
progress:
  total_phases: 6
  completed_phases: 6
  total_plans: 12
  completed_plans: 12
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-22)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 22 — Transport and Containerlab Validation

## Current Position

Phase: 22 (Transport and Containerlab Validation) — EXECUTING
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
| Phase 19 P01 | 4 | 2 tasks | 8 files |
| Phase 19-ipv6-rib-tables P02 | 20 | 2 tasks | 2 files |
| Phase 20-policy-engine-ipv6 P01 | 4 | 2 tasks | 6 files |
| Phase 20-policy-engine-ipv6 P02 | 3 | 2 tasks | 3 files |
| Phase 21-fib-ipv6-sync P01 | 2 | 1 tasks | 3 files |
| Phase 21-fib-ipv6-sync P02 | 7 | 2 tasks | 4 files |
| Phase 22-transport-and-containerlab-validation P01 | 8 | 2 tasks | 5 files |
| Phase 22-transport-and-containerlab-validation P02 | 2 | 2 tasks | 7 files |
| Phase 22-transport-and-containerlab-validation P02 | 4 | 2 tasks | 7 files |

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
- [Phase 19]: RouteV6.next_hop_v6() extracts from MpReachNlri.next_hop_global — IPv4 uses PathAttribute::NextHop but IPv6 NLRI carries next-hop in the attribute itself per RFC 4760
- [Phase 19-ipv6-rib-tables]: V6 outbound bypasses IPv4 MRAI in Phase 19 — V6 MRAI is a Phase 23+ concern
- [Phase 19-ipv6-rib-tables]: populate_adj_rib_out_v6 called alongside populate_adj_rib_out in handle_update — not a separate timer event
- [Phase 19-ipv6-rib-tables]: Split-horizon in populate_adj_rib_out_v6: routes not advertised back to originating peer
- [Phase 20-policy-engine-ipv6]: SetAction::NextHopV6 is no-op in IPv4 apply_set_actions — V6 route map wiring is Plan 20-02
- [Phase 20-policy-engine-ipv6]: Parallel V6 types (PrefixListEntryV6, PrefixListV6) mirror IPv4 counterparts with Ipv6Network — compile-time AF isolation preserved
- [Phase 20-policy-engine-ipv6]: AF guard implemented by looking up PrefixList name in prefix_lists_v6 only — IPv4-only names return false; no cross-family fallback
- [Phase 20-policy-engine-ipv6]: apply_set_actions_v6 omits SetAction::NextHop arm entirely — prevents accidental IPv4 NH injection into V6 routes
- [Phase 20-policy-engine-ipv6]: ipv6_pipeline_tests use iBGP peers (remote_as==local_as) to bypass RFC 8212 without needing route map setup
- [Phase 21-fib-ipv6-sync]: OIF stored in FibCommandV6::Sync as (Ipv6Addr, Option<u32>) — callers resolve interface index before dispatching to FIB layer
- [Phase 21-fib-ipv6-sync]: Conditional output_interface() via builder chaining for link-local next-hops — symmetric with IPv4 builder pattern
- [Phase 21-fib-ipv6-sync]: interface_index stored on PeerConfig (TOML-configured) for link-local OIF resolution — explicit, no runtime netlink calls needed
- [Phase 21-fib-ipv6-sync]: trigger_fib_sync_v6 always called alongside trigger_fib_sync at all 3 sync points — V6 FIB synced in lockstep with IPv4 FIB
- [Phase 22-transport-and-containerlab-validation]: PeerConfig.address: IpAddr (not generic) — serde handles both address families automatically, minimal change
- [Phase 22-transport-and-containerlab-validation]: IPv6 listener failure non-fatal warning — router still works in IPv4-only environments
- [Phase 22-transport-and-containerlab-validation]: TCP-MD5 blocked for IPv6 with Unsupported error at connect time — TCP-AO is the v2.2 solution
- [Phase 22-transport-and-containerlab-validation]: Containerlab validation deferred to manual lab testing — all config and test artifacts complete
- [Phase 22-transport-and-containerlab-validation]: RFC 3849 2001:db8::/32 addressing: frr-v6 on 2001:db8:1::/64, bird-v6 on 2001:db8:2::/64, exports 100::/48 and 200::/48

### Pending Todos

None.

### Blockers/Concerns

- [Phase 21]: Interface index resolution for link-local next-hops needs implementation spike — exact rtnetlink call sequence not in research files
- [Phase 22]: FRR dual-stack behavior may send IPv4 NLRI over IPv6 TCP session uninvited — RibManager must handle mixed-family UPDATEs on same session
- [Phase 22]: TOML backward compat: `PeerConfig::address` Ipv4Addr→IpAddr and `PrefixListEntry::prefix` Ipv4Network→IpNetwork must be tested with real config fixtures before merge

## Session Continuity

Last session: 2026-03-22T08:09:51.638Z
Stopped at: Completed 22-02-PLAN.md (Task 3 deferred to manual lab)
Resume file: None
