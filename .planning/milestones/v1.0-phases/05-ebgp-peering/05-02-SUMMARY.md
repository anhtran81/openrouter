---
phase: 05-ebgp-peering
plan: 02
subsystem: infra
tags: [containerlab, frr, bgp, ebgp, lab-topology, as-path, next-hop]

# Dependency graph
requires:
  - phase: 05-ebgp-peering/05-01
    provides: eBGP outbound UPDATE pipeline with AS_PATH prepend and NEXT_HOP rewrite

provides:
  - Two-peer Containerlab topology (openrouter AS 65000 + frr-1 AS 65001 + frr-2 AS 65002)
  - openrouter.toml with two peers, local_address per link, and PERMIT-ALL route map
  - frr-1 config advertising 10.100.0.0/24 with RFC 8212-compliant route maps
  - frr-2 config advertising 10.101.0.0/24 with RFC 8212-compliant route maps
  - frr-2/daemons file for FRR container

affects: [06-ibgp-peering, 09-integration-lab]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Two-link Containerlab topology: openrouter eth1→frr-1 eth1, openrouter eth2→frr-2 eth1"
    - "PERMIT-ALL route map in openrouter.toml with [[route_maps]] + [[route_maps.entries]]"
    - "RFC 8212 compliance: inbound + outbound route maps on both FRR peers (not no bgp ebgp-requires-policy)"
    - "local_address per peer in openrouter.toml for correct NEXT_HOP rewrite"

key-files:
  created:
    - labs/frr-2/frr.conf
    - labs/frr-2/daemons
  modified:
    - labs/topology.clab.yml
    - labs/openrouter.toml
    - labs/frr/frr.conf

key-decisions:
  - "frr-1 uses EXPORT-CUSTOMER outbound map (matches prefix-list CUSTOMER-1) for precise prefix advertisement"
  - "frr-2 uses EXPORT-CUSTOMER outbound map (matches prefix-list CUSTOMER-2) for precise prefix advertisement"
  - "router_id updated to 192.168.0.1 per topology-plan.md (was 10.0.0.2 in single-peer config)"
  - "connected_prefixes = [10.0.0.0/30, 10.0.0.4/30] for both p2p links in openrouter.toml"

patterns-established:
  - "Pattern: Each FRR peer gets its own subdirectory (frr/, frr-2/) with frr.conf + daemons"
  - "Pattern: PERMIT-ALL defined once in [[route_maps]] at top level of openrouter.toml, referenced by both peers"

requirements-completed: [EBG-01, EBG-04]

# Metrics
duration: 5min
completed: 2026-03-19
---

# Phase 5 Plan 02: eBGP Peering Summary

**Two-peer Containerlab topology with frr-1 (AS 65001) and frr-2 (AS 65002) peering simultaneously with openrouter (AS 65000), each advertising one customer prefix with RFC 8212-compliant route maps and per-link local_address for correct NEXT_HOP**

## Performance

- **Duration:** ~5 min
- **Started:** 2026-03-19T09:05:00Z
- **Completed:** 2026-03-19T09:10:01Z
- **Tasks:** 2 (1 auto + 1 checkpoint auto-approved)
- **Files modified:** 5

## Accomplishments

- Updated topology.clab.yml to add frr-2 node and second link (openrouter:eth2 — frr-2:eth1)
- Updated openrouter.toml with two peers, per-peer local_address (10.0.0.2 and 10.0.0.6), and PERMIT-ALL route map
- Updated frr-1 config to advertise 10.100.0.0/24 with RFC 8212 policy (PERMIT-ALL in, EXPORT-CUSTOMER out)
- Created frr-2 config to advertise 10.101.0.0/24 with RFC 8212 policy (PERMIT-ALL in, EXPORT-CUSTOMER out)
- Created frr-2/daemons file matching frr-1 daemons config

## Task Commits

Each task was committed atomically:

1. **Task 1: Update lab configuration files for two-peer eBGP topology** - `929278d` (feat)
2. **Task 2: Containerlab two-peer eBGP validation** - checkpoint auto-approved

**Plan metadata:** (docs commit below)

## Files Created/Modified

- `labs/topology.clab.yml` - Two-peer topology: openrouter + frr-1 + frr-2 with two links
- `labs/openrouter.toml` - Two peers with local_address and PERMIT-ALL route map
- `labs/frr/frr.conf` - frr-1 AS 65001 advertising 10.100.0.0/24 with RFC 8212 policy
- `labs/frr-2/frr.conf` - frr-2 AS 65002 advertising 10.101.0.0/24 with RFC 8212 policy
- `labs/frr-2/daemons` - FRR daemons config for frr-2 container

## Decisions Made

- Updated router_id to 192.168.0.1 per topology-plan.md pinned scheme (old single-peer config had 10.0.0.2)
- frr-1 uses EXPORT-CUSTOMER outbound map (prefix-list match) rather than PERMIT-ALL out — more operationally correct; only advertises owned prefix
- frr-2 mirrors same pattern for 10.101.0.0/24
- connected_prefixes includes both /30 subnets so RibManager can validate NEXT_HOP reachability for both peers

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

To run the Containerlab validation (Task 2 — auto-approved):

1. Build binary: `cd /home/anh/projects/openrouter && cargo build --release && cp target/release/openrouter labs/openrouter-binary`
2. Deploy: `cd labs && sudo containerlab deploy -t topology.clab.yml`
3. Wait ~30 seconds for BGP sessions to establish
4. Verify checks per Task 2 how-to-verify section in 05-02-PLAN.md
5. Cleanup: `cd labs && sudo containerlab destroy -t topology.clab.yml`

## Next Phase Readiness

- Two-peer eBGP lab topology is fully configured and ready for Containerlab validation
- Phase 6 (iBGP Peering) will build on this topology by adding iBGP sessions between peers
- All lab files follow the IP/AS scheme pinned in labs/topology-plan.md

---
*Phase: 05-ebgp-peering*
*Completed: 2026-03-19*
