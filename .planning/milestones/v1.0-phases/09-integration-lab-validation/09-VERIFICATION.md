---
phase: 09-integration-lab-validation
verified: 2026-03-19T00:00:00Z
status: gaps_found
score: 10/12 must-haves verified
gaps:
  - truth: "Forwarding test: ping from frr-1 through openrouter to 10.101.0.0/24 (frr-2's prefix) succeeds"
    status: failed
    reason: "run-tests.sh contains zero ping commands. TST-06 only checks the kernel FIB with 'ip route show' (4 prefix presence checks). No actual packet forwarding is tested. The plan explicitly required a ping assertion and listed it as a key link (pattern: 'ping.*10.101')."
    artifacts:
      - path: "labs/run-tests.sh"
        issue: "Section 4 (TST-06) uses 'ip route show' only. No docker exec ping commands present anywhere in the file."
    missing:
      - "Add ping assertion in TST-06: docker exec clab-openrouter-isp-frr-1 ping -c 3 -W 2 10.101.0.1 (or 10.0.0.5 if 10.101.0.1 is not assigned to frr-2 interface)"
      - "Add reverse ping: docker exec clab-openrouter-isp-frr-2 ping -c 3 -W 2 10.100.0.1 to test bidirectional forwarding"

  - truth: "labs/README.md gRPC examples use correct method names matching the proto definition"
    status: failed
    reason: "README.md shows two non-existent RPC methods: 'openrouter.ManagementService/GetOperationalState' and 'openrouter.ManagementService/ApplyConfig'. The proto defines only Get, GetConfig, EditConfig in package openrouter.v1. The package prefix in README examples is also wrong ('openrouter.' instead of 'openrouter.v1.'). run-tests.sh correctly uses 'openrouter.v1.ManagementService/Get' and 'openrouter.v1.ManagementService/GetConfig'."
    artifacts:
      - path: "labs/README.md"
        issue: "Lines 93, 141, 142, 144-146: GetOperationalState and ApplyConfig do not exist in proto/openrouter.proto. Package prefix 'openrouter.' should be 'openrouter.v1.'"
    missing:
      - "Replace 'openrouter.ManagementService/GetOperationalState' with 'openrouter.v1.ManagementService/Get'"
      - "Replace 'openrouter.ManagementService/ApplyConfig' with 'openrouter.v1.ManagementService/EditConfig'"
      - "Fix all grpcurl examples to use package prefix 'openrouter.v1.' to match proto package declaration"
human_verification:
  - test: "Deploy topology and run sudo bash labs/run-tests.sh"
    expected: "All mandatory tests PASS, exit code 0"
    why_human: "Containerlab + Docker required to actually execute the test suite against live containers"
  - test: "Verify iBGP route reflection produces ORIGINATOR_ID and CLUSTER_LIST in FRR output"
    expected: "frr-rr 'show bgp ipv4 unicast 10.102.0.0/24' shows both Originator and Cluster attributes"
    why_human: "Depends on live FRR container behavior that cannot be verified statically"
---

# Phase 9: Integration Lab Validation — Verification Report

