#!/bin/bash
# Startup script: configure IPv6 addresses, then start OpenRouter
# Containerlab exec commands run after container start but may race with cmd.
# This script is used as the container cmd to ensure IPs exist before BGP starts.

# Wait for interfaces to appear
sleep 2

# Configure IPs (iproute2 may not be installed in ubuntu:22.04)
if ! command -v ip >/dev/null 2>&1; then
    apt-get update -qq 2>/dev/null && apt-get install -y -qq iproute2 iputils-ping 2>/dev/null
fi

ip addr add 2001:db8:1::1/64 dev eth1 2>/dev/null
ip addr add 2001:db8:2::1/64 dev eth2 2>/dev/null
ip addr add 2001:db8:3::1/64 dev eth3 2>/dev/null
ip link set eth1 up
ip link set eth2 up
ip link set eth3 up
sysctl -w net.ipv6.conf.all.forwarding=1

echo "IPv6 IPs configured, starting OpenRouter..."
exec /usr/local/bin/openrouter --config /etc/openrouter/openrouter.toml
