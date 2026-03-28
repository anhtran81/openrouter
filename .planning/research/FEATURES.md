# Feature Research

**Domain:** GitHub Publishing Readiness — Open Source Rust Networking Project
**Researched:** 2026-03-28
**Confidence:** HIGH — findings cross-verified against Rust GitHub Template, RustyBGP, bgpd-rs, cargo publishing docs, and current CI ecosystem

---

## Context: What Already Exists

This is v3.0 polish on a complete 27,500 LOC Rust BGP implementation with 734 passing tests.
The goal is NOT new protocol features. The goal is making the existing codebase presentable,
discoverable, and usable by anyone who lands on the GitHub repo.

**What already ships and does NOT need to be built:**

| Component | Status |
|-----------|--------|
| Core BGP implementation (FSM, RIB, policy, decision) | DONE |
| Multi-vendor interop (FRR + BIRD) | DONE |
| Containerlab topologies (multiple `.clab.yml` files) | DONE |
| 734 passing tests | DONE |
| gRPC management interface | DONE |
| Interactive CLI (`openrouter-cli`) | DONE |
| Config persistence | DONE |
| Binary artifacts in `labs/` | DONE (but tracked in git — this is wrong) |

---

## Feature Landscape

### Table Stakes (Users Expect These)

Features that any serious open-source Rust project MUST have. Missing these signals
an abandoned or unprofessional project. These are the baseline for GitHub publishing.

| Feature | Why Expected | Complexity | Depends On |
|---------|--------------|------------|------------|
| README.md with architecture overview and feature list | Every repo needs a README — GitHub renders it as the homepage. Without it, users bounce immediately | LOW | Nothing; write from scratch |
| README badges (CI status, license, Rust edition) | Signals "this project is alive and passing." CI badge alone increases perceived trustworthiness | LOW | CI pipeline must exist first |
| LICENSE file (MIT OR Apache-2.0 dual) | Required by crates.io; Rust ecosystem convention; absence means "cannot legally use this" | LOW | Nothing; boilerplate |
| CHANGELOG.md consolidating 6 milestones | Users want to understand project history; employers reviewing portfolio want to see evolution | MEDIUM | Requires consolidating existing milestone docs |
| GitHub Actions CI (build + test + clippy + fmt) | Any PR or push should validate the build. Without CI, contributors have no confidence | MEDIUM | None (new `.github/workflows/` directory) |
| `cargo fmt --check` in CI | Enforces consistent code style; Rust community expects it in any maintained project | LOW | CI pipeline |
| `cargo clippy -- -D warnings` in CI | Catches common Rust mistakes; required for any project claiming production quality | LOW | CI pipeline |
| Cargo.toml metadata (description, license, keywords, repository) | Required by crates.io; improves discoverability even if not publishing there | LOW | Nothing |
| `.gitignore` excluding `target/` and build artifacts | Without it, `target/` gets committed accidentally; binary files in `labs/` are already wrong | LOW | Nothing |
| One-command demo topology | Users need to be able to run the router in under 5 minutes; Containerlab topology already exists, just needs one entrypoint | LOW | Existing `labs/` structure |

### Differentiators (Competitive Advantage for this Portfolio Project)

Features that go beyond baseline and make the project stand out. These demonstrate
depth of understanding — important for the career goal (Cloudflare/Fly.io/Oxide/Fastly).

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| Feature matrix in README (RFC number + version shipped + interop tested) | Very few Rust BGP projects document which RFCs they implement at this level of detail. This directly proves protocol depth to reviewers | MEDIUM | Data exists in PROJECT.md; needs reformatting |
| Architecture diagram (ASCII or Mermaid) | Shows design thinking; networking employers assess system architecture skill. FRR/BIRD topology diagram shows real-world context | MEDIUM | Need to create from existing understanding of codebase |
| Example configs for common topologies (eBGP, iBGP with RR, dual-stack) | Makes the project immediately usable. `labs/openrouter.toml` exists but is a lab-specific config; need clean, commented examples | LOW | Existing configs are starting points |
| `cargo install` support with proper Cargo.toml bins declared | Enables `cargo install openrouter` if published. Even without crates.io publish, shows packaging intent | LOW | Cargo.toml already has `[[bin]]` entries |
| GitHub Releases with pre-built binary | Users shouldn't need to compile from source; pre-built binary for x86_64-linux lowers barrier to trying the project | MEDIUM | Requires release workflow in GitHub Actions |
| Code hygiene — dead code audit, `pub` visibility audit | Production-quality Rust projects don't have `#[allow(dead_code)]` scattered everywhere. Clean code signals professionalism | HIGH | Requires reading every module |
| `cargo doc` clean (no broken doc links, rustdoc passes) | docs.rs will show this for any crates.io publish; also ensures code is documented | LOW | Moderate doc comment work |
| SECURITY.md (vulnerability reporting policy) | Standard for any security-relevant project; a BGP router affects network infrastructure | LOW | Boilerplate + contact method |

### Anti-Features (Do Not Build)

Features that seem like good ideas for "polish" but create more work than value for this milestone.

