# Stack Research

**Domain:** GitHub Publishing Readiness — CI/CD, binary releases, documentation, code quality, and packaging for an existing Rust networking project
**Researched:** 2026-03-28
**Confidence:** HIGH

---

## Context: What Already Exists

This milestone adds tooling around the project, not new Rust dependencies. The existing Cargo.toml
is locked and correct. Do not version-bump or remove anything below.

| Existing Crate | Version | Current Use |
|---------------|---------|-------------|
| `tokio` | 1 | Async runtime |
| `tonic` / `prost` | 0.14 | gRPC |
| `reedline` | 0.46 | Interactive CLI |
| `clap` | 4 | Binary argument parsing |
| `tracing` / `tracing-subscriber` | 0.1 / 0.3 | Structured logging |
| `serde` / `toml` | 1 / 0.8 | Config serialization |
| `thiserror` / `anyhow` | 2 / 1 | Error types |

**No new `[dependencies]` or `[dev-dependencies]` are added in v3.0.** All additions in this
milestone are CI/CD tooling, Cargo.toml metadata fields, and GitHub workflow files.

---

## Recommended Stack

### Core Technologies — GitHub Actions Workflows

| Technology | Version | Purpose | Why Recommended |
|------------|---------|---------|-----------------|
| `actions/checkout` | v6 | Checkout repository in all workflows | Latest major version (v6.0.2 released Jan 2025). v4 is still widely used but v6 is current. |
| `dtolnay/rust-toolchain` | `@stable` | Install Rust toolchain with specific components | Maintained by David Tolnay (core Rust team). Replacement for the abandoned `actions-rs/toolchain`. Supports `components: rustfmt, clippy`. The `@stable` channel pin keeps CI on current stable without manual version bumps. |
| `Swatinem/rust-cache` | v2 | Cache `~/.cargo` registry and `./target` across runs | The standard Rust CI caching action. Caches by job ID + Cargo.lock hash + toolchain hash. Reduces CI times from ~5 min cold to ~1 min warm for a project of this size. Required — without it, every CI run rebuilds all 30+ dependencies. |
| `taiki-e/upload-rust-binary-action` | v1 | Build and upload release binaries to GitHub Releases | The canonical action for Rust binary releases. Handles cross-compilation via `cross` or `cargo-zigbuild`, creates tarballs, and uploads to a GitHub Release. Maintained and actively used by major Rust projects. Simpler than `cargo-dist` for a project not publishing to crates.io. |

### Supporting Toolchain Components — cargo subcommands

| Tool | Install Method | Purpose | Why |
|------|---------------|---------|-----|
| `cargo clippy` | Bundled with Rust (rustup component) | Static analysis, catch common mistakes | Already in the project's workflow implicitly. Make it explicit in CI with `-- -D warnings` to fail on any warning. For a networking/protocol project, clippy catches real bugs: integer overflow paths, unused Results, incorrect bit operations. |
| `cargo fmt` | Bundled with Rust (rustup component) | Code formatting enforcement | Run as `cargo fmt --all -- --check` in CI. Eliminates formatting debate in code review. |
| `cargo test` | Bundled with Rust | Unit and integration test runner | 734 existing tests. Run as `cargo test --all-targets` in CI to cover lib tests, binary tests, and integration tests. |
| `cargo doc` | Bundled with Rust | API documentation generation | Run `cargo doc --no-deps --document-private-items` to verify all public items are documented. The `--no-deps` flag skips dependency docs (important for build time). |
| `cargo audit` | `taiki-e/install-action` or `actions-rust-lang/audit` | Advisory database check for known vulnerabilities | RustSec advisory database catches CVEs in transitive dependencies. A networking project handling untrusted BGP data has real supply chain risk. Run on a weekly schedule, not every push. |
| `cargo deny` | `EmbarkStudios/cargo-deny-action` | License compliance and duplicate dependency detection | Checks license compatibility (MIT/Apache-2.0 dual license means dependency licenses must be compatible), detects duplicate versions of the same crate, and can mirror cargo-audit's advisory checks. Run on CI push. |

### Cargo.toml Metadata Fields to Add

| Field | Value | Why |
|-------|-------|-----|
| `description` | `"RFC-compliant BGP-4 router in Rust — dual-stack, RPKI, Graceful Restart, Add-Path"` | Required for crates.io; shown in GitHub repository search results even if not publishing. Short, plain text. |
| `license` | `"MIT OR Apache-2.0"` | Rust ecosystem standard dual license. SPDX expression format. Apache-2.0 provides patent protection; MIT provides maximum permissibility. Both are required by crates.io. |
| `repository` | `"https://github.com/USER/openrouter"` | Links the crate to the source. Shown in crates.io if ever published. |
| `readme` | `"README.md"` | Points crates.io (and GitHub) to the README. Auto-detected but explicit is better. |
| `keywords` | `["bgp", "networking", "routing", "rpki", "router"]` | Max 5, max 20 chars each, alphanumeric start. These drive crates.io search. |
| `categories` | `["network-programming", "command-line-utilities"]` | Must match crates.io category slugs exactly. `network-programming` is the correct slug for a network protocol implementation. |
| `rust-version` | `"1.75"` | Documents MSRV. Rust 1.75 stabilized `async fn in traits` which this project likely relies on indirectly via `tonic`. Setting this prevents users from hitting confusing compile errors on old toolchains. |

