#!/bin/bash
set -e

SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)
REPO_ROOT=$(cd "$SCRIPT_DIR/../.." && pwd)

# --- Banner ---
echo "=========================================="
echo "  OpenRouter Demo — eBGP Peering with FRR"
echo "=========================================="
echo ""
echo "This demo builds OpenRouter, starts a minimal"
echo "2-node topology (OpenRouter AS 65000 + FRR AS 65001),"
echo "waits for a BGP session, and shows received routes."
echo ""

# --- Cleanup trap ---
cleanup() {
    echo ""
    echo "Tearing down demo topology..."
    docker compose -f "$SCRIPT_DIR/docker-compose.yml" down --remove-orphans 2>/dev/null || true
}
trap cleanup EXIT INT TERM

# --- Prerequisites ---
if ! command -v docker >/dev/null 2>&1; then
    echo "ERROR: docker is not installed. Install Docker first:"
    echo "  https://docs.docker.com/engine/install/"
    exit 1
fi

if ! docker compose version >/dev/null 2>&1; then
    echo "ERROR: docker compose plugin not found. Install it:"
    echo "  https://docs.docker.com/compose/install/"
    exit 1
fi

# --- Build binary ---
echo "Building OpenRouter (release mode)..."
cd "$REPO_ROOT"
cargo build --release
cp target/release/openrouter "$SCRIPT_DIR/openrouter-binary"
echo "Binary built successfully."
echo ""

# --- Start topology ---
echo "Starting demo topology..."
docker compose -f "$SCRIPT_DIR/docker-compose.yml" up -d
echo "Containers started. Waiting for BGP session..."
echo ""

# --- Wait for BGP convergence ---
MAX_WAIT=60
ELAPSED=0
while [ $ELAPSED -lt $MAX_WAIT ]; do
    # Check if FRR sees an established BGP session (uptime shows HH:MM:SS or d/h format)
    if docker exec demo-frr-1 vtysh -c "show bgp summary" 2>/dev/null | grep -qE "[0-9]{2}:[0-9]{2}:[0-9]{2}|[0-9]+[dh]"; then
        echo "BGP session established!"
        echo ""
        break
    fi
    sleep 5
    ELAPSED=$((ELAPSED + 5))
    echo "  Waiting... ($ELAPSED/$MAX_WAIT seconds)"
done

if [ $ELAPSED -ge $MAX_WAIT ]; then
    echo "WARNING: BGP session did not establish within ${MAX_WAIT}s."
    echo "FRR BGP status:"
    docker exec demo-frr-1 vtysh -c "show bgp summary" 2>/dev/null || true
    echo ""
    echo "OpenRouter logs:"
    docker logs demo-openrouter-1 --tail 20 2>/dev/null || true
    exit 1
fi

# --- Show results ---
echo "=== FRR BGP Summary ==="
docker exec demo-frr-1 vtysh -c "show bgp summary"
echo ""
echo "=== FRR BGP IPv4 Routes ==="
docker exec demo-frr-1 vtysh -c "show bgp ipv4 unicast"
echo ""
echo "=========================================="
echo "  Demo complete! BGP session is live."
echo "=========================================="
echo ""

# --- Wait for user ---
read -r -p "Press Enter to tear down demo... "
