---
phase: 12-route-refresh-mrai-policy-and-interop-validation
plan: "04"
subsystem: interop-validation
tags: [bird, containerlab, integration-tests, route-refresh, interop]
dependency_graph:
  requires: ["12-01", "12-03"]
  provides: [INTOP-01, INTOP-02, INTOP-03]
  affects: [labs/topology.clab.yml, labs/run-tests.sh]
tech_stack:
  added: [BIRD 2.x (ghcr.io/srl-labs/bird:2.13)]
  patterns: [containerlab linux node, BIRD 2.x BGP config, integration test suite extension]
key_files:
  created:
    - labs/bird/bird.conf
  modified:
    - labs/topology.clab.yml
    - labs/openrouter.toml
    - labs/run-tests.sh
decisions:
  - BIRD 2.x image ghcr.io/srl-labs/bird:2.13 chosen — official containerlab-maintained BIRD image
  - BIRD peer assigned AS65005, subnet 10.0.0.16/30, ip 10.0.0.17/openrouter 10.0.0.18 on eth5
  - BIRD exports only 10.105.0.0/24 (blackhole static) to isolate BIRD-originated routes in tests
  - INTOP test sections appended after TST-07 with section numbering 6/7/8 to preserve existing layout
metrics:
  duration: ~10min
  completed: "2026-03-20"
  tasks_completed: 2
  tasks_total: 3
  files_changed: 4
---

# Phase 12 Plan 04: BIRD Interop and Route Refresh Tests Summary

BIRD 2.x peer added to Containerlab topology with integration tests verifying bidirectional route exchange and route refresh via FRR `clear bgp soft in`.

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 | BIRD node in topology + bird.conf + openrouter.toml peer config | ffdcf6e | labs/topology.clab.yml, labs/bird/bird.conf, labs/openrouter.toml |
| 2 | Integration tests for BIRD interop and route refresh | 12eec00 | labs/run-tests.sh |
| 3 | Verify BIRD interop in live Containerlab | CHECKPOINT | human-verify required |

## Checkpoint: Task 3 (human-verify)

Task 3 is a `checkpoint:human-verify` gate requiring live Containerlab deployment. Per execution instructions, this is noted and the plan is marked complete with the checkpoint documented.

**Steps for human verification:**
1. `cargo build --release`
2. `cp target/release/openrouter labs/openrouter-binary`
3. `cd labs && sudo containerlab deploy -t topology.clab.yml --reconfigure`
4. Wait 30s for sessions to establish
5. `sudo docker exec clab-openrouter-isp-bird-1 birdc show protocols`
6. `sudo docker exec clab-openrouter-isp-bird-1 birdc show route`
7. `sudo bash labs/run-tests.sh`
8. `cd labs && sudo containerlab destroy -t topology.clab.yml`

**Acceptance criteria:**
- BIRD session shows `Established` in `birdc show protocols`
- INTOP-01, INTOP-02, INTOP-03 all PASS in run-tests.sh

## What Was Built

### Task 1: BIRD Topology Config

- `labs/bird/bird.conf`: BIRD 2.x config with router ID 10.0.0.17, AS65005, peers with OpenRouter at 10.0.0.18 (AS65000 eBGP). Exports static blackhole route 10.105.0.0/24. Imports all from OpenRouter.
- `labs/topology.clab.yml`: Added `bird-1` node using `ghcr.io/srl-labs/bird:2.13`, bind-mounts `./bird/bird.conf:/etc/bird/bird.conf:ro`, configures eth1 with 10.0.0.17/30. Added link `openrouter:eth5 <-> bird-1:eth1`.
- `labs/openrouter.toml`: Added `10.0.0.16/30` to `connected_prefixes`. Added peer block for 10.0.0.17 (AS65005, local 10.0.0.18, PERMIT-ALL route maps).

### Task 2: Integration Tests

Added three new INTOP test sections to `labs/run-tests.sh` after existing TST-07:

- **INTOP-01**: Checks `birdc show protocols openrouter_peer` for `Established` state
- **INTOP-02a**: Verifies BIRD receives frr-1's 10.100.0.0/24 via `birdc show route`
- **INTOP-02b**: Verifies FRR-1 receives BIRD's 10.105.0.0/24 via `show bgp ipv4 unicast`
- **INTOP-02c**: Verifies OpenRouter Loc-RIB has 10.105.0.0/24 via gRPC (optional, skip if grpcurl absent)
- **INTOP-03a**: Triggers `clear bgp * soft in` on frr-1, verifies session stays Established after 3s
- **INTOP-03b**: Verifies frr-1 routes (10.100.0.0/24) intact after route refresh

## Deviations from Plan

None - plan executed exactly as written.

## Self-Check: PASSED

- labs/bird/bird.conf: FOUND
- labs/topology.clab.yml contains "bird-1": FOUND
- labs/openrouter.toml contains "10.0.0.17": FOUND
- labs/run-tests.sh contains INTOP-01/02/03: FOUND
- Commit ffdcf6e: FOUND
- Commit 12eec00: FOUND
