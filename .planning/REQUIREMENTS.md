# Requirements: OpenRouter v3.0 — GitHub Publishing Readiness

## Overview

Polish and package the project for public GitHub publishing. Make an excellent first impression — someone landing on the repo should immediately understand what this is, how to try it, and see that it's well-engineered.

## v3.0 Requirements

### Repo Hygiene

- [ ] **HYGIENE-01**: `.gitignore` covers build artifacts, binaries, `.planning/`, and editor files
- [ ] **HYGIENE-02**: Committed binaries (`labs/openrouter-binary`, `labs/openrouter-cli-binary`) removed from git tracking
- [ ] **HYGIENE-03**: `.planning/` directory excluded from published repo via `.gitignore`
- [ ] **HYGIENE-04**: Dual MIT/Apache-2.0 license files present in repo root

### Code Quality

- [ ] **QUALITY-01**: Zero clippy warnings with `cargo clippy --all-targets -- -D warnings`
- [ ] **QUALITY-02**: All code formatted with `cargo fmt` — no diff on `cargo fmt --check`
- [ ] **QUALITY-03**: Dead code removed — no unused functions, imports, or types
- [ ] **QUALITY-04**: Public API surface minimized — only items needed for binary entry points are `pub`

### CI/CD

- [ ] **CI-01**: GitHub Actions CI workflow runs build, test, clippy (`-D warnings`), and fmt check on every push/PR
- [ ] **CI-02**: CI installs `protoc` and runs on Linux-only runners
- [ ] **CI-03**: Tag-triggered release workflow builds and uploads pre-built Linux binary to GitHub Releases

### Documentation

- [ ] **DOCS-01**: README with project description, feature matrix, and RFC compliance table
- [ ] **DOCS-02**: README includes architecture overview with component descriptions
- [ ] **DOCS-03**: README includes getting started guide (build from source, run with example config)
- [ ] **DOCS-04**: CHANGELOG consolidated from 6 milestones (v1.0 through v2.3)

### Packaging & Metadata

- [ ] **PKG-01**: Cargo.toml has description, license, repository, keywords, and categories fields
- [ ] **PKG-02**: Version bumped from 0.1.0 to appropriate release version
- [ ] **PKG-03**: Annotated example configs for common BGP topologies (eBGP, iBGP, route reflector)
- [ ] **PKG-04**: One-command Containerlab demo topology with setup script

## Future Requirements

None deferred — all proposed features included in v3.0.

## Out of Scope

- **crates.io publishing** — binary daemon, not a library crate
- **Docker image** — Containerlab is the right deployment unit for this project
- **Windows/macOS CI** — intentionally Linux-only due to netlink, IP_MINTTL, TCP-MD5 syscalls
- **Code coverage badge** — misleading for a networking daemon; state test count instead
- **cargo-dist** — designed for crates.io publishing; `taiki-e/upload-rust-binary-action` is simpler for Linux-only binaries

## Traceability

<!-- Filled by roadmapper -->

| REQ-ID | Phase | Plan |
|--------|-------|------|
