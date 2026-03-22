#!/bin/bash
# Startup script for GR topology: configure IPs first, then start OpenRouter
# Uses 10.0.0.x/30 subnets for the GR topology.

# Wait for interfaces to appear
sleep 2

# Install networking tools (skip if already present from previous run)
if ! command -v ip >/dev/null 2>&1; then
    apt-get update -qq 2>/dev/null && apt-get install -y -qq iproute2 iputils-ping 2>/dev/null
fi

ip addr add 10.0.0.2/30 dev eth1 2>/dev/null || true
ip addr add 10.0.0.6/30 dev eth2 2>/dev/null || true
ip link set eth1 up
ip link set eth2 up
sysctl -w net.ipv4.ip_forward=1

echo "IPs configured for GR topology, starting OpenRouter..."
exec /usr/local/bin/openrouter --config /etc/openrouter/openrouter.toml
