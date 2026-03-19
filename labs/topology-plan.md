# OpenRouter Lab Topology Plan

**Status:** Pinned in Phase 1 — DO NOT change addressing in subsequent phases.
**Used by:** All phases 1-9 for consistent IP/AS assignment.

## AS Assignments

| Node | Role | AS Number |
|------|------|-----------|
| openrouter | Device under test | 65000 |
| frr-1 | External BGP peer (Phase 1-4 smoke tests) | 65001 |
| frr-2 | Second external peer (Phase 5+) | 65002 |
| frr-3 | iBGP peer (Phase 6+) | 65000 |
| frr-rr | Route reflector client (Phase 7+) | 65000 |

## IP Addressing

### Point-to-Point Links (/30 subnets)

| Link | Subnet | openrouter | Peer |
|------|--------|-----------|------|
| openrouter — frr-1 | 10.0.0.0/30 | 10.0.0.2 | 10.0.0.1 (frr-1) |
| openrouter — frr-2 | 10.0.0.4/30 | 10.0.0.6 | 10.0.0.5 (frr-2) |
| openrouter — frr-3 | 10.0.0.8/30 | 10.0.0.10 | 10.0.0.9 (frr-3) |
| openrouter — frr-rr | 10.0.0.12/30 | 10.0.0.14 | 10.0.0.13 (frr-rr) |

### Loopback Addresses

| Node | Loopback |
|------|----------|
| openrouter | 192.168.0.1/32 |
| frr-1 | 192.168.0.11/32 |
| frr-2 | 192.168.0.12/32 |
| frr-3 | 192.168.0.13/32 |
| frr-rr | 192.168.0.14/32 |

### Customer Prefixes (for route exchange testing)

| Prefix | Owner | Phase first used |
|--------|-------|-----------------|
| 10.100.0.0/24 | frr-1 | Phase 2 |
| 10.101.0.0/24 | frr-2 | Phase 5 |
| 10.102.0.0/24 | frr-3 | Phase 6 |

## BGP Router IDs

Each BGP speaker uses its loopback as its BGP router-id:
- openrouter: 192.168.0.1
- frr-1: 192.168.0.11
- frr-2: 192.168.0.12
- frr-3: 192.168.0.13

## Phase 1 Topology

Single-peer smoke test:
```
[openrouter AS 65000] --- 10.0.0.0/30 --- [frr-1 AS 65001]
  10.0.0.2                                   10.0.0.1
```

## Hold Timer Settings

- openrouter configured: 90 seconds (default)
- FRR configured: 30 seconds
- Expected negotiated: 30 seconds (min of both)
- Expected keepalive interval: 10 seconds

## FRR Policy Workaround (Phase 1 only)

FRR enforces RFC 8212 by default (no implicit eBGP route acceptance).
During Phases 1-2, FRR is configured with `no bgp ebgp-requires-policy`.
**This workaround MUST be removed when Phase 3 (Policy Engine) is complete.**
