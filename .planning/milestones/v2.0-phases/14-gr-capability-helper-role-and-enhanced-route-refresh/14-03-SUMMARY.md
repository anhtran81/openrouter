---
phase: 14-gr-capability-helper-role-and-enhanced-route-refresh
plan: "03"
subsystem: infra
tags: [containerlab, frr, bird, bgp, graceful-restart, integration-testing]

# Dependency graph
requires:
  - phase: 14-gr-capability-helper-role-and-enhanced-route-refresh
    provides: GR helper state machine, EoR detection, stalepath timer (14-02)
  - phase: 13-tcp-md5-authentication
    provides: Containerlab topology + integration test script pattern (labs/topology-auth.clab.yml, labs/run-tests-auth.sh)
provides:
  - GR-specific Containerlab topology with FRR and BIRD peers (topology-gr.clab.yml)
  - OpenRouter GR config with stalepath_time=10 for fast test cycles
  - FRR config with bgp graceful-restart and two announced prefixes
  - BIRD config with graceful restart enabled and two announced prefixes
  - Integration test script validating all GR success criteria (run-tests-gr.sh)
affects: [phase-15-restarting-speaker, phase-16-tcp-ao]

# Tech tracking
tech-stack:
  added: []
  patterns:
    - "Separate GR topology (topology-gr.clab.yml) avoids contaminating existing baselines"
    - "stalepath_time=10 for fast integration test cycles (vs 360s production default)"
    - "FRR /30 subnets per peer link (10.0.0.0/30 for FRR, 10.0.0.4/30 for BIRD)"
    - "FRR and BIRD each announce distinct prefixes (192.168.x vs 172.16.x) for test disambiguation"

key-files:
  created:
    - labs/topology-gr.clab.yml
    - labs/openrouter-gr.toml
    - labs/frr-gr/frr.conf
    - labs/frr-gr/daemons
    - labs/bird-gr/bird.conf
    - labs/run-tests-gr.sh
    - labs/start-openrouter-gr.sh
  modified: []

key-decisions:
  - "Human verification (Task 3 / Containerlab run) deferred by user — integration test script is complete and ready to execute"
  - "FRR bug #20995 (routes removed on first GR failure) documented in test script with note that second restart cycle is authoritative"

patterns-established:
  - "Integration test scripts follow run-tests-auth.sh pattern: build binary, deploy topology, retry-loop for convergence, assert, destroy"
  - "Checkpoint:human-verify gates can be explicitly deferred; plan still completes with deferred status noted in summary"

requirements-completed: [GR-01, GR-02, GR-03, GR-04, GR-05, GR-06, GR-07, GR-14, GR-15]

# Metrics
duration: ~20min
completed: 2026-03-21
---

# Phase 14 Plan 03: GR Integration Test Infrastructure Summary

**GR Containerlab topology and integration test script for FRR/BIRD restart cycles, stalepath timer expiry, and capability verification — human Containerlab run deferred**

## Performance

- **Duration:** ~20 min
- **Started:** 2026-03-21
- **Completed:** 2026-03-21
- **Tasks:** 2 of 3 (Task 3 deferred by user)
- **Files created:** 7

## Accomplishments

- Created GR-specific Containerlab topology with FRR (AS 65001, two prefixes: 192.168.1-2.0/24) and BIRD (AS 65002, two prefixes: 172.16.1-2.0/24) peers
- Created OpenRouter GR config with stalepath_time=10 for fast integration test cycles
- Created comprehensive integration test script (run-tests-gr.sh) covering: GR capability advertisement, FRR restart cycle with stale retention and EoR clearing, stalepath timer expiry, and BIRD restart cycle
- Documented FRR bug #20995 in test script with guidance on second-restart validation

## Task Commits

Each task was committed atomically:

1. **Task 1: GR Containerlab topology, FRR config, BIRD config, and OpenRouter config** - `8ec2143` (feat)
2. **Task 2: GR integration test script** - `84c2484` (feat)
3. **Task 3: Human verification of GR integration tests** - DEFERRED (user skipped Containerlab run)

## Files Created

- `labs/topology-gr.clab.yml` - Three-node Containerlab topology: openrouter, frr-gr, bird-gr with /30 point-to-point links
- `labs/openrouter-gr.toml` - OpenRouter config: AS 65000, two peers with stalepath_time=10
- `labs/frr-gr/frr.conf` - FRR config: bgp graceful-restart, stalepath-time 30, restart-time 120, announces 192.168.1-2.0/24
- `labs/frr-gr/daemons` - FRR daemon config: bgpd, zebra, staticd enabled
- `labs/bird-gr/bird.conf` - BIRD config: graceful restart yes, restart time 120, announces 172.16.1-2.0/24
- `labs/run-tests-gr.sh` - Integration test script: 6 test groups covering all GR success criteria (GR-01 through GR-07, GR-14, GR-15)
- `labs/start-openrouter-gr.sh` - OpenRouter startup script for GR topology

## Decisions Made

- **Deferred human verification:** User explicitly chose to skip the Containerlab integration run (Task 3 checkpoint). The test infrastructure (topology, configs, script) is complete and ready to execute when a Containerlab environment is available.
- **FRR bug #20995 documentation:** Test script includes explicit note that first GR restart may lose routes on FRR's RIB side (FRR bug, not OpenRouter bug); second restart cycle is authoritative for validation.

## Deviations from Plan

None - Tasks 1 and 2 executed exactly as written. Task 3 was a `checkpoint:human-verify` gate that the user explicitly deferred.

## Issues Encountered

None during automated tasks. Task 3 (Containerlab run) was not executed — deferred by user request. The integration test script is syntactically valid (`bash -n` passes) and ready to run.

## Deferred Work

**Task 3: Human verification of GR integration tests**
- Status: Deferred by user
- What's needed: Containerlab-capable environment with Docker, `clab` CLI, and `sudo` access
- How to run: `sudo bash labs/run-tests-gr.sh` from project root
- Expected outcome: All 6 test groups pass; "ALL GR TESTS PASSED" printed at end
- FRR bug #20995 note: if first restart fails, run second restart cycle to confirm OpenRouter behavior is correct

## User Setup Required

None - no external service configuration required. Containerlab environment needed to actually run `run-tests-gr.sh`.

## Next Phase Readiness

- GR integration test infrastructure is complete and ready to execute
- Phase 14 as a whole is complete: capability encoding (14-01), helper state machine + EoR (14-02), topology + test script (14-03)
- Phase 15 (restarting speaker role) can proceed — builds on the helper role GR state machine from 14-02
- Outstanding: Containerlab validation should be run before Phase 15 ships to confirm end-to-end behavior

---
*Phase: 14-gr-capability-helper-role-and-enhanced-route-refresh*
*Completed: 2026-03-21*
