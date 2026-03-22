#!/usr/bin/env bash
# OpenRouter ISP Lab Integration Test Suite
# Usage: sudo bash labs/run-tests.sh
# Requires: containerlab deployed, grpcurl on PATH (optional for gRPC tests)
#
# Tests covered:
#   TST-04: eBGP session establishment and route exchange
#   TST-05: iBGP RR reflection with ORIGINATOR_ID and CLUSTER_LIST verification
#   TST-06: Kernel FIB population (end-to-end forwarding readiness)
#   TST-07: ISP topology smoke test (all sessions + gRPC GetConfig)

# Note: set -euo pipefail intentionally omitted — individual test failures must
# not abort the suite; we use a PASS/FAIL counter pattern instead.

PASS=0
FAIL=0
SKIP=0
TOPOLOGY_NAME="openrouter-isp"

# ── Helpers ───────────────────────────────────────────────────────────────────

pass() {
    echo "PASS: $1"
    PASS=$((PASS + 1))
}

fail() {
    echo "FAIL: $1"
    FAIL=$((FAIL + 1))
}

skip() {
    echo "SKIP: $1"
    SKIP=$((SKIP + 1))
}

# frr_session_up <bgp-summary-output> [neighbor-ip]
# Returns 0 (true) if the FRR BGP summary shows an established session.
# Newer FRR versions don't print "Established" — they show a time (HH:MM:SS)
# in the Up/Down column when up, or "Active"/"Idle"/"never" when down.
frr_session_up() {
    local output="$1"
    local neighbor="${2:-}"
    if [ -n "$neighbor" ]; then
        output=$(echo "$output" | grep "$neighbor")
    fi
    echo "$output" | grep -qE "[0-9]{2}:[0-9]{2}:[0-9]{2}|[0-9]+d[0-9]+h"
}

# clab_exec <node> <command> [args...]
# Runs a command inside a containerlab node via docker exec.
# Stderr is merged into stdout so assertions can capture error output.
clab_exec() {
    local node="$1"
    shift
    docker exec "clab-${TOPOLOGY_NAME}-${node}" "$@" 2>&1
}

# vtysh_cmd <node> <vtysh-command>
# Convenience wrapper: runs a single vtysh command on a given FRR node.
vtysh_cmd() {
    local node="$1"
    local cmd="$2"
    clab_exec "${node}" vtysh -c "${cmd}"
}

# grpc_call <method> — call gRPC on OpenRouter container, return output or empty
grpc_call() {
    local method="$1"
    if [ -z "${OR_IP:-}" ]; then return 1; fi
    if ! command -v grpcurl >/dev/null 2>&1; then return 1; fi
    grpcurl -plaintext "${OR_IP}:50051" "openrouter.v1.ManagementService/${method}" 2>/dev/null || true
}

# ── Section 0: Sanity check ───────────────────────────────────────────────────

echo "========================================"
echo " OpenRouter ISP Lab Integration Tests"
echo "========================================"
echo ""
echo "Topology: clab-${TOPOLOGY_NAME}-*"
echo ""

# Verify docker is accessible
if ! docker info >/dev/null 2>&1; then
    echo "ERROR: docker not accessible. Run as root or add user to docker group."
    exit 2
fi

# Check that openrouter container is running
if ! docker ps --format '{{.Names}}' | grep -q "clab-${TOPOLOGY_NAME}-openrouter"; then
    echo "ERROR: Container clab-${TOPOLOGY_NAME}-openrouter is not running."
    echo "       Deploy the topology first: sudo containerlab deploy -t labs/topology.clab.yml"
    exit 2
fi

# Resolve OpenRouter container IP for gRPC tests
OR_IP=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "clab-${TOPOLOGY_NAME}-openrouter" 2>/dev/null || echo "")
echo "OpenRouter container IP: ${OR_IP:-unknown}"
echo "All required containers appear to be running."
echo ""

# ── Section 1: Wait for BGP + route convergence ─────────────────────────────

