#!/bin/bash
# Startup script: configure IPs first, then start OpenRouter
# Containerlab exec commands run after container start but may race with cmd.
# This script is used as the container cmd to ensure IPs exist before BGP starts.

# Wait for interfaces to appear
sleep 2

# Configure IPs (iproute2 may not be installed in ubuntu:22.04 — use /sbin/ip)
if ! command -v ip >/dev/null 2>&1; then
    apt-get update -qq 2>/dev/null && apt-get install -y -qq iproute2 iputils-ping 2>/dev/null
fi

ip addr add 10.0.0.2/30 dev eth1 2>/dev/null
ip addr add 10.0.0.6/30 dev eth2 2>/dev/null
ip addr add 10.0.0.10/30 dev eth3 2>/dev/null
ip addr add 10.0.0.14/30 dev eth4 2>/dev/null
ip addr add 10.0.0.18/30 dev eth5 2>/dev/null
ip link set eth1 up
ip link set eth2 up
ip link set eth3 up
ip link set eth4 up
ip link set eth5 up
sysctl -w net.ipv4.ip_forward=1

echo "IPs configured, starting OpenRouter..."
exec /usr/local/bin/openrouter --config /etc/openrouter/openrouter.toml
