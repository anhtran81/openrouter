---
phase: 32-documentation-and-metadata
plan: "01"
subsystem: documentation
tags: [readme, changelog, docs, rfc-compliance]
dependency_graph:
  requires: []
  provides: [README.md, CHANGELOG.md]
  affects: [repo-root]
tech_stack:
  added: []
  patterns: [github-markdown, changelog-format]
key_files:
  created:
    - CHANGELOG.md
  modified:
    - README.md
decisions:
  - "README expanded from 3-line stub while preserving existing CI badge"
  - "CHANGELOG uses milestone labels v1.0-v2.3 with header note clarifying public version is 1.0.0"
  - "RFC table grouped by area (Core, Capabilities, IPv6, Graceful Restart, Security, Communities, RPKI, BFD, Other)"
metrics:
  duration_seconds: 118
  completed_date: "2026-03-28"
  tasks_completed: 2
  tasks_total: 2
  files_changed: 2
---

# Phase 32 Plan 01: README and CHANGELOG Summary

README expanded and CHANGELOG created — full project documentation with 27-RFC compliance table, 16-component architecture overview, feature matrix, and 6-milestone version history.

## What Was Built

### Task 1: Expanded README.md

Expanded the existing 3-line README (title + CI badge + one-liner) into a complete project documentation page:

- **Features table**: 16 rows covering BGP-4 core, eBGP/iBGP, route reflection, IPv6, graceful restart, policy engine, communities, security, RPKI, BFD, Add-Path, route refresh, 4-byte ASN, FIB sync, gRPC, and CLI
- **RFC Compliance table**: All 27 implemented RFCs with title and implementation area
- **Architecture section**: 16 components with source locations and descriptions
- **Getting Started**: Prerequisites (Rust stable, protoc, Linux), build from source, run with sudo, cargo install from git
- **Example Configurations**: Links to all three examples/ configs
- **Testing**: cargo test --all, 680+ tests
- **License**: MIT OR Apache-2.0 dual license with links
- **Changelog reference**: Links to CHANGELOG.md

The existing `# OpenRouter` title and CI badge line were preserved unchanged.

### Task 2: Created CHANGELOG.md

New CHANGELOG.md at repo root with all 6 milestone entries in newest-first order:

- v2.3 (2026-03-28): GTSM, Shutdown Communication, BGP Roles, Add-Path, RPKI
- v2.2 (2026-03-25): reedline CLI, BFD
- v2.1 (2026-03-22): IPv6 MP-BGP
- v2.0 (2026-03-22): Graceful Restart, TCP-MD5
- v1.1 (2026-03-20): Extended/Large Communities, 4-byte ASN, Route Refresh
- v1.0 (2026-03-19): Core BGP FSM, RIB pipeline, policy engine, FIB sync, gRPC

Header clarifies that v1.0-v2.3 are internal milestone labels and the public package version starts at 1.0.0.

## Verification Results

```
RFC count in README: 47 (>= 27) — PASS
CHANGELOG version entries: 6 — PASS
README sections: Features, RFC Compliance, Architecture, Getting Started,
                 Example Configurations, Testing, License, Changelog — PASS
CI badge preserved: YES — PASS
```

## Deviations from Plan

None — plan executed exactly as written.

## Known Stubs

None — all content is substantive and derived from confirmed source material (source code, milestone archives, 32-RESEARCH.md).

## Commits

| Task | Commit | Description |
|------|--------|-------------|
| Task 1 | d2b7ebcc | docs(32-01): expand README with feature matrix, RFC table, architecture, and getting-started |
| Task 2 | 31477a77 | docs(32-01): create CHANGELOG.md with all six shipped milestones |

## Self-Check: PASSED

- README.md: FOUND at repo root, starts with `# OpenRouter` and CI badge
- CHANGELOG.md: FOUND at repo root, 6 version entries verified
- Commits d2b7ebcc and 31477a77: confirmed in git log