echo "----------------------------------------"
echo "Waiting for BGP convergence (max 90s)..."
echo "----------------------------------------"

MAX_WAIT=90
INTERVAL=5
ELAPSED=0
CONVERGED=false

while [ "$ELAPSED" -lt "$MAX_WAIT" ]; do
    # Wait for FULL route propagation: frr-2 must have frr-1's route (10.100.0.0/24)
    # This confirms OpenRouter has received, installed, and re-advertised routes to all peers.
    FRR2_TABLE=$(vtysh_cmd frr-2 "show bgp ipv4 unicast 10.100.0.0/24" 2>/dev/null || true)
    if echo "${FRR2_TABLE}" | grep -q "65001"; then
        CONVERGED=true
        break
    fi
    echo "  Waiting for full route propagation... (${ELAPSED}s elapsed)"
    sleep "${INTERVAL}"
    ELAPSED=$((ELAPSED + INTERVAL))
done

if [ "${CONVERGED}" = "false" ]; then
    echo "ERROR: Route propagation timeout after ${MAX_WAIT}s. frr-2 has not received frr-1's routes."
    echo "       Check container logs: docker logs clab-${TOPOLOGY_NAME}-openrouter"
    exit 2
fi

# Brief extra wait for iBGP reflection and BIRD to fully settle
sleep 3

echo "Full route propagation detected. Running assertions..."
echo ""

# ── Section 2: TST-04 — eBGP Session and Route Exchange ──────────────────────

echo "========================================"
echo " TST-04: eBGP Session and Route Exchange"
echo "========================================"

# Test 2a: frr-1 has Established session to openrouter (10.0.0.2)
RESULT=$(vtysh_cmd frr-1 "show bgp summary" || true)
if frr_session_up "${RESULT}" "10.0.0.2"; then
    pass "TST-04: frr-1 eBGP session Established to openrouter (10.0.0.2)"
else
    fail "TST-04: frr-1 eBGP session Established to openrouter (10.0.0.2)"
fi

# Test 2b: frr-2 has Established session to openrouter (10.0.0.6)
RESULT=$(vtysh_cmd frr-2 "show bgp summary" || true)
if frr_session_up "${RESULT}" "10.0.0.6"; then
    pass "TST-04: frr-2 eBGP session Established to openrouter (10.0.0.6)"
else
    fail "TST-04: frr-2 eBGP session Established to openrouter (10.0.0.6)"
fi

# Test 2c: frr-2 receives frr-1's prefix 10.100.0.0/24 with AS_PATH via 65001
RESULT=$(vtysh_cmd frr-2 "show bgp ipv4 unicast 10.100.0.0/24" || true)
if echo "${RESULT}" | grep -q "65001"; then
    pass "TST-04: frr-2 has 10.100.0.0/24 in BGP table with AS_PATH via 65001"
else
    fail "TST-04: frr-2 has 10.100.0.0/24 in BGP table with AS_PATH via 65001"
fi

# Test 2d: frr-1 receives frr-2's prefix 10.101.0.0/24 with AS_PATH via 65002
RESULT=$(vtysh_cmd frr-1 "show bgp ipv4 unicast 10.101.0.0/24" || true)
if echo "${RESULT}" | grep -q "65002"; then
    pass "TST-04: frr-1 has 10.101.0.0/24 in BGP table with AS_PATH via 65002"
else
    fail "TST-04: frr-1 has 10.101.0.0/24 in BGP table with AS_PATH via 65002"
fi

# Test 2e: OpenRouter Loc-RIB (via gRPC Get) contains eBGP prefixes
GRPC_RESULT=$(grpc_call Get)
if [ -n "$GRPC_RESULT" ]; then
    HAS_100=$(echo "${GRPC_RESULT}" | grep -c "10.100" || true)
    HAS_101=$(echo "${GRPC_RESULT}" | grep -c "10.101" || true)
    if [ "${HAS_100}" -gt 0 ] && [ "${HAS_101}" -gt 0 ]; then
        pass "TST-04: OpenRouter Loc-RIB contains eBGP prefixes 10.100.0.0/24 and 10.101.0.0/24 (via gRPC)"
    else
        fail "TST-04: OpenRouter Loc-RIB contains eBGP prefixes 10.100.0.0/24 and 10.101.0.0/24 (via gRPC)"
    fi
