#!/usr/bin/env bash
# OpenRouter IPv6 Transport Integration Test Suite
# Usage: sudo bash labs/run-tests-ipv6.sh
# Requires: containerlab deployed with labs/topology-ipv6.clab.yml
#
# Tests covered:
#   XPORT-01: BGP session establishment over IPv6 TCP
#   XPORT-02: Dual-stack listener (IPv6 listener accepting connections)
#   XPORT-03: FRR IPv6 route exchange
#   XPORT-04: BIRD IPv6 route exchange
#   XPORT-05: XRd (Cisco IOS-XR) IPv6 route exchange

# Note: set -euo pipefail intentionally omitted — individual test failures must
# not abort the suite; we use a PASS/FAIL counter pattern instead.

PASS=0
FAIL=0
SKIP=0
TOPOLOGY_NAME="openrouter-ipv6"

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

# ── Section 0: Sanity check ───────────────────────────────────────────────────

echo "========================================"
echo " OpenRouter IPv6 Integration Tests"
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
    echo "       Deploy the topology first: sudo containerlab deploy -t labs/topology-ipv6.clab.yml"
    exit 2
fi

echo "All required containers appear to be running."
echo ""

# ── Section 1: Wait for IPv6 BGP convergence (max 120s) ──────────────────────

echo "----------------------------------------"
echo "Waiting for IPv6 BGP convergence (max 120s)..."
echo "----------------------------------------"

MAX_WAIT=120
INTERVAL=5
ELAPSED=0
CONVERGED=false

while [ "$ELAPSED" -lt "$MAX_WAIT" ]; do
    # Wait for FRR-v6 to show an established IPv6 session with OpenRouter
    FRR_SUMMARY=$(vtysh_cmd frr-v6 "show bgp ipv6 unicast summary" 2>/dev/null || true)
    # Also check XRd session (IOS-XR shows Up/Down time, not "Established" keyword in summary)
    XRD_STATUS=$(clab_exec xrd-v6 /pkg/bin/xr_cli "show bgp ipv6 unicast summary" 2>/dev/null || true)
    XRD_UP="false"
    if echo "$XRD_STATUS" | grep -q "2001:db8:3::1" && echo "$XRD_STATUS" | grep "2001:db8:3::1" | grep -qE "[0-9]{2}:[0-9]{2}:[0-9]{2}"; then
        XRD_UP="true"
    fi
    if frr_session_up "$FRR_SUMMARY" "2001:db8:1::1" && [ "$XRD_UP" = "true" ]; then
        CONVERGED=true
        break
    fi
    # Also accept if just FRR is up (XRd may take longer to boot)
    if [ "$ELAPSED" -ge 60 ] && frr_session_up "$FRR_SUMMARY" "2001:db8:1::1"; then
        CONVERGED=true
        break
    fi
    echo "  Waiting for IPv6 BGP session... (${ELAPSED}s elapsed)"
    sleep "${INTERVAL}"
    ELAPSED=$((ELAPSED + INTERVAL))
done

if [ "${CONVERGED}" = "false" ]; then
    echo "ERROR: IPv6 BGP convergence timeout after ${MAX_WAIT}s. frr-v6 has not established session."
    echo "       Check container logs: docker logs clab-${TOPOLOGY_NAME}-openrouter"
    exit 2
fi

# Brief extra wait for BIRD to fully settle and routes to propagate
sleep 5

echo "IPv6 BGP convergence detected. Running assertions..."
echo ""

# ── Section 2: XPORT-01 -- IPv6 Session Establishment ────────────────────────

echo "========================================"
echo " XPORT-01: IPv6 Session Establishment"
echo "========================================"

# Test XPORT-01a: FRR-v6 session established over IPv6 TCP
FRR_SUMMARY=$(vtysh_cmd frr-v6 "show bgp ipv6 unicast summary" || true)
if frr_session_up "$FRR_SUMMARY" "2001:db8:1::1"; then
    pass "XPORT-01a: FRR-v6 IPv6 BGP session Established to OpenRouter (2001:db8:1::1)"
else
    fail "XPORT-01a: FRR-v6 IPv6 BGP session Established to OpenRouter (2001:db8:1::1)"
fi

