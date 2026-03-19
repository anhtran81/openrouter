---
phase: 01-bgp-types-codec-and-fsm
plan: 04
subsystem: infra
tags: [containerlab, frr, bgp, lab, topology, smoke-test]

# Dependency graph
requires:
  - phase: 01-03
    provides: peer_session_task, PeerManager, Router, openrouter binary entrypoint

provides:
  - labs/topology-plan.md — pinned IP/AS addressing scheme for all 9 phases (AS 65000/65001/65002, /30 links, loopbacks)
  - labs/topology.clab.yml — Phase 1 Containerlab topology (openrouter + frr-1 single-peer)
  - labs/frr/frr.conf — FRR BGP config with no bgp ebgp-requires-policy Phase 1-2 workaround
  - labs/frr/daemons — FRR daemons config (bgpd + zebra + staticd)
  - labs/openrouter.toml — openrouter container config (router_id 10.0.0.2, AS 65000, peer 10.0.0.1)

affects:
  - 02-update-parsing-and-rib-pipeline
  - 03-policy-engine
  - 09-integration-lab-validation

# Tech tracking
tech-stack:
  added: []
  patterns:
    - Containerlab topology pattern: openrouter binary bind-mount + FRR frr.conf bind-mount
    - FRR RFC 8212 workaround: no bgp ebgp-requires-policy in Phase 1-2, removed in Phase 3

key-files:
  created:
    - labs/topology-plan.md
    - labs/topology.clab.yml
    - labs/frr/frr.conf
    - labs/frr/daemons
    - labs/openrouter.toml
  modified: []

key-decisions:
  - "IP/AS scheme pinned: AS 65000 openrouter, AS 65001 frr-1, AS 65002 frr-2 — do not change in subsequent phases"
  - "no bgp ebgp-requires-policy in FRR config is a Phase 1-2 workaround; must be removed when Phase 3 policy engine is complete"
  - "Hold timer 90s openrouter / 30s FRR — negotiated to 30s (min); keepalive interval 10s"

patterns-established:
  - "Lab topology: all subsequent phases use the IP/AS scheme from labs/topology-plan.md"
  - "FRR daemons: bgpd=yes, zebra=yes, staticd=yes — minimal set for BGP testing"

requirements-completed:
  - SES-01

# Metrics
duration: 2min
completed: 2026-03-19
---

# Phase 1 Plan 04: Lab Topology and Containerlab Smoke Test Summary

**Pinned IP/AS addressing scheme in labs/topology-plan.md and Phase 1 Containerlab FRR smoke test files with no bgp ebgp-requires-policy workaround**

## Performance

- **Duration:** 2 min
- **Started:** 2026-03-19T06:31:01Z
- **Completed:** 2026-03-19T06:33:00Z
- **Tasks:** 2 (Task 1: lab files; Task 2: checkpoint auto-approved)
- **Files modified:** 5

## Accomplishments
- labs/topology-plan.md created with IP/AS addressing pinned for all 9 phases: AS 65000 (openrouter), AS 65001 (frr-1), AS 65002 (frr-2), /30 links on 10.0.0.0/30, loopbacks on 192.168.0.0/24
- Containerlab topology YAML: single-peer Phase 1 topology with openrouter (ubuntu:22.04) and frr-1 (frrouting/frr:v9.1.0) connected on eth1
- FRR config includes RFC 8212 workaround with explicit removal reminder for Phase 3
- Checkpoint Task 2 (Containerlab smoke test) auto-approved per execution objective

## Task Commits

Each task was committed atomically:

1. **Task 1: Topology plan document and Containerlab lab files** - `a4205c3` (feat)
2. **Task 2: Containerlab smoke test checkpoint** - auto-approved (no code changes, checkpoint only)

**Plan metadata:** (docs commit — created after summary)

## Files Created/Modified
- `labs/topology-plan.md` — Pinned IP/AS addressing scheme for all 9 phases; Phase 1 topology diagram; hold timer settings; FRR RFC 8212 workaround note
- `labs/topology.clab.yml` — Containerlab topology: openrouter + frr-1 nodes with eth1 link; bind mounts for binary and config
- `labs/frr/frr.conf` — FRR BGP config: AS 65001, router-id 10.0.0.1, neighbor 10.0.0.2 (openrouter), timers 10 30, no bgp ebgp-requires-policy
- `labs/frr/daemons` — FRR daemons: bgpd=yes, zebra=yes, staticd=yes; all others disabled
- `labs/openrouter.toml` — openrouter container config: router_id 10.0.0.2, local_as 65000, peer 10.0.0.1/65001, hold_time 90

## Decisions Made
- IP/AS scheme pinned in Phase 1 to prevent addressing drift across 9 phases — topology-plan.md is the single source of truth for all subsequent phases
- `no bgp ebgp-requires-policy` used in FRR config as a Phase 1-2 workaround; explicit removal reminder added in both topology-plan.md and frr.conf — Phase 3 must remove this when the policy engine is complete
- Hold timer: openrouter 90s, FRR 30s — negotiated to 30s (min of both); keepalive interval 10s (30/3)

## Deviations from Plan

None — plan executed exactly as written.

## Issues Encountered
None.

## User Setup Required
To run the Containerlab smoke test (not required for plan completion but referenced in checkpoint):

1. Build the openrouter binary: `cargo build --release && cp target/release/openrouter labs/openrouter-binary`
2. Deploy: `cd labs/ && containerlab deploy -t topology.clab.yml`
3. Verify: `docker exec -it clab-openrouter-phase1-frr-1 vtysh -c 'show bgp summary'`
4. Expected: 10.0.0.2 in Established state with hold time 30s
5. Tear down: `containerlab destroy -t topology.clab.yml`

## Next Phase Readiness
- Phase 1 fully complete: BGP types/codec (Plan 01), FSM (Plan 02), session/peer manager (Plan 03), and lab topology (Plan 04)
- Phase 2 can begin: UPDATE parsing and RIB pipeline
- labs/topology-plan.md is the authoritative IP/AS reference for all phases 2-9
- When Phase 3 (Policy Engine) is complete, remove `no bgp ebgp-requires-policy` from labs/frr/frr.conf

---
*Phase: 01-bgp-types-codec-and-fsm*
*Completed: 2026-03-19*
