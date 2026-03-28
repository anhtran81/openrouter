# OpenRouter ISP Lab

OpenRouter acts as an ISP core router in this lab, peering with two eBGP upstream providers
(frr-1 AS 65001, frr-2 AS 65002) and two iBGP Route Reflector clients (frr-3 and frr-rr, both
AS 65000). The lab uses Containerlab to wire five Linux containers together with /30 point-to-point
links. OpenRouter is the device under test — its gRPC management interface is exposed on port 50051.

## Topology

```
[frr-1 AS65001]--10.0.0.0/30--[openrouter AS65000]--10.0.0.4/30--[frr-2 AS65002]
                                       |
                           10.0.0.8/30 | 10.0.0.12/30
                                       |
                          [frr-3 AS65000]  [frr-rr AS65000]
```

All four sessions terminate on openrouter:
- frr-1 — eBGP upstream (eth1)
- frr-2 — eBGP upstream (eth2)
- frr-3 — iBGP RR client (eth3)
- frr-rr — iBGP RR client (eth4)

## IP/AS Assignments

### Point-to-Point Links

| Link                   | Subnet        | openrouter IP | Peer IP              |
|------------------------|---------------|---------------|----------------------|
| openrouter -- frr-1    | 10.0.0.0/30   | 10.0.0.2      | 10.0.0.1 (frr-1)     |
| openrouter -- frr-2    | 10.0.0.4/30   | 10.0.0.6      | 10.0.0.5 (frr-2)     |
| openrouter -- frr-3    | 10.0.0.8/30   | 10.0.0.10     | 10.0.0.9 (frr-3)     |
| openrouter -- frr-rr   | 10.0.0.12/30  | 10.0.0.14     | 10.0.0.13 (frr-rr)   |

### Node Summary

| Node       | Role                      | AS    | Loopback / Router-ID |
|------------|---------------------------|-------|----------------------|
| openrouter | ISP core router (DUT)     | 65000 | 192.168.0.1          |
| frr-1      | eBGP upstream provider 1  | 65001 | 192.168.0.11         |
| frr-2      | eBGP upstream provider 2  | 65002 | 192.168.0.12         |
| frr-3      | iBGP RR client            | 65000 | 192.168.0.13         |
| frr-rr     | iBGP RR client            | 65000 | 192.168.0.14         |

### Customer Prefixes

| Prefix          | Owner  | Purpose                               |
|-----------------|--------|---------------------------------------|
| 10.100.0.0/24   | frr-1  | Customer block advertised by AS 65001 |
| 10.101.0.0/24   | frr-2  | Customer block advertised by AS 65002 |
| 10.102.0.0/24   | frr-3  | Customer block advertised by AS 65000 |
| 10.103.0.0/24   | frr-rr | Customer block advertised by AS 65000 |

## Prerequisites

- Containerlab installed (`sudo apt install containerlab` or from the official install script at
  https://containerlab.dev/install/)
- Docker running (`sudo systemctl start docker`)
- OpenRouter binary built and placed in `labs/`:
  ```bash
  cargo build --release
  cp target/release/openrouter labs/openrouter-binary
  ```

## Deploy

```bash
cd labs/
sudo containerlab deploy -t topology.clab.yml
```

Wait approximately 30 seconds for BGP sessions to establish and routes to converge.

## Verify Manually

Check BGP session summary on frr-1:
```bash
sudo docker exec clab-openrouter-isp-frr-1 vtysh -c "show bgp summary"
```

Show full BGP RIB on frr-1:
```bash
sudo docker exec clab-openrouter-isp-frr-1 vtysh -c "show bgp ipv4 unicast"
```

Check BGP summary on frr-2:
```bash
sudo docker exec clab-openrouter-isp-frr-2 vtysh -c "show bgp summary"
```

Check OpenRouter Loc-RIB via gRPC:
```bash
grpcurl -plaintext localhost:50051 openrouter.v1.ManagementService/Get
```

## Run Automated Tests

```bash
sudo bash labs/run-tests.sh
```

The script deploys the topology (if not already running), waits for BGP convergence, runs all
assertions, and prints PASS/FAIL for each test. Exit code 0 means all tests passed.

## Destroy

```bash
sudo containerlab destroy -t labs/topology.clab.yml
```

To also remove container images:
```bash
sudo containerlab destroy -t labs/topology.clab.yml --cleanup
```

## BGP Session Summary

| Peer    | Type  | Remote AS | Advertised Prefix | Expected via Reflection       |
|---------|-------|-----------|-------------------|-------------------------------|
| frr-1   | eBGP  | 65001     | 10.100.0.0/24     | Reflected to frr-2, frr-3, frr-rr |
| frr-2   | eBGP  | 65002     | 10.101.0.0/24     | Reflected to frr-1, frr-3, frr-rr |
| frr-3   | iBGP  | 65000     | 10.102.0.0/24     | Reflected to frr-rr (RR client) |
| frr-rr  | iBGP  | 65000     | 10.103.0.0/24     | Reflected to frr-3 (RR client) |

Route Reflector behavior: openrouter acts as RR with cluster_id=10.0.0.1. Routes learned from
iBGP RR clients (frr-3, frr-rr) are reflected to all other RR clients. Routes learned from eBGP
peers are distributed to all iBGP clients normally.

## gRPC Management

The field `management_addr = "[::]:50051"` in `openrouter.toml` enables the gRPC management
interface. OpenRouter binds a ManagementService gRPC server on that address when started.

Use `grpcurl` or any gRPC client against `localhost:50051`:

```bash
# List available RPC methods
grpcurl -plaintext localhost:50051 list

# Query operational state (Loc-RIB routes)
grpcurl -plaintext localhost:50051 openrouter.v1.ManagementService/Get

# Apply configuration update
grpcurl -plaintext -d '{"router_id": "192.168.0.1", "local_as": 65000}' \
  localhost:50051 openrouter.v1.ManagementService/EditConfig
```

Without `management_addr` in the config, the gRPC server is disabled and TST-04 gRPC assertions
will fail.

## Other Lab Topologies

| Topology | Deploy | Test |
|----------|--------|------|
| TCP-MD5 Auth | `sudo clab deploy -t labs/topology-auth.clab.yml` | `sudo bash labs/run-tests-auth.sh` |
| Graceful Restart | `sudo clab deploy -t labs/topology-gr.clab.yml` | `sudo bash labs/run-tests-gr.sh` |
| IPv6 / MP-BGP | `sudo clab deploy -t labs/topology-ipv6.clab.yml` | `sudo bash labs/run-tests-ipv6.sh` |

Each topology requires the binary at `labs/openrouter-binary` (same build step as above).
