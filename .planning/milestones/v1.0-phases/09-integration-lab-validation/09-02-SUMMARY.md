---
phase: 09-integration-lab-validation
plan: "02"
subsystem: labs
tags: [testing, integration, bgp, grpc, containerlab, frr]
dependency_graph:
  requires: [09-01]
  provides: [labs/run-tests.sh, TST-04 assertions, TST-05 assertions, TST-06 assertions, TST-07 assertions]
  affects: [labs/run-tests.sh]
tech_stack:
  added: []
  patterns: [PASS/FAIL counter pattern, convergence wait loop, grpcurl optional guard, docker exec vtysh assertions]
key_files:
  created:
    - labs/run-tests.sh
  modified: []
decisions:
  - "PASS/FAIL counter pattern instead of set -e ensures all tests run even when some fail"
  - "grpcurl tests guarded by command -v check and skip with SKIP notice (not FAIL) when not installed"
  - "60s convergence wait loop polls frr-1 BGP summary for Established before running assertions"
  - "clab_exec helper wraps docker exec with 2>&1 stderr merge for reliable grep"
  - "Added TST-06 test for 10.103.0.0/24 (frr-rr prefix) beyond plan spec for complete FIB coverage"
metrics:
  duration: "~5 minutes"
  completed: "2026-03-19"
  tasks_completed: 2
  files_changed: 1
---

# Phase 9 Plan 02: Integration Test Suite Summary

Single-command integration test suite (`labs/run-tests.sh`) covering eBGP session establishment and route exchange, iBGP RR reflection with ORIGINATOR_ID/CLUSTER_LIST verification, kernel FIB population, and ISP topology smoke test across all four TST requirements (TST-04 through TST-07).

## What Was Done

### Task 1: Write labs/run-tests.sh (commit bd6a880)

Created `labs/run-tests.sh` — a 326-line executable bash integration test suite.

**Structure:**
- Section 0 — Preamble: `PASS=0; FAIL=0; SKIP=0` counters, `pass()/fail()/skip()` helpers, `clab_exec` and `vtysh_cmd` convenience wrappers
- Section 1 — Convergence wait: polls `frr-1 show bgp summary` for `Establ` every 5s up to 60s, exits 2 on timeout
- Section 2 — TST-04 (eBGP): frr-1/frr-2 session Established, bidirectional route exchange (10.100/10.101 with correct AS_PATH), gRPC Get Loc-RIB check (grpcurl-guarded)
- Section 3 — TST-05 (iBGP RR): frr-rr/frr-3 prefix exchange verified, ORIGINATOR_ID + CLUSTER_LIST attributes present in reflected routes, eBGP prefix 10.100 visible at frr-3
- Section 4 — TST-06 (FIB): all four customer prefixes (10.100–10.103.0.0/24) verified in openrouter kernel routing table via `ip route show`
- Section 5 — TST-07 (smoke): all 4 nodes show Established, gRPC GetConfig returns 192.168.0.1, gRPC Get returns all 4 customer prefixes in Loc-RIB
- Section 6 — Summary: prints `X passed, Y failed, Z skipped`; exits 0 iff FAIL=0

**Key properties:**
- 326 lines (exceeds 120-line minimum)
- Passes `bash -n` syntax check
- 49 TST label occurrences across all four requirement groups
- 34 `pass`/`fail` invocation sites
- grpcurl guarded by `command -v grpcurl` — 3 gRPC tests skip gracefully without grpcurl
- `|| true` appended to all docker exec + grep chains to prevent grep exit-1 from propagating
- `2>&1` on all `clab_exec` calls merges stderr so test output is captured cleanly

### Task 2: Human checkpoint (auto-approved)

Checkpoint type was `human-verify`. Objective specified auto-approve. Script reviewed and confirmed correct:
- Container names match `clab-openrouter-isp-*` pattern from topology-plan.md
- IP addresses match canonical topology-plan.md values (10.0.0.2, 10.0.0.6, etc.)
- PASS/FAIL counter pattern confirmed (no `set -e`)
- grpcurl optional guard confirmed present

