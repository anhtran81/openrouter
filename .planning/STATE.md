---
gsd_state_version: 1.0
milestone: v2.3
milestone_name: BGP Security & Path Diversity
status: Phase complete — ready for verification
stopped_at: Completed 29-path-diversity plan 03 (29-03-PLAN.md)
last_updated: "2026-03-27T08:35:21.135Z"
progress:
  total_phases: 4
  completed_phases: 4
  total_plans: 11
  completed_plans: 11
---

# Project State: OpenRouter

## Project Reference

See: .planning/PROJECT.md (updated 2026-03-23)

**Core value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology
**Current focus:** Phase 29 — Path Diversity

## Current Position

Phase: 29 (Path Diversity) — EXECUTING
Plan: 3 of 3

## Performance Metrics

**Velocity (v2.2 reference):**

- Total plans completed: 61 (across v1.0–v2.2)
- Average duration: ~45 min/plan
- v2.2: 7 plans, ~1 day total

**By Phase (v2.3 — not started):**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| 26 | 2 | - | - |
| 27 | 3 | - | - |
| 28 | 3 | - | - |
| 29 | 3 | - | - |
| Phase 26-session-hardening P01 | 10 | 2 tasks | 7 files |
| Phase 26 P02 | 35 | 2 tasks | 10 files |
| Phase 27-route-leak-prevention P01 | 11 | 2 tasks | 8 files |
| Phase 27-route-leak-prevention P01 | 7 | 2 tasks | 8 files |
| Phase 27-route-leak-prevention P02 | 13 | 2 tasks | 15 files |
| Phase 27-route-leak-prevention P03 | 5 | 2 tasks | 5 files |
| Phase 28-origin-security P01 | 13 | 2 tasks | 16 files |
| Phase 28-origin-security P02 | 10 | 2 tasks | 5 files |
| Phase 28-origin-security P03 | 11 | 2 tasks | 7 files |
| Phase 29-path-diversity P01 | 90 | 2 tasks | 19 files |
| Phase 29-path-diversity P02 | 706 | 2 tasks | 5 files |
| Phase 29-path-diversity P03 | 45 | 1 tasks | 5 files |

## Accumulated Context

### Decisions

Key decisions logged in PROJECT.md.
Recent decisions affecting v2.3:

