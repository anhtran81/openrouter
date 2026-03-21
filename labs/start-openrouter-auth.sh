#!/bin/bash
# Startup script for auth topology: configure IPs first, then start OpenRouter
# Uses 10.0.1.x/30 subnets for the auth topology.

# Wait for interfaces to appear
sleep 2

# Install networking tools
apt-get update -qq 2>/dev/null && apt-get install -y -qq iproute2 iputils-ping 2>/dev/null

ip addr add 10.0.1.2/30 dev eth1 2>/dev/null
ip addr add 10.0.1.6/30 dev eth2 2>/dev/null
ip addr add 10.0.1.10/30 dev eth3 2>/dev/null
ip addr add 10.0.1.14/30 dev eth4 2>/dev/null
ip link set eth1 up
ip link set eth2 up
ip link set eth3 up
ip link set eth4 up
sysctl -w net.ipv4.ip_forward=1

echo "IPs configured for auth topology, starting OpenRouter..."
exec /usr/local/bin/openrouter --config /etc/openrouter/openrouter.toml
