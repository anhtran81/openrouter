# Fresh Clone Verification Report

**Date:** 2026-03-28
**Environment:** Incus VM — Ubuntu 24.04, 4 CPU, 4GB RAM, clean install
**Method:** `git clone` from GitHub into a fresh VM with no prior state

## Build Verification

### Step 1: Clone from GitHub
```
Cloning into '/root/openrouter'...
```

### Step 2: cargo fmt --check
```
PASS
```

### Step 3: cargo build --all-targets
```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 2m 34s
```

### Step 4: cargo clippy -- -D warnings
```
Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 19s
```
Zero warnings, zero errors.

### Step 5: cargo test --all
```
Total tests passed: 1414
```

### Step 6: cargo install --path . --bin openrouter
```
Finished `release` profile [optimized] target(s) in 3m 25s
Installing /root/.cargo/bin/openrouter
Installed package `openrouter v1.0.0 (/root/openrouter)` (executable `openrouter`)

Usage: openrouter [OPTIONS]

Options:
  -c, --config <CONFIG>  [default: openrouter.toml]
  -h, --help             Print help
```

## Containerlab Topology Verification

### Step 7: Deploy 6-node topology
```
Containerlab started version=0.74.3
Creating container name=openrouter
Creating container name=bird-1
Creating container name=frr-2
Creating container name=frr-1
Created link: openrouter:eth1 <-> frr-1:eth1
Created link: openrouter:eth2 <-> frr-2:eth1
Created link: openrouter:eth5 <-> bird-1:eth1
Creating container name=frr-3
Creating container name=frr-rr
Created link: openrouter:eth3 <-> frr-3:eth1
Created link: openrouter:eth4 <-> frr-rr:eth1

              Name              |         Kind/Image         |  State  |   IPv4 Address
--------------------------------+----------------------------+---------+------------------
 clab-openrouter-isp-bird-1     | ghcr.io/srl-labs/bird:2.13 | running | 172.20.20.3
 clab-openrouter-isp-frr-1      | frrouting/frr:latest       | running | 172.20.20.5
 clab-openrouter-isp-frr-2      | frrouting/frr:latest       | running | 172.20.20.4
 clab-openrouter-isp-frr-3      | frrouting/frr:latest       | running | 172.20.20.6
 clab-openrouter-isp-frr-rr     | frrouting/frr:latest       | running | 172.20.20.7
 clab-openrouter-isp-openrouter | ubuntu:22.04               | running | 172.20.20.2
```
All 6 nodes running.

### Step 8: BGP Sessions Established (OpenRouter logs)
```
openrouter starting local_as=65000 router_id=192.168.0.1
PeerManager listening on port 179
BGP session established peer_addr=10.0.0.17:179 negotiated_hold_time=90s   <- BIRD
BGP session established peer_addr=10.0.0.1:179  negotiated_hold_time=30s   <- frr-1
BGP session established peer_addr=10.0.0.9:179  negotiated_hold_time=30s   <- frr-3
BGP session established peer_addr=10.0.0.13:179 negotiated_hold_time=30s   <- frr-rr
BGP session established peer_addr=10.0.0.5:179  negotiated_hold_time=30s   <- frr-2
BFD: session to 10.0.0.5 came UP
BFD: session to 10.0.0.1 came UP
```
5/5 BGP sessions + 2 BFD sessions up.

### Step 9: FRR-1 Confirms Session and Routes
```
IPv4 Unicast Summary (VRF default):
BGP router identifier 10.0.0.1, local AS number 65001

Neighbor        V    AS   MsgRcvd   MsgSent   Up/Down State/PfxRcd   PfxSnt
10.0.0.2        4 65000         6         6  00:00:16            1        1

BGP table version is 2, local router ID is 10.0.0.1
   Network          Next Hop            Metric LocPrf Weight Path
*> 10.100.0.0/24    0.0.0.0                  0         32768 i
*> 10.105.0.0/24    10.0.0.2                               0 65000 65005 i
```
FRR-1 receives BIRD's route (10.105.0.0/24) via OpenRouter -- full cross-peer propagation confirmed.

### Step 10: BIRD Confirms Session
```
BIRD 2.13 ready.
Name            Proto    Table    State  Since         Info
openrouter_peer BGP      ---      up     05:53:36.613  Established
```

## Summary

| Check | Result |
|-------|--------|
| `git clone` | PASS |
| `cargo fmt --check` | PASS |
| `cargo build --all-targets` | PASS (2m34s) |
| `cargo clippy -- -D warnings` | PASS (0 warnings) |
| `cargo test --all` | PASS (1414 tests) |
| `cargo install --bin openrouter` | PASS |
| Containerlab 6-node deploy | PASS (6/6 running) |
| BGP sessions (5 peers) | PASS (5/5 Established) |
| BFD sessions | PASS (2/2 UP) |
| FRR route exchange | PASS (cross-peer propagation verified) |
| BIRD interop | PASS (Established) |
