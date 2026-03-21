# Requirements: OpenRouter v2.0

**Defined:** 2026-03-20
**Core Value:** A BGP speaker that can peer with production routers (FRR/BIRD), exchange routes correctly, and forward traffic in a simulated ISP topology

## v2.0 Requirements

Requirements for Graceful Restart & Session Hardening milestone.

### Graceful Restart — Helper Role

- [x] **GR-01**: Router advertises Graceful Restart capability (code 64) with restart time and AFI/SAFI flags in OPEN message
- [x] **GR-02**: Router detects End-of-RIB marker from peer (empty UPDATE for IPv4 unicast)
- [x] **GR-03**: When a GR-capable peer's TCP session drops, router retains peer's routes as stale instead of withdrawing them
- [x] **GR-04**: Router starts stalepath timer (configurable, default 360s) on peer session drop for GR-capable peers
- [x] **GR-05**: Router flushes stale routes and sends withdrawals if stalepath timer expires before peer reconnects
- [x] **GR-06**: When restarting peer reconnects and sends EoR, router clears stale marking and resumes normal operation
- [x] **GR-07**: Router validates GR capability in reconnecting peer's OPEN matches previous session's AFI/SAFI

### Graceful Restart — Restarting Speaker

- [x] **GR-08**: Router sets R (Restart) bit in GR capability when restarting after a failure
- [x] **GR-09**: Router defers best-path selection (Selection_Deferral_Timer) until all GR-capable peers send EoR or timer expires
- [x] **GR-10**: Router sends EoR to all peers after completing initial route advertisement on restart
- [x] **GR-11**: Selection_Deferral_Timer is configurable (default 360s) and exposed via gRPC

### Graceful Restart — NOTIFICATION (RFC 8538)

- [x] **GR-12**: Router supports Hard Reset subcode (cease/6) to signal non-graceful session termination
- [x] **GR-13**: Router treats NOTIFICATION from GR-capable peer as graceful event (retain routes) unless Hard Reset

### Enhanced Route Refresh (unlocked by GR)

- [x] **GR-14**: Router advertises Enhanced Route Refresh capability (code 70) alongside GR capability
- [x] **GR-15**: Router correctly processes BoRR/EoRR cycle from peers advertising capability code 70

### TCP Authentication

- [x] **AUTH-01**: Per-peer TCP-MD5 password configurable in TOML config
- [x] **AUTH-02**: Outgoing BGP sessions apply TCP-MD5 signature option before connect()
- [x] **AUTH-03**: Incoming BGP sessions validate TCP-MD5 on listener socket before accept()
- [x] **AUTH-04**: TCP-MD5 authentication verified with FRR and BIRD peers in Containerlab

### Observability

- [x] **OBS-01**: gRPC GetOperationalState includes GR state per peer (restart timer remaining, stale route count)
- [x] **OBS-02**: gRPC GetOperationalState includes TCP-MD5 auth status per peer (enabled/disabled)

## v2.1+ Requirements

Deferred to future milestones.

### TCP-AO (RFC 5925)

- **AUTH-05**: TCP-AO key management with algorithm selection
- **AUTH-06**: TCP-AO interop with FRR and BIRD

### IPv6 / Multiprotocol BGP

- **MP-01**: MP_REACH_NLRI / MP_UNREACH_NLRI (RFC 4760)
- **MP-02**: Per-AFI/SAFI RIB tables
- **MP-03**: IPv6 FIB sync via netlink

## Out of Scope

| Feature | Reason |
|---------|--------|
| TCP-AO (RFC 5925) | FRR interop unverified (issue #7240); kernel 6.7+ only; deferred to v2.1 |
| GR for IPv6/MP-BGP | IPv6 not yet implemented; GR will extend naturally in v2.1 |
| BFD (RFC 5880) | Separate protocol; deferred to v2.2 |
| CLI / config persistence | Deferred to v2.2 |
| Long-lived Graceful Restart (LLGR) | RFC 9494; beyond v2.0 scope |

## Traceability

Which phases cover which requirements. Updated during roadmap creation.

| Requirement | Phase | Status |
|-------------|-------|--------|
| GR-01 | Phase 14 | Complete |
| GR-02 | Phase 14 | Complete |
| GR-03 | Phase 14 | Complete |
| GR-04 | Phase 14 | Complete |
| GR-05 | Phase 14 | Complete |
| GR-06 | Phase 14 | Complete |
| GR-07 | Phase 14 | Complete |
| GR-08 | Phase 15 | Complete |
| GR-09 | Phase 15 | Complete |
| GR-10 | Phase 15 | Complete |
| GR-11 | Phase 15 | Complete |
| GR-12 | Phase 15 | Complete |
| GR-13 | Phase 15 | Complete |
| GR-14 | Phase 14 | Complete |
| GR-15 | Phase 14 | Complete |
| AUTH-01 | Phase 13 | Complete |
| AUTH-02 | Phase 13 | Complete |
| AUTH-03 | Phase 13 | Complete |
| AUTH-04 | Phase 13 | Complete |
| OBS-01 | Phase 16 | Complete |
| OBS-02 | Phase 16 | Complete |

**Coverage:**
- v2.0 requirements: 21 total
- Mapped to phases: 21
- Unmapped: 0 ✓

---
*Requirements defined: 2026-03-20*
*Last updated: 2026-03-20 after roadmap creation*