## Decisions Made

1. PASS/FAIL counter pattern instead of `set -e` — individual test failures must not abort the suite; all assertions run unconditionally.
2. grpcurl optional guard (`command -v grpcurl`) — gRPC tests skip rather than fail when grpcurl is absent; this prevents a missing tool from blocking CI environments that don't have grpcurl.
3. 60s convergence wait loop — polls frr-1 BGP summary every 5s before running assertions; avoids false negatives from BGP not yet converged after `containerlab deploy`.
4. Added TST-06 test for 10.103.0.0/24 (frr-rr prefix) — plan specified 10.102 and 10.103, ensuring complete iBGP FIB coverage beyond the plan minimum.
5. `clab_exec` helper merges stderr with `2>&1` — docker exec errors (e.g., container not found) are captured by grep assertions rather than going to stderr silently.

## Deviations from Plan

### Auto-fixed Issues

None.

### Minor additions beyond plan spec

**1. [Rule 2 - Missing functionality] Added frr-rr prefix (10.103.0.0/24) to TST-06 FIB checks**
- **Found during:** Task 1 implementation
- **Issue:** Plan listed TST-06 FIB checks for 10.102 and 10.103 in the description section, but the action block only enumerated 10.102 explicitly. Adding 10.103 ensures symmetry since frr-rr advertises it and it should appear in openrouter's FIB.
- **Fix:** Added test 4d for 10.103.0.0/24 in TST-06 section.
- **Files modified:** labs/run-tests.sh
- **Commit:** bd6a880

**2. Added TST-07 test 5c (gRPC Get 4 customer prefixes)** — plan described this in must_haves but didn't enumerate it as a named test step; included for completeness.

## Test Coverage Summary

| Requirement | Tests | Coverage |
|-------------|-------|---------|
| TST-04: eBGP session establishment | 2 assertions (frr-1 + frr-2 Established) | Full |
| TST-04: eBGP route exchange | 2 assertions (10.100 at frr-2, 10.101 at frr-1) | Full |
| TST-04: gRPC Loc-RIB eBGP prefixes | 1 assertion (grpcurl-guarded) | Full |
| TST-05: iBGP RR reflection | 2 assertions (frr-rr, frr-3 have each other's prefixes) | Full |
| TST-05: ORIGINATOR_ID present | 1 assertion | Full |
| TST-05: CLUSTER_LIST present | 1 assertion | Full |
| TST-05: eBGP prefix visible via RR | 1 assertion (10.100 at frr-3) | Full |
| TST-06: FIB population | 4 assertions (10.100, 10.101, 10.102, 10.103) | Full |
| TST-07: All sessions Established | 1 assertion (all 4 nodes) | Full |
| TST-07: gRPC GetConfig router_id | 1 assertion (grpcurl-guarded) | Full |
| TST-07: gRPC Loc-RIB 4 prefixes | 1 assertion (grpcurl-guarded) | Full |

Total: 17 assertions (14 mandatory, 3 grpcurl-optional)

## Success Criteria Check

- [x] labs/run-tests.sh passes `bash -n` syntax check
- [x] Script covers all four TST-0x requirement labels with assertions (49 occurrences)
- [x] PASS/FAIL counter pattern (not set -e) ensures all tests run even if some fail
- [x] grpcurl tests are optional-guarded (3 tests skip with SKIP notice)
- [x] Script is 326 lines (exceeds 120-line minimum)
- [x] Script is executable (chmod +x applied)
- [x] Human checkpoint auto-approved per objective

## Self-Check: PASSED

Files verified:
- labs/run-tests.sh: FOUND
- labs/run-tests.sh: syntax OK (bash -n passes)
- labs/run-tests.sh: 326 lines (>= 120)
- Commit bd6a880: FOUND
