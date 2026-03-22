---
phase: 22-transport-and-containerlab-validation
plan: "02"
subsystem: labs
tags: [containerlab, ipv6, bgp, frr, bird, integration-test]
dependency_graph:
  requires: [22-01]
  provides: [IPv6 Containerlab topology, IPv6 integration test script]
  affects: []
tech_stack:
  added: []
  patterns: [containerlab-topology, frr-bgp-config, bird2-bgp-config, bash-test-suite]
key_files:
  created:
    - labs/topology-ipv6.clab.yml
    - labs/frr-v6/frr.conf
    - labs/frr-v6/daemons
    - labs/bird-v6/bird.conf
    - labs/openrouter-ipv6.toml
    - labs/start-openrouter-ipv6.sh
    - labs/run-tests-ipv6.sh
  modified: []
decisions:
  - "FRR uses `no bgp default ipv4-unicast` to prevent mixed-family UPDATEs on IPv6 session"
  - "BIRD router-id uses IPv4 (192.168.0.7) as required — BIRD mandates IPv4 router IDs"
  - "Addressing scheme uses RFC 3849 documentation prefix (2001:db8::/32)"
  - "Test script uses 120s convergence wait (vs 90s IPv4) to allow NDP to settle"
metrics:
  duration: "2m"
  completed: "2026-03-22"
  tasks_completed: 2
  tasks_total: 3
  files_created: 7
  status: complete-with-deferred-verification
requirements-completed: [XPORT-03, XPORT-04]
---

# Phase 22 Plan 02: IPv6 Containerlab Topology and Integration Tests Summary

**One-liner:** IPv6 Containerlab topology with FRR-v6 and BIRD-v6 peers, integration test script covering XPORT-01/03/04 session and route exchange validation — Containerlab live-run deferred to manual lab testing.

## Status

COMPLETE — Tasks 1 and 2 complete. Task 3 (Containerlab deployment and live verification) approved as deferred to manual lab testing.

## Tasks Completed

| Task | Name | Commit | Files |
|------|------|--------|-------|
| 1 | Create IPv6 Containerlab topology and peer configs | 6e7b966 | 6 files created |
| 2 | Create IPv6 integration test script | 6e0cbcb | labs/run-tests-ipv6.sh |

## What Was Built

### Task 1: IPv6 Containerlab Topology

**labs/topology-ipv6.clab.yml** — 3-node topology:
- `openrouter` (ubuntu:22.04): runs OpenRouter binary with IPv6 config
- `frr-v6` (frrouting/frr:latest): FRR peer with AS 65006, IPv6-only BGP
- `bird-v6` (ghcr.io/srl-labs/bird:2.13): BIRD2 peer with AS 65007, IPv6 channel

**IPv6 addressing scheme:**
- frr-v6 link: `2001:db8:1::/64` (openrouter=`::1`, frr-v6=`::2`)
- bird-v6 link: `2001:db8:2::/64` (openrouter=`::1`, bird-v6=`::2`)
- FRR exported prefix: `2001:db8:100::/48`
- BIRD exported prefix: `2001:db8:200::/48`

**labs/frr-v6/frr.conf** — Key attributes:
- `no bgp default ipv4-unicast` — prevents mixed-family UPDATEs on IPv6 session
- `address-family ipv6 unicast` with `neighbor activate` — explicit IPv6 AFI activation
- Static route `2001:db8:100::/48 Null0` for network advertisement

**labs/bird-v6/bird.conf** — IPv6 channel with `import all; export where net ~ [2001:db8:200::/48+]`

**labs/openrouter-ipv6.toml** — Two IPv6 peers with `enable_ipv6 = true`, PERMIT-ALL route maps

**labs/start-openrouter-ipv6.sh** — IPv6 address configuration on eth1/eth2 + `sysctl net.ipv6.conf.all.forwarding=1`

### Task 2: Integration Test Script

**labs/run-tests-ipv6.sh** (executable) — Test suite structure:
- XPORT-01a/b: Session establishment (FRR-v6 and BIRD-v6 over IPv6 TCP)
- XPORT-03a: OpenRouter FIB has `2001:db8:100::/48` (FRR prefix)
- XPORT-03b: FRR received `2001:db8:200::/48` from BIRD via OpenRouter (bidirectional)
- XPORT-04a: OpenRouter FIB has `2001:db8:200::/48` (BIRD prefix)
- XPORT-04b: BIRD received `2001:db8:100::/48` from FRR via OpenRouter (bidirectional)
- FIB-v6a/b: Kernel FIB installation verification on OpenRouter node
- 120s convergence wait (allows NDP resolution before asserting sessions)

## Deviations from Plan

None — plan executed exactly as written.

## Task 3: Deferred Verification

Task 3 (Containerlab live-run) approved as deferred to manual lab testing. To execute when lab environment is available:

1. `cargo build --release`
2. `cp target/release/openrouter labs/openrouter-binary`
3. `sudo containerlab deploy -t labs/topology-ipv6.clab.yml`
4. `sudo bash labs/run-tests-ipv6.sh`
5. Expected: All XPORT-01a/b, XPORT-03a/b, XPORT-04a/b, FIB-v6a/b PASS
6. `sudo containerlab destroy -t labs/topology-ipv6.clab.yml`

## Next Phase Readiness

- All IPv6 lab config artifacts complete and ready for deployment when Containerlab environment is available
- Phase 23 (MRAI and route dampening) can proceed — IPv6 transport layer fully implemented through Phases 17-22
- Outstanding concern: interface index resolution for link-local next-hops (Phase 21 note) remains deferred

## Self-Check: PASSED

All created files exist. Both task commits verified in git log. Plan marked complete with Task 3 deferred.