**Phase Goal:** Validate OpenRouter in a complete ISP topology against FRR peers — all protocol behaviour verified end-to-end, test suite reproducible.
**Verified:** 2026-03-19
**Status:** gaps_found
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | Containerlab topology is named openrouter-isp and documents the complete ISP scenario | VERIFIED | topology.clab.yml line 1: `name: openrouter-isp`; 5 nodes (openrouter, frr-1, frr-2, frr-3, frr-rr), 4 links |
| 2 | openrouter.toml includes management_addr so gRPC binds at [::]:50051 | VERIFIED | openrouter.toml line 2: `management_addr = "[::]:50051"` |
| 3 | labs/README.md provides topology diagram, IP/AS table, deploy/test/destroy guide | VERIFIED | README.md is 149 lines; contains ASCII diagram, IP/AS tables, prerequisites, deploy, verify, run-tests.sh reference, destroy, BGP summary, gRPC section |
| 4 | A single `sudo bash labs/run-tests.sh` command runs all integration assertions | VERIFIED | run-tests.sh exists, 326 lines, bash -n syntax clean, executable |
| 5 | eBGP session test: frr-1 and frr-2 BGP summary shows Established to openrouter | VERIFIED | run-tests.sh lines 118-131: vtysh "show bgp summary" greps for "Establ" on 10.0.0.2 and 10.0.0.6 |
| 6 | eBGP route exchange test: frr-1's 10.100.0.0/24 and frr-2's 10.101.0.0/24 in each peer's BGP table with correct AS_PATH | VERIFIED | run-tests.sh lines 133-147: "show bgp ipv4 unicast" checks for AS 65001/65002 at the correct peer |
| 7 | iBGP RR test: frr-3's 10.102.0.0/24 visible in frr-rr's BGP table, ORIGINATOR_ID present | VERIFIED | run-tests.sh lines 172-209: Tests 3a/3b/3c/3d/3e cover prefix exchange and attribute verification |
| 8 | Forwarding test: ping from frr-1 through openrouter to 10.101.0.0/24 succeeds | FAILED | run-tests.sh has no ping commands anywhere; TST-06 only verifies FIB presence via `ip route show` |
| 9 | gRPC test: grpcurl Get returns Loc-RIB entries for at least the four customer prefixes | VERIFIED | run-tests.sh lines 151-162, 291-307: grpcurl-guarded checks for 10.100-10.103 in Get response |
| 10 | Script exits 0 when all assertions pass, non-zero when any fail | VERIFIED | run-tests.sh lines 320-326: `if [ "$FAIL" -eq 0 ]; then exit 0; else exit 1; fi` |
| 11 | README gRPC examples match actual proto method names | FAILED | README uses non-existent `GetOperationalState` and `ApplyConfig`; proto defines `Get`, `GetConfig`, `EditConfig` in package `openrouter.v1` |
| 12 | topology.clab.yml binds openrouter.toml into the openrouter container | VERIFIED | topology.clab.yml line 10: `- ./openrouter.toml:/etc/openrouter/openrouter.toml:ro` |

**Score:** 10/12 truths verified

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `labs/topology.clab.yml` | Containerlab topology YAML with `name: openrouter-isp` | VERIFIED | Exists, 48 lines, `name: openrouter-isp` on line 1, 5 nodes, 4 links |
| `labs/openrouter.toml` | Router config with `management_addr` field | VERIFIED | Exists, 45 lines, `management_addr = "[::]:50051"` on line 2, 4 peers configured |
| `labs/README.md` | ISP lab documentation, min 60 lines | VERIFIED | Exists, 149 lines (exceeds minimum), all required sections present |
| `labs/run-tests.sh` | Single-command integration test runner, min 120 lines | VERIFIED | Exists, 326 lines (exceeds minimum), bash syntax valid |

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| labs/topology.clab.yml | labs/openrouter.toml | bind mount `openrouter.toml` into openrouter container | WIRED | Line 10: `./openrouter.toml:/etc/openrouter/openrouter.toml:ro` |
| labs/README.md | labs/run-tests.sh | references the test script by name | WIRED | Line 99: `sudo bash labs/run-tests.sh` |
| labs/run-tests.sh | docker exec frr-1 vtysh | vtysh `show bgp summary` for session assertions | WIRED | Lines 92, 118, 265: `vtysh_cmd frr-1 "show bgp summary"` |
| labs/run-tests.sh | docker exec frr-1 ping | ping -c 3 across topology for forwarding assertions | NOT WIRED | Zero ping commands in run-tests.sh; `grep -n "ping"` returns nothing |
| labs/run-tests.sh | grpcurl ManagementService/Get | gRPC Get RPC for Loc-RIB dump assertions | WIRED | Lines 152, 292: `grpcurl -plaintext localhost:50051 openrouter.v1.ManagementService/Get` |

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|----------|
| TST-04 | 09-01, 09-02 | Integration tests validate eBGP session with FRR in Containerlab | SATISFIED | run-tests.sh Section 2: eBGP session Established assertions (Tests 2a, 2b) and route exchange assertions (Tests 2c, 2d) |
| TST-05 | 09-02 | Integration tests validate iBGP + route reflector topology | SATISFIED | run-tests.sh Section 3: RR reflection assertions including ORIGINATOR_ID and CLUSTER_LIST (Tests 3a-3e) |
| TST-06 | 09-02 | Integration tests validate end-to-end packet forwarding | PARTIAL | run-tests.sh Section 4 checks FIB via `ip route show` for all 4 prefixes. No ping test present — end-to-end packet forwarding (the literal requirement text) is not verified at the dataplane level |
| TST-07 | 09-01, 09-02 | Containerlab topology simulates a small ISP (multiple ASes, eBGP + iBGP) | SATISFIED | topology.clab.yml named openrouter-isp with 2 eBGP + 2 iBGP peers; README documents the ISP scenario; run-tests.sh Section 5 smoke test |

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| labs/README.md | 93, 141 | `openrouter.ManagementService/GetOperationalState` — RPC does not exist in proto | Warning | Users following the README will get gRPC "method not found" errors; discredits documentation |
| labs/README.md | 93, 141 | Package prefix `openrouter.` instead of `openrouter.v1.` | Warning | Wrong package namespace; grpcurl calls will fail even if method name were correct |
| labs/README.md | 144-146 | `openrouter.ManagementService/ApplyConfig` — RPC does not exist in proto | Warning | Should be `openrouter.v1.ManagementService/EditConfig` |