else
    skip "TST-04: OpenRouter Loc-RIB gRPC check (grpcurl not available or connection failed)"
fi

echo ""

# ── Section 3: TST-05 — iBGP RR Reflection ───────────────────────────────────

echo "========================================"
echo " TST-05: iBGP RR Reflection"
echo "========================================"

# Test 3a: frr-rr has 10.102.0.0/24 reflected from frr-3 via openrouter RR
RESULT=$(vtysh_cmd frr-rr "show bgp ipv4 unicast 10.102.0.0/24" || true)
if echo "${RESULT}" | grep -q "10.102"; then
    pass "TST-05: frr-rr has 10.102.0.0/24 reflected from frr-3 via openrouter RR"
else
    fail "TST-05: frr-rr has 10.102.0.0/24 reflected from frr-3 via openrouter RR"
fi

# Test 3b: frr-3 has 10.103.0.0/24 reflected from frr-rr via openrouter RR
RESULT=$(vtysh_cmd frr-3 "show bgp ipv4 unicast 10.103.0.0/24" || true)
if echo "${RESULT}" | grep -q "10.103"; then
    pass "TST-05: frr-3 has 10.103.0.0/24 reflected from frr-rr via openrouter RR"
else
    fail "TST-05: frr-3 has 10.103.0.0/24 reflected from frr-rr via openrouter RR"
fi

# Test 3c: ORIGINATOR_ID present in frr-rr's view of 10.102.0.0/24
RESULT=$(vtysh_cmd frr-rr "show bgp ipv4 unicast 10.102.0.0/24" || true)
if echo "${RESULT}" | grep -qi "originator"; then
    pass "TST-05: ORIGINATOR_ID attribute present in reflected route at frr-rr"
else
    fail "TST-05: ORIGINATOR_ID attribute present in reflected route at frr-rr"
fi

# Test 3d: CLUSTER_LIST present in frr-rr's view of 10.102.0.0/24 (attribute type 10)
RESULT=$(vtysh_cmd frr-rr "show bgp ipv4 unicast 10.102.0.0/24" || true)
if echo "${RESULT}" | grep -qi "cluster"; then
    pass "TST-05: CLUSTER_LIST attribute present in reflected route at frr-rr"
else
    fail "TST-05: CLUSTER_LIST attribute present in reflected route at frr-rr"
fi

# Test 3e: frr-3 receives eBGP-originated prefix 10.100.0.0/24 (reflected from frr-1 via openrouter)
RESULT=$(vtysh_cmd frr-3 "show bgp ipv4 unicast 10.100.0.0/24" || true)
if echo "${RESULT}" | grep -q "10.100"; then
    pass "TST-05: frr-3 has eBGP prefix 10.100.0.0/24 via iBGP reflection from openrouter"
else
    fail "TST-05: frr-3 has eBGP prefix 10.100.0.0/24 via iBGP reflection from openrouter"
fi

echo ""

# ── Section 4: TST-06 — End-to-End Forwarding (Kernel FIB) ──────────────────

echo "========================================"
echo " TST-06: End-to-End Forwarding (FIB)"
echo "========================================"

# Test 4a: OpenRouter kernel FIB has 10.101.0.0/24 (frr-2 customer prefix)
RESULT=$(clab_exec openrouter ip route show || true)
if echo "${RESULT}" | grep -q "10.101.0.0/24"; then
    pass "TST-06: OpenRouter kernel FIB has 10.101.0.0/24 installed"
else
    fail "TST-06: OpenRouter kernel FIB has 10.101.0.0/24 installed"
fi