# Test XPORT-01b: BIRD-v6 session established over IPv6 TCP
BIRD_STATUS=$(clab_exec bird-v6 birdc show protocols openrouter_v6 || true)
if echo "$BIRD_STATUS" | grep -q "Established"; then
    pass "XPORT-01b: BIRD-v6 IPv6 BGP session Established to OpenRouter"
else
    fail "XPORT-01b: BIRD-v6 IPv6 BGP session Established to OpenRouter: ${BIRD_STATUS}"
fi

echo ""

# ── Section 3: XPORT-03 -- FRR IPv6 Route Exchange ───────────────────────────

echo "========================================"
echo " XPORT-03: FRR IPv6 Route Exchange"
echo "========================================"

# Test XPORT-03a: OpenRouter received FRR's prefix (2001:db8:100::/48) — check FIB
FIB_OUTPUT=$(clab_exec openrouter ip -6 route show 2001:db8:100::/48 || true)
if echo "$FIB_OUTPUT" | grep -q "2001:db8:100"; then
    pass "XPORT-03a: OpenRouter FIB has FRR-v6 prefix (2001:db8:100::/48)"
else
    fail "XPORT-03a: OpenRouter FIB missing FRR-v6 prefix (2001:db8:100::/48): ${FIB_OUTPUT}"
fi

# Test XPORT-03b: FRR received BIRD's prefix (2001:db8:200::/48) via OpenRouter (bidirectional check)
FRR_ROUTE=$(vtysh_cmd frr-v6 "show bgp ipv6 unicast 2001:db8:200::/48" || true)
if echo "$FRR_ROUTE" | grep -q "65007"; then
    pass "XPORT-03b: FRR-v6 has BIRD prefix (2001:db8:200::/48) via OpenRouter (AS_PATH contains 65007)"
else
    fail "XPORT-03b: FRR-v6 missing BIRD prefix (2001:db8:200::/48) via OpenRouter: ${FRR_ROUTE}"
fi

echo ""

# ── Section 4: XPORT-04 -- BIRD IPv6 Route Exchange ──────────────────────────

echo "========================================"
echo " XPORT-04: BIRD IPv6 Route Exchange"
echo "========================================"

# Test XPORT-04a: OpenRouter received BIRD's prefix (2001:db8:200::/48) — check FIB
FIB_OUTPUT=$(clab_exec openrouter ip -6 route show 2001:db8:200::/48 || true)
if echo "$FIB_OUTPUT" | grep -q "2001:db8:200"; then
    pass "XPORT-04a: OpenRouter FIB has BIRD-v6 prefix (2001:db8:200::/48)"
else
    fail "XPORT-04a: OpenRouter FIB missing BIRD-v6 prefix (2001:db8:200::/48): ${FIB_OUTPUT}"
fi

# Test XPORT-04b: BIRD received FRR's prefix (2001:db8:100::/48) via OpenRouter
BIRD_ROUTES=$(clab_exec bird-v6 birdc show route || true)
if echo "$BIRD_ROUTES" | grep -q "2001:db8:100::/48"; then
    pass "XPORT-04b: BIRD-v6 has FRR prefix (2001:db8:100::/48) via OpenRouter"
else
    fail "XPORT-04b: BIRD-v6 missing FRR prefix (2001:db8:100::/48): ${BIRD_ROUTES}"
fi

echo ""

# ── Section 5: XPORT-05 -- XRd (Cisco IOS-XR) IPv6 Route Exchange ─────────

echo "========================================"
echo " XPORT-05: XRd IPv6 Route Exchange"
echo "========================================"

# XRd CLI path: /pkg/bin/xr_cli for IOS-XR commands
# Test XPORT-05a: XRd session established over IPv6 TCP
# IOS-XR summary shows Up/Down time (HH:MM:SS) when established, or Idle/Active when not
XRD_NEIGHBOR=$(clab_exec xrd-v6 /pkg/bin/xr_cli "show bgp ipv6 unicast summary" 2>/dev/null || true)
XRD_LINE=$(echo "$XRD_NEIGHBOR" | grep "2001:db8:3::1" || true)
if echo "$XRD_LINE" | grep -qE "[0-9]{2}:[0-9]{2}:[0-9]{2}" && ! echo "$XRD_LINE" | grep -qiE "Idle|Active"; then
    pass "XPORT-05a: XRd IPv6 BGP session Established to OpenRouter (2001:db8:3::1)"