| Feature | Why Requested | Why Problematic | Alternative |
|---------|---------------|-----------------|-------------|
| Publish to crates.io | "Make it installable" | A BGP router daemon is not a library — it's a binary tool. crates.io is primarily for libraries. Publishing a binary to crates.io creates ongoing maintenance burden (version bumps, API stability expectations). The project isn't designed as a reusable library | GitHub Releases binary + `cargo install` from git. This is the pattern used by most CLI tools |
| Docker image / Dockerfile | "Lower barrier to entry" | Containerlab already handles the networking isolation. A Docker image without Containerlab context is useless for BGP testing since BGP needs real network interfaces. Adds CI complexity for image build/push | Document Containerlab setup in README. That IS the correct deployment unit |
| Code coverage badge (codecov/coveralls) | "Shows test quality" | Requires third-party service integration (codecov.io account, tokens, badge setup). Coverage % for a networking daemon is misleading — protocol edge cases aren't well-measured by line coverage | State the test count (734 tests) directly in README. More honest than a % |
| GitHub Pages documentation site | "Professional docs site" | Requires Jekyll/mdBook setup, additional CI workflow, ongoing maintenance. Content would duplicate the README for a project of this scope | Well-structured README + rustdoc is sufficient. GitHub Pages is for projects with multiple users needing tutorials |
| Dependabot / Renovate bot setup | "Keep dependencies up to date" | Automated PRs create noise without a real review process. A learning project's dependencies are fine as-is | Manual `cargo update` before releases |
| CONTRIBUTING.md with full contributor workflow | "Looks professional" | This is a solo learning project. A detailed CONTRIBUTING.md implies an active contributor community that doesn't exist and won't exist | A one-paragraph note in README: "contributions welcome, open an issue" |
| Multiple CI matrix targets (Windows, macOS) | "Cross-platform support" | The router uses Linux-specific socket options (`IP_MINTTL`, `SO_MARK`, netlink). It is Linux-only by design. Testing on Windows/macOS would fail on features that are intentionally Linux-specific | Single Ubuntu CI target. Document Linux requirement clearly |
| Semantic release / automated version bumps | "Professional release process" | Adds significant workflow complexity (commit message format enforcement, changelog generation). The project uses milestone-based releases, not commit-driven versioning | Manual CHANGELOG entries + git tags on release |

---

## Feature Dependencies

```
[README.md]
    └──requires──> [CHANGELOG.md] (links to version history)
    └──requires──> [LICENSE file] (badge links to it)
    └──requires──> [CI badge] ──requires──> [GitHub Actions CI workflow]
    └──requires──> [Architecture diagram] (embedded or linked)
    └──requires──> [Feature matrix] (RFC table)

[GitHub Actions CI workflow]
    └──requires──> [.github/workflows/ directory]
    └──runs──>     [cargo build, cargo test, cargo clippy, cargo fmt]
    └──no CI matrix needed] — Linux only is intentional

[GitHub Releases binary]
    └──requires──> [release workflow in GitHub Actions]
    └──requires──> [git tag convention documented]
    └──produces──> [x86_64-unknown-linux-gnu binary artifact]

[.gitignore]
    └──fixes──>    [binary files currently in labs/ (openrouter-binary, openrouter-cli-binary)]
    └──prevents──> [target/ directory being tracked]

[Cargo.toml metadata]
    └──standalone — no dependencies
    └──enables──>  [cargo install from git]
    └──required for──> [crates.io publish, if ever desired]

[Example configs]
    └──derived from──> [existing labs/*.toml configs]
    └──referenced by──> [README getting started section]

[Code cleanup]
    └──prerequisite for──> [cargo clippy -D warnings in CI]
    └──prerequisite for──> [cargo doc clean]
```

### Dependency Notes

- **CI must be working before README badges.** Adding a broken CI badge is worse than no badge.
- **Binary artifacts must be removed from git before release workflow.** `labs/openrouter-binary` and `labs/openrouter-cli-binary` are committed binaries (9MB + 4.5MB). These must be gitignored before creating any release workflow.
- **Cargo.toml metadata is a prerequisite for everything.** License field is required; without it `cargo build` in CI may warn and crates.io publish would fail.
- **Code cleanup must precede `clippy -D warnings` in CI.** If existing dead code / warnings exist, enabling `-D warnings` in CI will break the build immediately.

---

## MVP Definition

### Launch With (v3.0)

The minimum that makes the repo presentable to a hiring manager or senior engineer
at a networking company who discovers it on GitHub.

- [ ] **README.md** — Project description, feature matrix (RFCs implemented), architecture diagram, getting started (Containerlab + one command), badge row (CI + license)
- [ ] **LICENSE** — MIT OR Apache-2.0 dual license file(s)
- [ ] **CHANGELOG.md** — Consolidated from 6 milestones, summarizes what shipped in each version
- [ ] **GitHub Actions CI** — Single workflow: `cargo build`, `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check` on push/PR to main
- [ ] **Cargo.toml metadata** — `description`, `license = "MIT OR Apache-2.0"`, `keywords`, `categories`, `repository`, `readme` fields
- [ ] **.gitignore** — Exclude `target/`, `labs/openrouter-binary`, `labs/openrouter-cli-binary`, `.planning/`, build artifacts
- [ ] **Code cleanup** — Enough dead code removed and warnings resolved that `clippy -D warnings` passes
- [ ] **Example configs** — 2-3 clean, commented TOML configs: basic eBGP, iBGP with RR, dual-stack