### Binary Release Configuration

| Concern | Recommendation | Why |
|---------|---------------|-----|
| Target platform | `x86_64-unknown-linux-gnu` | The project uses `libc::setsockopt`, `rtnetlink`, and `netlink-packet-route` — all Linux-specific. macOS and Windows builds are not meaningful for a BGP router that uses Linux netlink. Do not waste CI minutes cross-compiling to non-Linux targets. |
| Static linking | `x86_64-unknown-linux-musl` as optional secondary | musl produces fully static binaries with no glibc dependency, which is better for distribution to servers with older glibc. However, `rtnetlink` and `socket2` work fine with glibc targets. Ship gnu as primary, musl as secondary only if needed. |
| Binaries to release | Both `openrouter` and `openrouter-cli` | Both `[[bin]]` entries in Cargo.toml should appear in releases. The daemon and the CLI are separate deployment artifacts. |
| Release trigger | Git tag push matching `v*.*.*` | Conventional. Tag `v3.0.0` triggers the release workflow. |
| Archive format | `.tar.gz` for Linux | `taiki-e/upload-rust-binary-action` produces tarballs by default. Acceptable for Linux tooling. |

### Release Profile Configuration

Add to `Cargo.toml` to reduce binary size for releases:

```toml
[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
```

`lto = true` enables link-time optimization — produces smaller, faster binaries at the cost of
longer compile time. `codegen-units = 1` maximizes optimization (slower compile). `strip = true`
removes debug symbols from the release binary. None of these affect correctness.

### Repo Hygiene Files

| File | Purpose | Notes |
|------|---------|-------|
| `.gitignore` | Exclude build artifacts, editor files, sensitive configs | Must exclude: `target/`, `Cargo.lock` (optional for binaries — actually keep it for reproducibility), `*.pem`, `*.key`, any auth test config with real keys |
| `LICENSE-MIT` | MIT license text | Required alongside `LICENSE-APACHE` for dual license. MIT is ~20 lines. |
| `LICENSE-APACHE` | Apache 2.0 license text | Apache 2.0 is the longer file. Both must exist for dual-license to be valid. |
| `CHANGELOG.md` | Consolidated release history | Consolidate from 6 milestones. Use Keep a Changelog format. One entry per shipped version: v1.0 through v2.3. |
| `rust-toolchain.toml` | Pin CI and local dev to same toolchain | `[toolchain]` with `channel = "stable"`. Ensures consistent behavior across CI and contributor machines. |

---

## Development Tools

### CI Workflow Structure

Three separate workflow files — keep concerns separated:

| Workflow File | Trigger | Jobs |
|--------------|---------|------|
| `.github/workflows/ci.yml` | `push` to `main`, `pull_request` | fmt-check, clippy, test |
| `.github/workflows/release.yml` | `push` tag `v*.*.*` | build-binaries, upload-to-release |
| `.github/workflows/audit.yml` | Weekly schedule + push to `main` | cargo-audit or cargo-deny |

### ci.yml Job Structure

```yaml
jobs:
  fmt:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt
      - run: cargo fmt --all -- --check

  clippy:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: clippy
      - uses: Swatinem/rust-cache@v2
      - run: cargo clippy --all-targets -- -D warnings

  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - uses: dtolnay/rust-toolchain@stable
      - uses: Swatinem/rust-cache@v2
      - run: cargo test --all-targets
```

**Why three separate jobs instead of one:** If fmt fails, you see it immediately without waiting
for the 5-minute test run. Parallel jobs give faster feedback. The cache is shared across jobs
via Swatinem/rust-cache's shared-key mechanism.

### release.yml Job Structure

```yaml
on:
  push:
    tags: ["v*.*.*"]

jobs:
  build-binaries:
    strategy:
      matrix:
        include:
          - target: x86_64-unknown-linux-gnu
            os: ubuntu-latest
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v6
      - uses: dtolnay/rust-toolchain@stable
      - uses: taiki-e/upload-rust-binary-action@v1
        with:
          bin: openrouter,openrouter-cli
          target: ${{ matrix.target }}
          token: ${{ secrets.GITHUB_TOKEN }}
```

### Clippy Configuration

