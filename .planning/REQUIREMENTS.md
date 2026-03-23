# Requirements: OpenRouter

**Defined:** 2026-03-23
**Core Value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology

## v2.2 Requirements

Requirements for CLI & Operational Tooling milestone. Each maps to roadmap phases.

### CLI

- [x] **CLI-01**: User can launch interactive CLI with reedline REPL and command history
- [x] **CLI-02**: User can tab-complete partial commands and get context help with `?`
- [x] **CLI-03**: User can view BGP neighbor summary table (`show bgp summary`)
- [x] **CLI-04**: User can view detailed per-neighbor state (`show bgp neighbors [addr]`)
- [x] **CLI-05**: User can view IPv4 and IPv6 routing tables (`show ip route`, `show ipv6 route`)
- [x] **CLI-06**: User can view current running config (`show running-config`)
- [x] **CLI-07**: User can enter config mode (`configure terminal`) and make changes
- [x] **CLI-08**: User can admin up/down a BGP neighbor (`shutdown` / `no shutdown`)
- [x] **CLI-09**: User can view BFD session state (`show bfd peers`)

### Config Persistence

- [x] **CFG-01**: Router loads configuration from `startup.toml` at process start
- [x] **CFG-02**: User can persist running config to disk (`write` / `save`)
- [x] **CFG-03**: User can view diff between running and startup config (`show diff`)
- [x] **CFG-04**: User can reload config from disk and apply delta to running state

### BFD

- [ ] **BFD-01**: Router runs BFD async mode sessions per RFC 5880 (UDP 3784, 4-state machine)
- [ ] **BFD-02**: BFD timer negotiation works (desired-min-tx, required-min-rx, detect-mult)
- [ ] **BFD-03**: User can enable BFD per peer via config (`neighbor X bfd`)
- [ ] **BFD-04**: BFD Down triggers BGP NOTIFICATION Cease with BFD Down subcode (RFC 9384)
- [ ] **BFD-05**: BFD sessions validated against FRR in Containerlab topology

## Future Requirements

Deferred to future release. Tracked but not in current roadmap.

### CLI Extensions

- **CLI-10**: BFD per-peer timer profiles (named profile objects)
- **CLI-11**: `clear bgp neighbor X soft` via CLI (already exists in gRPC)

### BFD Extensions

- **BFD-06**: BFD echo mode (requires kernel forwarding path integration)
- **BFD-07**: BFD multihop (RFC 5883, port 4784)
- **BFD-08**: BFD strict-mode (draft-ietf-idr-bgp-bfd-strict-mode — awaiting RFC)

## Out of Scope

Explicitly excluded. Documented to prevent scope creep.

| Feature | Reason |
|---------|--------|
| SSH CLI access | Local binary access sufficient for learning project |
| NETCONF/YANG CLI | TOML config is well understood; YANG adds XML/schema complexity |
| Full transactional config (commit/rollback) | Junos-level scope; simple running/startup model sufficient |
| BFD authentication (RFC 5880 §6.7) | FRR lab does not require it; adds complexity without interop value |
| `show interface` / interface config | Interface management delegated to host OS |
| BFD strict-mode | IETF draft (rev 16), not RFC; FRR had bugs (#16186) |

## Traceability

Which phases cover which requirements. Updated during roadmap creation.

| Requirement | Phase | Status |
|-------------|-------|--------|
| CLI-01 | Phase 24 | Complete |
| CLI-02 | Phase 24 | Complete |
| CLI-03 | Phase 24 | Complete |
| CLI-04 | Phase 24 | Complete |
| CLI-05 | Phase 24 | Complete |
| CLI-06 | Phase 24 | Complete |
| CLI-07 | Phase 24 | Complete |
| CLI-08 | Phase 24 | Complete |
| CLI-09 | Phase 24 | Complete |
| CFG-01 | Phase 23 | Complete |
| CFG-02 | Phase 23 | Complete |
| CFG-03 | Phase 23 | Complete |
| CFG-04 | Phase 23 | Complete |
| BFD-01 | Phase 25 | Pending |
| BFD-02 | Phase 25 | Pending |
| BFD-03 | Phase 25 | Pending |
| BFD-04 | Phase 25 | Pending |
| BFD-05 | Phase 25 | Pending |

**Coverage:**
- v2.2 requirements: 18 total
- Mapped to phases: 18
- Unmapped: 0 ✓

---
*Requirements defined: 2026-03-23*
*Last updated: 2026-03-23 after roadmap creation*
