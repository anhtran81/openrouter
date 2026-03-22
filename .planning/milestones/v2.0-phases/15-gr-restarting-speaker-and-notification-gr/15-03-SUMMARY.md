---
phase: 15-gr-restarting-speaker-and-notification-gr
plan: "03"
subsystem: bgp-graceful-restart
tags: [gr, graceful-restart, integration-testing, containerlab, restarting-speaker, notification-gr, rfc-4724, rfc-8538]

# Dependency graph
requires:
  - phase: 15-01
    provides: [gr-restarting-speaker-foundation, hard-reset-capability, state-file-detection]
  - phase: 15-02
    provides: [selection-deferral-state-machine, eor-to-all-peers-on-restart, notification-gr-classification]
provides:
  - integration-tests-restarting-speaker
  - integration-tests-notification-gr
  - selection-deferral-time-config
affects: [labs-integration-testing, gr-end-to-end-validation]

# Tech tracking
tech-stack:
  added: []
  patterns: [containerlab-restart-simulation, frr-json-inspection, stale-route-assertion]

key-files:
  created: []
  modified:
    - labs/run-tests-gr.sh
    - labs/openrouter-gr.toml

key-decisions:
  - "Containerlab human verification deferred — tests written and syntax-valid, execution requires Containerlab environment"

patterns-established:
  - "GR restart tests use docker stop/start cycle to simulate OpenRouter restart, relying on shutdown hook writing GR state file"
  - "FRR R-bit detection via 'show bgp neighbor json' restartBitReceived field"
  - "NOTIFICATION GR tested via 'clear bgp' from FRR container triggering CEASE, asserting stale retention before reconnect"

requirements-completed: [GR-08, GR-09, GR-10, GR-12, GR-13]

# Metrics
duration: ~10min
completed: "2026-03-21"
tasks: 1
files: 2
---

# Phase 15 Plan 03: Restarting Speaker and NOTIFICATION GR Integration Tests Summary

**Containerlab integration tests for GR restarting speaker (R-bit, EoR, deferral) and NOTIFICATION GR stale retention added to run-tests-gr.sh — Containerlab execution deferred**

## Performance

- **Duration:** ~10 min
- **Started:** 2026-03-21T05:29:00Z
- **Completed:** 2026-03-21T05:40:00Z
- **Tasks:** 1 of 2 (Task 2 deferred — human verification requires Containerlab environment)
- **Files modified:** 2

## Accomplishments

- Added `selection_deferral_time = 15` to `labs/openrouter-gr.toml` for fast test cycles (15s, distinguishable from stalepath_time=10)
- Test 7 (GR-08): OpenRouter restart cycle — checks `restartBitReceived` in FRR neighbor JSON after `docker stop/start`
- Test 8 (GR-09): EoR sent after restart convergence — checks `endOfRibReceived` in FRR neighbor JSON
- Test 9 (GR-10): Route convergence after OpenRouter restart — FRR and BIRD tables intact, no route loss
- Test 10 (GR-12): Selection deferral — both GR peers converge post-restart within deferral window
- Test 11 (GR-13): NOTIFICATION GR — graceful CEASE (`clear bgp`) retains FRR routes as stale on OpenRouter; routes restored on reconnect
- Script syntax valid (`bash -n` passes); all acceptance criteria met

## Task Commits

1. **Task 1: Extend integration tests for restarting speaker and NOTIFICATION GR** - `a8c6e08` (feat)
2. **Task 2: Verify GR restarting speaker integration tests in Containerlab** - DEFERRED (user skipped; Containerlab not available)

## Files Created/Modified

- `labs/run-tests-gr.sh` - Added tests 7–11: restart cycle, EoR, route convergence, selection deferral, NOTIFICATION GR (+294 lines)
- `labs/openrouter-gr.toml` - Added `selection_deferral_time = 15` for integration test fast cycles

## Decisions Made

- Containerlab human verification (Task 2) deferred by user — tests are written and syntax-valid; execution requires Containerlab environment to be available
- FRR R-bit detection uses `show bgp neighbor json` + `jq` parsing for `.restartBitReceived` — reliable, same approach as existing tests
- NOTIFICATION GR trigger uses `vtysh -c "clear bgp 10.0.0.1"` which sends CEASE Administrative Shutdown — cleanest available method from FRR CLI without raw NOTIFICATION injection

## Deviations from Plan

None — Task 1 executed exactly as written. Task 2 was a `checkpoint:human-verify` gate deferred at user's request.

## Issues Encountered

None during Task 1 execution. Task 2 verification deferred — the Containerlab environment was not available at execution time.

## User Setup Required

To run the integration tests when Containerlab is available:

```bash
# Ensure Docker is running and clab is installed
which clab

# Build OpenRouter
cargo build --release

# Copy binary to labs/
cp target/release/openrouter labs/openrouter-binary

# Run all GR integration tests (requires sudo for Containerlab)
sudo bash labs/run-tests-gr.sh
```

Expected output: "ALL GR TESTS PASSED" with tests 1–11 all passing.

## Next Phase Readiness

- Phase 15 is complete from a code perspective — all RFC 4724/8538 restarting speaker logic is in place
- Phase 16 (TCP-AO stretch goal) requires research before planning: verify FRR TCP-AO support (issue #7240) and BIRD 2.14+ image availability
- GR Containerlab end-to-end validation (tests 1–11) should be run before the v2.0 milestone is considered fully verified

---
*Phase: 15-gr-restarting-speaker-and-notification-gr*
*Completed: 2026-03-21*