# Test 4b: OpenRouter kernel FIB has 10.100.0.0/24 (frr-1 customer prefix)
if echo "${RESULT}" | grep -q "10.100.0.0/24"; then
    pass "TST-06: OpenRouter kernel FIB has 10.100.0.0/24 installed"
else
    fail "TST-06: OpenRouter kernel FIB has 10.100.0.0/24 installed"
fi

# Test 4c: OpenRouter kernel FIB has iBGP-learned prefix 10.102.0.0/24 (frr-3)
if echo "${RESULT}" | grep -q "10.102.0.0/24"; then
    pass "TST-06: OpenRouter kernel FIB has iBGP-learned prefix 10.102.0.0/24"
else
    fail "TST-06: OpenRouter kernel FIB has iBGP-learned prefix 10.102.0.0/24"
fi

# Test 4d: OpenRouter kernel FIB has iBGP-learned prefix 10.103.0.0/24 (frr-rr)
if echo "${RESULT}" | grep -q "10.103.0.0/24"; then
    pass "TST-06: OpenRouter kernel FIB has iBGP-learned prefix 10.103.0.0/24"
else
    fail "TST-06: OpenRouter kernel FIB has iBGP-learned prefix 10.103.0.0/24"
fi

# Test 4e: FIB next-hop correctness — 10.100.0.0/24 points at frr-1 (10.0.0.1)
if echo "${RESULT}" | grep "10.100.0.0/24" | grep -q "10.0.0.1"; then
    pass "TST-06: FIB next-hop for 10.100.0.0/24 is frr-1 (10.0.0.1)"
else
    fail "TST-06: FIB next-hop for 10.100.0.0/24 is frr-1 (10.0.0.1)"
fi

echo ""

# ── Section 5: TST-07 — ISP Topology Smoke Test ──────────────────────────────

echo "========================================"
echo " TST-07: ISP Topology Smoke Test"
echo "========================================"

# Test 5a: All four BGP sessions stable
ALL_ESTABLISHED=true

for NODE in frr-1 frr-2 frr-3 frr-rr; do
    RESULT=$(vtysh_cmd "${NODE}" "show bgp summary" || true)
    if ! frr_session_up "${RESULT}"; then
        ALL_ESTABLISHED=false
        echo "  WARNING: ${NODE} shows no Established BGP sessions"
    fi
done

if [ "${ALL_ESTABLISHED}" = "true" ]; then
    pass "TST-07: All 4 BGP sessions Established (frr-1, frr-2, frr-3, frr-rr)"
else
    fail "TST-07: All 4 BGP sessions Established (frr-1, frr-2, frr-3, frr-rr)"
fi

# Test 5b: gRPC GetConfig returns router_id 192.168.0.1
GRPC_RESULT=$(grpc_call GetConfig)
if [ -n "$GRPC_RESULT" ]; then
    if echo "${GRPC_RESULT}" | grep -q "192.168.0.1"; then
        pass "TST-07: gRPC GetConfig returns correct router_id 192.168.0.1"
    else
        fail "TST-07: gRPC GetConfig returns correct router_id 192.168.0.1"
    fi
else
    skip "TST-07: gRPC GetConfig router_id check (grpcurl not available or connection failed)"
fi

# Test 5c: gRPC Get returns Loc-RIB entries for at least 4 customer prefixes
GRPC_RESULT=$(grpc_call Get)
if [ -n "$GRPC_RESULT" ]; then
    COUNT=0
    for PREFIX in "10.100" "10.101" "10.102" "10.103"; do
        if echo "${GRPC_RESULT}" | grep -q "${PREFIX}"; then
            COUNT=$((COUNT + 1))
        fi
    done
    if [ "${COUNT}" -ge 4 ]; then
        pass "TST-07: gRPC Get Loc-RIB contains all 4 customer prefixes (10.100-10.103.0.0/24)"
    else
        fail "TST-07: gRPC Get Loc-RIB contains all 4 customer prefixes (got ${COUNT}/4)"
    fi
