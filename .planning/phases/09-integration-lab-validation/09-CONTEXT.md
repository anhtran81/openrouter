# Phase 9: Integration Lab Validation - Context

**Gathered:** 2026-03-19
**Status:** Ready for planning

<domain>
## Phase Boundary

Formalize the complete ISP topology Containerlab validation. Document the topology as a reproducible lab. Create automated test assertions on route tables and packet forwarding. Build a regression test suite covering all protocol behaviors from Phases 1-8. This is the validation gate for v1 — proving OpenRouter works as a router in a simulated ISP topology.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion. Key constraints:
- Containerlab topology must be documented and reproducible (YAML + config files already exist from prior phases)
- Test assertions should be scriptable (bash/python scripts checking vtysh output, ip route, ping)
- Regression test suite should cover: BGP session establishment, route exchange, policy filtering, FIB programming, iBGP with next-hop-self, route reflection, gRPC management
- The topology from Phase 7 (4 FRR nodes + OpenRouter) is the foundation — may need minor updates
- Tests should be runnable with a single command after `containerlab deploy`

</decisions>

<code_context>
## Existing Code Insights

### Reusable Assets
- `labs/topology.clab.yml` — Current Phase 7 topology (4 FRR nodes)
- `labs/openrouter.toml` — Full config with eBGP + iBGP + RR
- `labs/frr*/frr.conf` — FRR configs for all peers
- `labs/topology-plan.md` — IP/AS addressing scheme

### Integration Points
- All prior phase Containerlab configs need consolidation into final topology
- Test scripts should reference the topology-plan.md addressing scheme

</code_context>

<specifics>
## Specific Ideas
- Single `labs/run-tests.sh` script that deploys, waits for convergence, runs all assertions, reports results
- Python alternative: `labs/test_topology.py` using subprocess for vtysh/ping checks
</specifics>

<deferred>
## Deferred Ideas
- CI/CD integration — v2
- Performance benchmarking with large route tables — v2
</deferred>