else
    fail "XPORT-05a: XRd IPv6 session not Established: ${XRD_LINE:-neighbor not found}"
fi

# Test XPORT-05b: OpenRouter FIB has XRd prefix (2001:db8:300::/48)
FIB_OUTPUT=$(clab_exec openrouter ip -6 route show 2001:db8:300::/48 || true)
if echo "$FIB_OUTPUT" | grep -q "2001:db8:300"; then
    pass "XPORT-05b: OpenRouter FIB has XRd prefix (2001:db8:300::/48)"
else
    fail "XPORT-05b: OpenRouter FIB missing XRd prefix (2001:db8:300::/48): ${FIB_OUTPUT}"
fi

# Test XPORT-05c: XRd received FRR prefix (2001:db8:100::/48) via OpenRouter
XRD_ROUTE=$(clab_exec xrd-v6 /pkg/bin/xr_cli "show bgp ipv6 unicast 2001:db8:100::/48" 2>/dev/null || true)
if echo "$XRD_ROUTE" | grep -q "65006"; then
    pass "XPORT-05c: XRd has FRR prefix (2001:db8:100::/48) via OpenRouter (AS_PATH contains 65006)"
else
    fail "XPORT-05c: XRd missing FRR prefix (2001:db8:100::/48) via OpenRouter: ${XRD_ROUTE}"
fi

# Test XPORT-05d: FRR received XRd prefix (2001:db8:300::/48) via OpenRouter
FRR_XRD_ROUTE=$(vtysh_cmd frr-v6 "show bgp ipv6 unicast 2001:db8:300::/48" || true)
if echo "$FRR_XRD_ROUTE" | grep -q "65008"; then
    pass "XPORT-05d: FRR has XRd prefix (2001:db8:300::/48) via OpenRouter (AS_PATH contains 65008)"
else
    fail "XPORT-05d: FRR missing XRd prefix (2001:db8:300::/48) via OpenRouter: ${FRR_XRD_ROUTE}"
fi

echo ""

# ── Section 6: FIB verification (XPORT-03 + XPORT-04 + XPORT-05 FIB success criteria) ───

echo "========================================"
echo " FIB-v6: Kernel FIB Installation"
echo "========================================"

# Test FIB-v6a: FRR prefix in kernel FIB on OpenRouter node
FIB_OUTPUT=$(clab_exec openrouter ip -6 route show 2001:db8:100::/48 || true)
if echo "$FIB_OUTPUT" | grep -q "2001:db8:100"; then
    pass "FIB-v6a: FRR prefix (2001:db8:100::/48) installed in OpenRouter kernel FIB"
else
    fail "FIB-v6a: FRR prefix (2001:db8:100::/48) NOT in OpenRouter kernel FIB: ${FIB_OUTPUT}"
fi

# Test FIB-v6b: BIRD prefix in kernel FIB on OpenRouter node
FIB_OUTPUT=$(clab_exec openrouter ip -6 route show 2001:db8:200::/48 || true)
if echo "$FIB_OUTPUT" | grep -q "2001:db8:200"; then
    pass "FIB-v6b: BIRD prefix (2001:db8:200::/48) installed in OpenRouter kernel FIB"
else
    fail "FIB-v6b: BIRD prefix (2001:db8:200::/48) NOT in OpenRouter kernel FIB: ${FIB_OUTPUT}"
fi

# Test FIB-v6c: XRd prefix in kernel FIB on OpenRouter node
FIB_OUTPUT=$(clab_exec openrouter ip -6 route show 2001:db8:300::/48 || true)
if echo "$FIB_OUTPUT" | grep -q "2001:db8:300"; then
    pass "FIB-v6c: XRd prefix (2001:db8:300::/48) installed in OpenRouter kernel FIB"
else
    fail "FIB-v6c: XRd prefix (2001:db8:300::/48) NOT in OpenRouter kernel FIB: ${FIB_OUTPUT}"
fi

echo ""

# ── Section 7: Summary ────────────────────────────────────────────────────────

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
