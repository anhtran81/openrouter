#!/bin/bash
# Start OpenRouter inside the demo container
sleep 2  # wait for network to be ready
sysctl -w net.ipv4.ip_forward=1 2>/dev/null || true
exec /usr/local/bin/openrouter --config /etc/openrouter/openrouter.toml