### Add After Core Polish (v3.x)

- [ ] **GitHub Releases workflow** — Trigger on git tag; upload pre-built x86_64-linux binary
- [ ] **SECURITY.md** — Vulnerability reporting policy (given this is network infrastructure)
- [ ] **rustdoc cleanup** — `cargo doc --no-deps` passes without warnings

### Future Consideration (v4+)

- [ ] **`pub` API visibility audit** — If the project ever grows a library consumer
- [ ] **Comprehensive doc comments on all public items** — If crates.io publish becomes a goal
- [ ] **Multi-arch builds** — aarch64-linux if running on ARM servers becomes relevant

---

## Feature Prioritization Matrix

| Feature | Visibility Impact | Implementation Cost | Priority |
|---------|-------------------|---------------------|----------|
| README.md | HIGH — first thing any visitor sees | MEDIUM — need to write it, not just copy | P1 |
| LICENSE | HIGH — legal requirement, badge dependency | LOW — boilerplate | P1 |
| GitHub Actions CI | HIGH — CI badge is trust signal | MEDIUM — new infra, debug on first run | P1 |
| Cargo.toml metadata | MEDIUM — invisible until crates.io | LOW — field additions | P1 |
| .gitignore fix | HIGH — prevents embarrassing artifacts in repo | LOW — file edits | P1 |
| Code cleanup (clippy gate) | MEDIUM — gating CI quality | HIGH — may find real issues | P1 |
| CHANGELOG.md | MEDIUM — shows project history | MEDIUM — consolidation work | P1 |
| Example configs | MEDIUM — usability | LOW — derives from existing | P2 |
| Architecture diagram | MEDIUM — demonstrates design thinking | MEDIUM — ASCII art / Mermaid | P2 |
| GitHub Releases binary | LOW — convenience feature | MEDIUM — release workflow | P2 |
| SECURITY.md | LOW — compliance | LOW — boilerplate | P2 |
| rustdoc cleanup | LOW — secondary docs | LOW-MEDIUM — doc comment work | P3 |

**Priority key:**
- P1: Must have for v3.0 launch — repo is not publishable without these
- P2: Should have — adds professional polish, can be phased
- P3: Nice to have — future consideration

---

## Competitor Feature Analysis

Reference projects used to calibrate expectations:

| Feature | RustyBGP (osrg) | bgpd-rs (thepacketgeek) | Our Approach |
|---------|-----------------|-------------------------|--------------|
| README quality | Good — feature table, gRPC API docs, performance comparisons | Good — feature checklist, config examples, API demo | Target: add architecture diagram and getting-started path with Containerlab |
| CI badges | Present (GitHub Actions) | Present (GitHub Actions) | Match: CI badge + license badge |
| CHANGELOG | Not present | Not present | We WILL have one — 6 milestones of history to document |
| Releases | No published releases | No published releases | Target P2: at least one tagged release with binary |
| License | Apache-2.0 | MIT | MIT OR Apache-2.0 dual (Rust convention) |
| Example configs | TOML/YAML examples in README | TOML examples in README | Separate `examples/` directory with commented configs |
| crates.io | Not published | Published (bgpd-rs) | Not a goal — binary daemon, not a library |
| Containerlab | Not mentioned | Not mentioned | DIFFERENTIATOR — we have working multi-vendor labs |
| RFC compliance table | Implicit in code | Feature checklist | DIFFERENTIATOR — explicit RFC numbers, versions shipped, interop tested |

**Key differentiator: the Containerlab multi-vendor lab with FRR + BIRD interop is unique.**
Neither RustyBGP nor bgpd-rs document this level of real-world testing. The README should
lead with this as evidence of protocol correctness, not just claim it.

---

## Sources

- [RustyBGP GitHub](https://github.com/osrg/rustybgp) — reference for Rust BGP project presentation
- [bgpd-rs GitHub](https://github.com/thepacketgeek/bgpd-rs) — reference for bgp daemon README structure
- [Rust GitHub Template](https://rust-github.github.io/) — canonical Rust project boilerplate checklist
- [Luke MathWalker's GitHub Actions Rust Gist](https://gist.github.com/LukeMathWalker/5ae1107432ce283310c3e601fac915f3) — CI workflow patterns (dtolnay over actions-rs)
- [Publishing to crates.io — The Cargo Book](https://doc.rust-lang.org/cargo/reference/publishing.html) — Cargo.toml required fields
- [Packaging and distributing a Rust tool — CLI in Rust](https://rust-cli.github.io/book/tutorial/packaging.html) — binary distribution patterns
- [taiki-e/upload-rust-binary-action](https://github.com/taiki-e/upload-rust-binary-action) — GitHub Releases binary upload pattern

---
*Feature research for: OpenRouter v3.0 GitHub Publishing Readiness*
*Researched: 2026-03-28*