Use a `.clippy.toml` or `#![allow(...)]` attributes in `lib.rs` / `main.rs` for project-wide
allows. Do NOT use `RUSTFLAGS=-Dwarnings` in the environment — this breaks `build.rs` compilation
on some platforms and is less precise than per-lint control.

Run clippy as: `cargo clippy --all-targets -- -D warnings -A clippy::too_many_arguments`

For a networking/protocol codebase, these allows are commonly needed:
- `clippy::too_many_arguments` — BGP state machine functions legitimately have many params
- `clippy::module_name_repetitions` — `bgp::BgpSession` naming is idiomatic despite repetition

---

## What NOT to Add

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| `cargo-dist` | cargo-dist is designed for crates published to crates.io with installer scripts (shell, npm, MSI). This project is not publishing to crates.io and does not need shell installer scripts — it's Linux-only system software. cargo-dist adds a `[workspace.metadata.dist]` config block and generates complex multi-job CI that's harder to understand and maintain. | `taiki-e/upload-rust-binary-action` — simpler, more transparent, does exactly what's needed |
| `cargo-release` | cargo-release automates version bumping, changelog updates, and crates.io publishing. Unnecessary complexity for a project doing manual version management and not publishing to crates.io. | Manual version bump in Cargo.toml + git tag push to trigger release workflow |
| `actions-rs/*` actions | The entire `actions-rs` organization is unmaintained as of 2022. `actions-rs/toolchain`, `actions-rs/cargo`, `actions-rs/clippy-check` are all abandoned with known bugs. Many blog posts still reference them. | `dtolnay/rust-toolchain` (toolchain), direct `cargo` commands (cargo), Swatinem/rust-cache (caching) |
| `actions/cache` directly | The low-level cache action requires manual cache key construction and doesn't understand Cargo's cache structure. You'll get wrong cache invalidation. | `Swatinem/rust-cache@v2` — it knows exactly what to cache and how to key it |
| `cargo-nextest` | nextest is faster than `cargo test` but requires changes to how test output is consumed and adds CI setup complexity. The project has 734 tests that run in under 2 minutes already. The improvement doesn't justify the added CI configuration. | `cargo test --all-targets` |
| `tarpaulin` / `llvm-cov` for code coverage | Coverage tooling adds significant CI time (2-3x longer test run), requires additional CI setup, and the metrics are less useful for a protocol implementation where the most important property is "does it interop with FRR" not "line coverage". | Focus CI on correctness (clippy + test) not coverage metrics |
| macOS / Windows release targets | The project uses Linux-specific APIs: `rtnetlink`, `netlink-packet-route`, `libc::IP_MINTTL`, `libc::TCP_MD5SIG`. Building for macOS or Windows will fail or produce a non-functional binary. | Linux-only release target |
| `git-cliff` | git-cliff generates changelogs from conventional commit messages. This project has 6 shipped milestones with detailed planning docs but commit messages that don't follow conventional commits format. The CHANGELOG.md should be written manually from the milestone docs — it will be higher quality. | Manual CHANGELOG.md written from .planning/milestones/ documents |
| `cargo-msrv` verification job | Adding an MSRV verification CI job doubles the CI matrix size and takes extra minutes. The declared `rust-version` in Cargo.toml is documentation for users, not something that needs to be CI-verified for this project. | Declare `rust-version` in Cargo.toml as documentation only |
| `.github/CODEOWNERS` | Unnecessary for a solo/small team project. Adds friction to contributions without benefit. | Skip |
| Dependabot for Cargo | Dependabot creates PRs for every dependency version bump. For a project in active development with pinned, tested dependencies, this creates noise and merge conflicts. The `cargo audit` job already catches security-relevant updates. | `cargo audit` on weekly schedule |

---

## Alternatives Considered

| Recommended | Alternative | When to Use Alternative |
|-------------|-------------|------------------------|
| `dtolnay/rust-toolchain@stable` | `actions-rs/toolchain@v1` | Never — actions-rs is abandoned. |
| `Swatinem/rust-cache@v2` | `actions/cache` with manual Rust key construction | Use `actions/cache` only if you need cache backends other than GitHub's (e.g., S3, Buildjet) and Swatinem doesn't support them. |
| `taiki-e/upload-rust-binary-action@v1` | `cargo-dist` | Use cargo-dist if you want shell/npm/MSI installers AND are publishing to crates.io. For Linux system software with GitHub Release tarballs only, upload-rust-binary-action is simpler. |
| `cargo audit` via `actions-rust-lang/audit` | `cargo deny` for advisory checks | Use cargo-deny if you also want license compliance checks and duplicate dependency detection (it does all three). Use cargo-audit alone if you only care about CVEs and want minimal config. For this project, either works — cargo-deny is recommended because it covers licenses too (relevant for a dual-licensed project). |
| Manual CHANGELOG.md | `git-cliff` automated changelog | Use git-cliff if your commit history follows conventional commits format strictly. For a project with descriptive but non-conventional commit messages, manual is better quality. |
| `x86_64-unknown-linux-gnu` release target | `x86_64-unknown-linux-musl` | Use musl if distributing to systems with very old glibc or building container images FROM scratch. For users who will run openrouter on a normal Linux server, gnu is fine. |

