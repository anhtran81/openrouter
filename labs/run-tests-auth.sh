#!/usr/bin/env bash
# OpenRouter TCP-MD5 Authentication Integration Tests
# Usage: sudo bash labs/run-tests-auth.sh
# Requires: containerlab deployed with topology-auth.clab.yml

PASS=0
FAIL=0
SKIP=0
TOPOLOGY_NAME="openrouter-auth"

pass() { echo "PASS: $1"; PASS=$((PASS + 1)); }
fail() { echo "FAIL: $1"; FAIL=$((FAIL + 1)); }
skip() { echo "SKIP: $1"; SKIP=$((SKIP + 1)); }

# Newer FRR shows time (HH:MM:SS) instead of "Established" in summary
frr_session_up() {
    local output="$1"; local neighbor="${2:-}"
    if [ -n "$neighbor" ]; then output=$(echo "$output" | grep "$neighbor"); fi
    echo "$output" | grep -qE "[0-9]{2}:[0-9]{2}:[0-9]{2}|[0-9]+d[0-9]+h"
}

clab_exec() {
    local node="$1"; shift
    docker exec "clab-${TOPOLOGY_NAME}-${node}" "$@" 2>&1
}
vtysh_cmd() {
    local node="$1"; local cmd="$2"
    clab_exec "${node}" vtysh -c "${cmd}"
}

echo "========================================"
echo " OpenRouter TCP-MD5 Auth Integration Tests"
echo "========================================"

# Sanity check
if ! docker info >/dev/null 2>&1; then
    echo "ERROR: docker not accessible."; exit 2
fi
if ! docker ps --format '{{.Names}}' | grep -q "clab-${TOPOLOGY_NAME}-openrouter"; then
    echo "ERROR: Container not running. Deploy: sudo containerlab deploy -t labs/topology-auth.clab.yml"; exit 2
fi

# Wait for full route propagation: frr-noauth must have frr-auth's route (10.200.0.0/24)
echo "Waiting for BGP convergence + route propagation (max 90s)..."
MAX_WAIT=90; INTERVAL=5; ELAPSED=0; CONVERGED=false
while [ "$ELAPSED" -lt "$MAX_WAIT" ]; do
    RESULT=$(vtysh_cmd frr-noauth "show bgp ipv4 unicast 10.200.0.0/24" 2>/dev/null || true)
    if echo "${RESULT}" | grep -q "10.200"; then
        CONVERGED=true; break
    fi
    echo "  Waiting... (${ELAPSED}s elapsed)"
    sleep "${INTERVAL}"; ELAPSED=$((ELAPSED + INTERVAL))
done
if [ "${CONVERGED}" = "false" ]; then
    echo "ERROR: Route propagation timeout."; exit 2
fi
sleep 3
echo "Route propagation detected."
echo ""

# AUTH-04a: FRR authenticated session
echo "=== AUTH-04a: FRR authenticated session ==="
RESULT=$(vtysh_cmd frr-auth "show bgp summary" || true)
if frr_session_up "${RESULT}" "10.0.1.2"; then
    pass "AUTH-04a: FRR-auth session Established with TCP-MD5"
else
    fail "AUTH-04a: FRR-auth session NOT Established"
fi

# AUTH-04b: BIRD authenticated session
echo "=== AUTH-04b: BIRD authenticated session ==="
BIRD_STATE=$(clab_exec bird-auth birdc show protocols openrouter_auth 2>&1)
if echo "$BIRD_STATE" | grep -q "Established"; then
    pass "AUTH-04b: BIRD-auth session Established with TCP-MD5"
else
    fail "AUTH-04b: BIRD-auth session NOT Established: $BIRD_STATE"
fi

# AUTH-04c: Route exchange over auth sessions
echo "=== AUTH-04c: Route exchange over auth sessions ==="
BIRD_ROUTES=$(clab_exec bird-auth birdc show route 2>&1)
if echo "$BIRD_ROUTES" | grep -q "10.200.0.0/24"; then
    pass "AUTH-04c: BIRD-auth receives FRR-auth route 10.200.0.0/24 via OpenRouter"
else
    fail "AUTH-04c: BIRD-auth missing FRR-auth route 10.200.0.0/24"
fi

# AUTH-04d: Mixed auth -- unauthenticated peer
echo "=== AUTH-04d: Mixed auth -- unauthenticated peer ==="
RESULT=$(vtysh_cmd frr-noauth "show bgp summary" || true)
if frr_session_up "${RESULT}" "10.0.1.10"; then
    pass "AUTH-04d: FRR-noauth session Established (plain TCP, no password)"
else
    fail "AUTH-04d: FRR-noauth session NOT Established"
fi

# AUTH-04e: Cross-auth route visibility
echo "=== AUTH-04e: Cross-auth route visibility ==="
RESULT=$(vtysh_cmd frr-noauth "show bgp ipv4 unicast 10.200.0.0/24" || true)
if echo "${RESULT}" | grep -q "10.200"; then
    pass "AUTH-04e: FRR-noauth sees authenticated peer's route 10.200.0.0/24"
else
    fail "AUTH-04e: FRR-noauth missing authenticated peer's route 10.200.0.0/24"
fi

# AUTH-04f: Mismatched password -- negative test
echo "=== AUTH-04f: Mismatched password causes TCP handshake failure ==="
# frr-badauth has password "wrongpassword" but OpenRouter expects "secretpassword"
# The session must NOT reach Established state. Wait a bit to ensure it had time to try.
sleep 10
RESULT=$(vtysh_cmd frr-badauth "show bgp summary" || true)
if frr_session_up "${RESULT}" "10.0.1.14"; then
    fail "AUTH-04f: frr-badauth session INCORRECTLY Established (password mismatch should prevent this)"
else
    # Session is in Active/Connect/Idle -- TCP handshake failed as expected
    pass "AUTH-04f: frr-badauth session NOT Established (mismatched password correctly rejected)"
fi

# Summary
echo ""
echo "========================================"
echo " Results"
echo "========================================"
echo "Results: ${PASS} passed, ${FAIL} failed, ${SKIP} skipped"
echo ""
if [ "${FAIL}" -eq 0 ]; then
    echo "ALL AUTH TESTS PASSED"; exit 0
else
    echo "SOME AUTH TESTS FAILED"; exit 1
fi