No blockers found that would prevent the test suite from running. The README errors are documentation inaccuracies, not runtime failures.

### Human Verification Required

#### 1. Full integration test execution

**Test:** Build openrouter binary, copy to `labs/openrouter-binary`, deploy with `sudo containerlab deploy -t labs/topology.clab.yml`, then run `sudo bash labs/run-tests.sh`
**Expected:** All mandatory assertions PASS, exit code 0; the 3 grpcurl-guarded tests show SKIP if grpcurl is absent
**Why human:** Requires Containerlab and Docker; cannot be verified statically

#### 2. iBGP RR attribute propagation

**Test:** After deployment, run `sudo docker exec clab-openrouter-isp-frr-rr vtysh -c "show bgp ipv4 unicast 10.102.0.0/24"` and inspect output
**Expected:** Route entry shows both "Originator" and "Cluster" attribute lines
**Why human:** FRR's vtysh attribute display format for ORIGINATOR_ID and CLUSTER_LIST cannot be pre-verified; depends on FRR version and OpenRouter's wire encoding

### Gaps Summary

Two gaps block full goal achievement:

**Gap 1 — Missing ping forwarding test (TST-06 partial coverage):**
The plan's must-have truth #5 explicitly required "ping from frr-1 through openrouter to 10.101.0.0/24 succeeds" as a forwarding proof. The key link entry in 09-02-PLAN.md even specified the exact pattern `ping.*10.101`. run-tests.sh implements TST-06 as FIB presence checks only (`ip route show`). While FIB population is a necessary condition for forwarding, it does not prove the data plane actually forwards packets. TST-06's requirement text says "validate end-to-end packet forwarding" — FIB checks alone do not satisfy this. The fix is straightforward: add a `docker exec clab-openrouter-isp-frr-1 ping -c 3 -W 2 10.101.0.1` assertion (using frr-2's loopback or a configured address in 10.101.0.0/24).

**Gap 2 — README gRPC examples reference non-existent RPCs:**
proto/openrouter.proto defines three RPCs in package `openrouter.v1`: `GetConfig`, `EditConfig`, `Get`. The README's gRPC section (lines 93, 141-146) shows `GetOperationalState` and `ApplyConfig`, both of which do not exist. The package prefix is also wrong (`openrouter.` vs `openrouter.v1.`). run-tests.sh correctly uses the real method names. This is a documentation-only gap that does not affect the test suite's correctness but would confuse users following the README to manually inspect the router.

These two gaps are independent — fixing either one does not require changes to the other.

---
_Verified: 2026-03-19_
_Verifier: Claude (gsd-verifier)_