- [v2.3 roadmap]: Build order lowest blast-radius first: GTSM/Shutdown → Roles/OTC → RPKI → Add-Path
- [v2.3 roadmap]: Add-Path path IDs are per-session not global; Loc-RIB key must include peer_addr
- [v2.3 roadmap]: Define ValidationState + Route::rpki_validity + decision-process tiebreaker BEFORE implementing RTR client
- [v2.3 roadmap]: RPKI VRP table lifetime independent of RTR connection state (stale retention per RFC 8210)
- [v2.3 roadmap]: OTC attribute (type 35) must NOT flow through unknown-transitive passthrough path
- [Phase 26-session-hardening]: GTSM branch placed before non-GTSM connect branches; socket2 required for setsockopt before connect()
- [Phase 26-session-hardening]: mod gtsm added to main.rs separately (binary crate needs explicit module declarations like mod tcp_md5 and mod bfd)
- [Phase 26]: RFC 9003 shutdown reason carried in PeerEvent::SessionDown field (not separate event) for minimal change to existing propagation path
- [Phase 26]: BgpNeighborSummary last_shutdown_reason as empty string (not proto optional) — consistent with other nullable string fields in this codebase
- [Phase 27-route-leak-prevention]: BgpRole enum in config::types imported by bgp::capabilities — avoids circular dependency
- [Phase 27-route-leak-prevention]: OTC match arm placed BEFORE _ fallthrough in parse_update — critical correctness constraint from RFC 9234
- [Phase 27-route-leak-prevention]: OnlyToCustomer encodes with flags=0xC0 (OPTIONAL|TRANSITIVE) per RFC 9234 §4
- [Phase 27-route-leak-prevention]: BgpRole enum in config::types imported by bgp::capabilities — avoids circular dependency
- [Phase 27-route-leak-prevention]: OTC match arm placed BEFORE _ fallthrough in parse_update — type 35 must not flow through unknown-transitive path
- [Phase 27-route-leak-prevention]: OnlyToCustomer encodes with flags=0xC0 (OPTIONAL|TRANSITIVE) per RFC 9234 §4
- [Phase Phase 27-02]: OTC ingress check fires on entire UPDATE: if any NLRI carries OTC from downlink peer, reject all NLRI and skip IPv6 MP_REACH_NLRI block
- [Phase Phase 27-02]: apply_otc_egress called only for eBGP peers — iBGP path does not add OTC per RFC 9234
- [Phase Phase 27-02]: PeerInfo::peer_bgp_role populated in both session.rs and peer_manager.rs for RibManager PeerUp consistency
- [Phase Phase 27-03]: BGP Role stored as lowercase string in NeighborState and proto (not enum) — format!("{:?}", r).to_lowercase() matches RFC 9234 role names
- [Phase Phase 27-03]: peer_bgp_role cleared to None on SessionDown — role is negotiated per session, not persisted across reconnects
- [Phase Phase 28-01]: HashMap<(IpAddr, u8), Vec<VrpEntry>> for RPKI VRP table — avoids ipnetwork/ipnet mismatch, O(32) covering-prefix scan per route
- [Phase Phase 28-01]: ValidationState derives Default=NotFound — all Route/RouteV6 construction sites use rpki_validity: Default::default()
- [Phase Phase 28-01]: RPKI tiebreaker (step_rpki_validity) placed after eBGP/iBGP (step 5), before oldest_route (step 7) per RFC 6811 §5
- [Phase Phase 28-02]: RpkiManager retry_interval configurable via with_retry_interval() builder — avoids 60s waits in reconnect tests while keeping production default
- [Phase Phase 28-02]: Pending VrpTable buffer for Reset Query responses — atomic swap on EndOfData prevents partial state visible to RibManager during download
- [Phase Phase 28-02]: VrpTable Arc created unconditionally in router.rs — RibManager always has the pointer even when RPKI is disabled
- [Phase Phase 28-03]: try_read() in UpdateReceived: avoids blocking synchronous path; NotFound fallback on contention safe (re-validated on next VrpUpdate)
- [Phase Phase 28-03]: update_rpki_validity() closure on AdjRibIn/AdjRibInV6: avoids exposing private tables field, returns changed prefix set for targeted decision re-run
- [Phase Phase 28-03]: handle_rpki_vrp_update() as pub async method: testable standalone without full RibManager::run() loop
- [Phase 29-path-diversity]: RFC 7911 Add-Path direction bits encoded as u8: 1=receive, 2=send, 3=both in (AFI, SAFI, dir) tuples
- [Phase 29-path-diversity]: Session negotiation: peer_add_path_recv_ipv4 set only when local receive config AND peer capability agree
- [Phase 29-path-diversity]: parse_update_add_path dispatched based on negotiated session state, not raw capability presence
- [Phase Phase 29-02]: routes_for_prefix/peer_routes return types extended with path_id u32 — callers ignore with _path_id since best-path selection operates on Route attributes not IDs
- [Phase Phase 29-02]: withdraw() wrapper calls withdraw_all_paths (non-Add-Path backward compat); withdraw_path for RFC 7911 specific path_id removal
- [Phase Phase 29-02]: path_id_allocator.reset_peer called only in handle_peer_down_non_gr — GR path defers until stalepath timer expiry which eventually calls handle_peer_down_non_gr
- [Phase 29-path-diversity]: Option A parallel add_path_tables in AdjRibOut: lower blast radius, existing callers unaffected
- [Phase 29-path-diversity]: PathIdAllocator reset per populate_adj_rib_out_add_path cycle: fresh sequential IDs starting at 1, never reuse upstream IDs (RFC 7911)
- [Phase 29-path-diversity]: encode_attribute_pub wrapper: avoids making encode_attribute public, used for attr-based grouping in Add-Path send path

### Pending Todos

None.

### Blockers/Concerns

- [Phase 28 start]: RPKI re-validation trigger on VRP delta — batch vs. delta-driven design decision needed before RpkiManager implementation
- [Phase 29 start]: GR stale-route tracking (gr_state.rs) must extend stale key to include path_id; not in architecture research — confirm scope

## Session Continuity

Last session: 2026-03-27T08:35:21.127Z
Stopped at: Completed 29-path-diversity plan 03 (29-03-PLAN.md)
Resume file: None