---

## Version Compatibility

| Component | Compatible With | Notes |
|-----------|-----------------|-------|
| `dtolnay/rust-toolchain@stable` | Rust stable current (1.8x) | Tracks stable channel. The project uses Rust 2021 edition, fully compatible with any stable ≥ 1.56. |
| `Swatinem/rust-cache@v2` | GitHub Actions ubuntu-latest | Cache keys automatically incorporate Cargo.lock hash. Adding dependencies invalidates cache automatically. |
| `taiki-e/upload-rust-binary-action@v1` | `x86_64-unknown-linux-gnu` via native runner | No cross-compilation tooling needed for Linux-only release. Uses `cargo build --release` natively on ubuntu-latest runner. |
| `cargo clippy -- -D warnings` | Rust stable | Clippy ships with rustup stable. The `-D warnings` flag makes new clippy lints in stable releases fail CI — acceptable because the project should be kept clean. |
| `[profile.release] strip = true` | Rust 1.59+ (stabilized) | The project targets Rust 2021 edition (1.56+), but `strip` in Cargo.toml requires 1.59. Set `rust-version = "1.75"` to document a safe MSRV above this. |

---

## Integration Points with Existing Code

### Cargo.toml Changes

```toml
[package]
name = "openrouter"
version = "3.0.0"          # bump from 0.1.0
edition = "2021"
description = "RFC-compliant BGP-4 router in Rust — dual-stack, RPKI, Graceful Restart, Add-Path"
license = "MIT OR Apache-2.0"
repository = "https://github.com/USER/openrouter"
readme = "README.md"
keywords = ["bgp", "networking", "routing", "rpki", "router"]
categories = ["network-programming", "command-line-utilities"]
rust-version = "1.75"

# Release profile for distributed binaries
[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
```

No `[dependencies]` changes.

### rust-toolchain.toml (New File, Repo Root)

```toml
[toolchain]
channel = "stable"
```

This ensures contributors and CI use the same channel. No version pinning beyond "stable" —
pinning to a specific version (e.g., `1.84.0`) adds maintenance overhead with no benefit for a
binary project not publishing to crates.io.

### .gitignore Additions

Ensure these are excluded:
```
/target/
labs/openrouter-binary
labs/openrouter-cli-binary
*.pem
*.key
*.pfx
```

The `labs/openrouter-binary` and `labs/openrouter-cli-binary` entries exist in the current repo
(visible in git status) — these are compiled binaries checked into the repo that must not be
published to GitHub.

---

## Sources

- [dtolnay/rust-toolchain README](https://github.com/dtolnay/rust-toolchain/blob/master/README.md) — inputs, usage patterns confirmed (HIGH confidence)
- [Swatinem/rust-cache README](https://github.com/Swatinem/rust-cache/blob/master/README.md) — v2 current, cache key strategy, 10GB limit (HIGH confidence)
- [taiki-e/upload-rust-binary-action](https://github.com/taiki-e/upload-rust-binary-action) — supported targets, configuration options, @v1 tag (HIGH confidence)
- [actions/checkout releases](https://github.com/actions/checkout/releases) — v6.0.2 is current major version (HIGH confidence)
- [cargo-dist quickstart](https://axodotdev.github.io/cargo-dist/book/quickstart/rust.html) — crates.io publishing is optional; ruled out for this use case (HIGH confidence)
- [Cargo manifest reference](https://doc.rust-lang.org/cargo/reference/manifest.html) — metadata fields, SPDX license format, categories slug requirement (HIGH confidence — official docs)
- [RustSec advisory database](https://rustsec.org/) — cargo-audit advisory source (HIGH confidence)
- [actions-rust-lang/audit](https://github.com/actions-rust-lang/audit) — maintained GitHub Action for cargo-audit in CI (HIGH confidence)
- [EmbarkStudios/cargo-deny-action](https://github.com/EmbarkStudios/cargo-deny-action) — cargo-deny GitHub Action (HIGH confidence)
- [LukeMathWalker Rust CI gist](https://gist.github.com/LukeMathWalker/5ae1107432ce283310c3e601fac915f3) — modern Rust CI pattern without actions-rs (MEDIUM confidence — community resource)

---

*Stack research for: v3.0 GitHub Publishing Readiness additions to OpenRouter*
*Researched: 2026-03-28*