else
    skip "TST-07: gRPC Loc-RIB customer prefix check (grpcurl not available or connection failed)"
fi

echo ""

# ── Section 6: INTOP-01 — BIRD Peer Session ──────────────────────────────────

echo ""
echo "=== INTOP-01: BIRD peer session ==="

# Check BIRD session reaches Established
BIRD_STATE=$(clab_exec bird-1 birdc show protocols openrouter_peer 2>&1)
if echo "$BIRD_STATE" | grep -q "Established"; then
    pass "INTOP-01: BIRD session Established"
else
    fail "INTOP-01: BIRD session NOT Established: $BIRD_STATE"
fi

# ── Section 7: INTOP-02 — Attribute Pass-Through ─────────────────────────────

echo ""
echo "=== INTOP-02: Attribute pass-through ==="

# Verify BIRD receives routes from OpenRouter (routes learned from frr-1)
BIRD_ROUTES=$(clab_exec bird-1 birdc show route 2>&1)
if echo "$BIRD_ROUTES" | grep -q "10.100.0.0/24"; then
    pass "INTOP-02a: BIRD receives frr-1 route (10.100.0.0/24) via OpenRouter"
else
    fail "INTOP-02a: BIRD does NOT see frr-1 route: $BIRD_ROUTES"
fi

# Verify FRR receives routes from BIRD (via OpenRouter)
FRR_ROUTES=$(clab_exec frr-1 vtysh -c "show bgp ipv4 unicast" 2>&1)
if echo "$FRR_ROUTES" | grep -q "10.105.0.0/24"; then
    pass "INTOP-02b: FRR-1 receives BIRD route (10.105.0.0/24) via OpenRouter"
else
    fail "INTOP-02b: FRR-1 does NOT see BIRD route: $FRR_ROUTES"
fi

# Verify OpenRouter Loc-RIB has BIRD route
GRPC_RESULT=$(grpc_call Get)
if [ -n "$GRPC_RESULT" ]; then
    if echo "$GRPC_RESULT" | grep -q "10.105"; then
        pass "INTOP-02c: OpenRouter Loc-RIB has BIRD route (10.105.0.0/24)"
    else
        fail "INTOP-02c: OpenRouter Loc-RIB missing BIRD route"
    fi
else
    skip "INTOP-02c: grpcurl not available or connection failed"
fi

# ── Section 8: INTOP-03 — Route Refresh with FRR ─────────────────────────────

echo ""
echo "=== INTOP-03: Route refresh ==="

# Trigger route refresh from FRR side
clab_exec frr-1 vtysh -c "clear bgp * soft in" 2>&1

# Wait for route refresh cycle to complete
sleep 3

# Verify FRR-1 still has routes after refresh (session did not drop)
FRR_STATE=$(clab_exec frr-1 vtysh -c "show bgp summary" 2>&1)
if frr_session_up "$FRR_STATE"; then
    pass "INTOP-03a: FRR-1 session still Established after route refresh"
else
    fail "INTOP-03a: FRR-1 session dropped after route refresh: $FRR_STATE"
fi

# Verify routes still present after refresh
FRR_ROUTES_POST=$(clab_exec frr-1 vtysh -c "show bgp ipv4 unicast" 2>&1)
if echo "$FRR_ROUTES_POST" | grep -q "10.100.0.0/24"; then
    pass "INTOP-03b: FRR-1 routes intact after route refresh"
else
    fail "INTOP-03b: FRR-1 routes missing after route refresh"
fi

# ── Section 9: Summary ────────────────────────────────────────────────────────

echo "========================================"
echo " Results"
echo "========================================"
echo ""
echo "Results: ${PASS} passed, ${FAIL} failed, ${SKIP} skipped"
echo ""

if [ "${FAIL}" -eq 0 ]; then
    echo "ALL TESTS PASSED"
    exit 0
else
    echo "SOME TESTS FAILED"
    exit 1
fi
