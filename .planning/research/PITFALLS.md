# Pitfalls Research

**Domain:** GitHub publishing readiness — adding CI, packaging, documentation, and repo hygiene to an existing private Rust networking project
**Researched:** 2026-03-28
**Confidence:** HIGH (project structure inspected directly; tracked files audited via `git ls-files`; web research verified against cargo/GitHub documentation)

---

## Critical Pitfalls

### Pitfall 1: Compiled Binary Tracked in Git

**What goes wrong:**
`labs/openrouter-binary` (9 MB ELF binary) is currently tracked by git (`git ls-files` confirms it). When the repo goes public, GitHub will serve this binary to anyone who clones the repo. This is not a security issue, but it signals amateur practice, inflates repo size permanently (git history is immutable), and breaks the narrative that users should build from source or use GitHub Releases artifacts. Any future clone downloads 9 MB of stale binary before the user builds anything.

**Why it happens:**
The binary was placed in `labs/` alongside configuration files for Containerlab. The `.gitignore` only excludes `/target/` (the Rust build directory), not `labs/openrouter-binary`. When `git add .` was run, the binary was staged and committed without a deliberate decision.

**How to avoid:**
Before making the repo public:
1. Remove the binary from tracking: `git rm --cached labs/openrouter-binary labs/openrouter-cli-binary`
2. Add entries to `.gitignore`: `labs/openrouter-binary` and `labs/openrouter-cli-binary`
3. Update `labs/README.md` with instructions for how to produce the binary (`cargo build --release && cp target/release/openrouter labs/`)
4. Commit the `git rm --cached` and `.gitignore` changes before the repo goes public

The topology YAML files use `./openrouter-binary` as a bind mount path — this is correct and intentional. The binary itself does not belong in the repo; only the path reference in the topology file does.

**Warning signs:**
- `git ls-files labs/` shows binary files
- `git ls-files` reports a file ending in `-binary` with no extension
- `du -sh .git/objects/` is unexpectedly large (binary objects inflate pack files)

**Phase to address:**
Repo hygiene phase (first phase) — must be done before the repo is made public. Cannot be undone from history without a full rewrite.

---

### Pitfall 2: Hardcoded Password in Tracked Configuration File

**What goes wrong:**
`labs/openrouter-auth.toml` is tracked in git and contains `password = "secretpassword"` repeated three times for TCP-MD5 authentication tests. When the repo goes public, this password is visible to everyone who reads the file or browses the GitHub UI. While `secretpassword` is clearly a test credential and not a production secret, its presence trains bad habits and may trigger GitHub Secret Scanning alerts, which notifies project maintainers and creates noise. More importantly, it sets a bad example in a networking project that demonstrates security features.

**Why it happens:**
During development, the password was chosen for clarity and convenience. The lab topology uses it consistently across FRR and BIRD configuration files to test TCP-MD5 authentication. There was no automated secret-scanning step to catch this.

**How to avoid:**
Replace all occurrences of the hardcoded password in `labs/openrouter-auth.toml` with a clearly documented placeholder: `<your-md5-password>` or document it inline as `# Replace with your test password`. Add a comment at the top of the file explaining that this is a demo credential for local lab use. Verify no other lab configs (`labs/frr-auth/frr.conf`, `labs/bird-auth/bird.conf`) contain the same string in a way that looks like a real secret rather than a test value. GitHub Secret Scanning does not flag common test strings by default, but it is better to address this proactively.

**Warning signs:**
- `grep -r "password" labs/` finds values that look like real credentials
- Lab config files contain fixed strings used for authentication
- GitHub Secret Scanning alert fires after repo goes public

**Phase to address:**
Repo hygiene phase — change the credential to a documented placeholder before publishing. This should be audited alongside `.gitignore` changes.

---

### Pitfall 3: Entire `.planning/` Directory Is Tracked and Will Be Publicly Visible

**What goes wrong:**
`git ls-files | grep "^\.planning/"` returns 281 files — every planning artifact, milestone audit, phase plan, debug note, retrospective, and session log is tracked. When the repo goes public, all 281 files become publicly readable. This is not a security risk for this project but it is unexpected: most public Rust projects do not publish their internal development planning to GitHub. It clutters the repo tree, makes automated tooling (dependency scanners, code search) index non-code files, and may expose notes written for internal consumption (e.g., debug session logs from `SESSION-2026-03-20-v1.1-autonomous.md`).

**Why it happens:**
The `.planning/` directory was added to the repo as a convenient way to track project management artifacts alongside the code. With a private repo, there is no audience concern. The files were committed incrementally alongside feature work so removing them requires a decision, not just a `.gitignore` update.

**How to avoid:**
Three options in order of preference:
1. **Keep `.planning/` in the repo but add it to a `.gitignore` exception path and commit a cleaned snapshot**: This is the lowest-risk approach. Add `.planning/` to `.gitignore`, use `git rm -r --cached .planning/` to untrack all files, and commit the change. The files remain on disk for local use but no longer appear in the public repo. Future planning files are ignored automatically.
2. **Keep `.planning/` tracked but document it**: Add a note at the top of `README.md` and in `.planning/PROJECT.md` that these are internal planning artifacts. Many projects publish their process artifacts as a transparency feature.
3. **Rewrite git history**: Use `git filter-repo --path .planning/ --invert-paths` to remove `.planning/` from all historical commits. This produces a clean history but requires a force-push and invalidates any existing clones (the repo is currently private, so this is feasible).

Recommended: Option 1 is fastest and lowest risk. The planning files add no value to external contributors.

**Warning signs:**
- `git ls-files | grep "^\.planning/"` returns more than a handful of entries
- `.planning/config.json` contains workflow configuration that external users may misread as application config
- GitHub file browser shows `.planning/` as a top-level directory

**Phase to address:**
Repo hygiene phase — this decision must be made before the repo goes public. The choice determines whether to run `git rm -r --cached` or `git filter-repo`.

---

### Pitfall 4: GitHub Actions CI Will Fail on macOS and Windows Runners

**What goes wrong:**
This project uses Linux-specific APIs throughout: `rtnetlink` and `netlink-packet-route` for FIB sync, `libc::setsockopt` with `IP_RECVTTL`, `IP_MINTTL`, and `IPV6_MINHOPCOUNT` for GTSM and BFD, and `socket2` with TCP-MD5 socket options that are Linux-only (the `TCP_MD5SIG` socket option does not exist on macOS or Windows). If the CI workflow uses a standard Rust matrix with `ubuntu-latest`, `macos-latest`, and `windows-latest`, the macOS and Windows builds will fail at compile time with missing symbols or at test time with failed system calls.

This is an immediately visible failure when CI first runs. Public CI badges showing red are worse than no CI.

**Why it happens:**
The standard GitHub Actions Rust template from documentation and community examples uses a three-platform matrix as a best practice. For a generic library this is fine. For a Linux networking project that wraps Linux kernel interfaces, this is wrong.

**How to avoid:**
Restrict CI to `ubuntu-latest` only. This is the correct and honest approach for a Linux BGP router — it only runs on Linux, and the CI should reflect this. Document the Linux-only requirement in the README. If multi-platform testing is desired in the future, gate it behind `#[cfg(target_os = "linux")]` conditionals and use `cfg` attributes to skip Linux-specific tests on other platforms — but that is a significant refactor not warranted by v3.0.

The CI YAML should explicitly set:
```yaml
runs-on: ubuntu-latest
```
Not:
```yaml
strategy:
  matrix:
    os: [ubuntu-latest, macos-latest, windows-latest]
```

**Warning signs:**
- CI matrix includes `macos-latest` or `windows-latest`
- Build fails with `error[E0425]: cannot find function 'setsockopt'` or similar on non-Linux runners
- `rtnetlink` fails to compile on macOS with missing netlink header errors

**Phase to address:**
CI setup phase — the CI YAML must be Linux-only from the first commit. Getting CI green before any other work proceeds is the correct order.

---

### Pitfall 5: `cargo build` on CI Fails Without `protoc` Installed

**What goes wrong:**
`build.rs` calls `tonic_prost_build::configure().compile_protos(...)` which requires `protoc` (the Protocol Buffers compiler) to be installed on the system. The `ubuntu-latest` GitHub Actions runner does not have `protoc` pre-installed. The build will fail with:

```
error: failed to run custom build command for `openrouter`
...
Could not find `protoc`. If `protoc` is not installed, please download it from https://github.com/protocolbuffers/protobuf
```

This is the most common failure mode for Rust gRPC projects on CI. Every Tonic project hitting CI for the first time sees this error.

**Why it happens:**
`protoc` is not part of the Rust toolchain. It is a separate binary from the Protocol Buffers project. Local development machines often have it installed from a prior project or package manager install. CI runners start from a clean image.

**How to avoid:**
Add a `protoc` installation step before `cargo build` in the CI workflow:

```yaml
- name: Install protoc
  run: |
    sudo apt-get update -q
    sudo apt-get install -q -y protobuf-compiler
```

This installs from the Ubuntu package repository (current version as of Ubuntu 22.04 is protoc 3.12.x, which is sufficient for Tonic's generated code). Alternatively, use the `arduino/setup-protoc` action:

```yaml
- uses: arduino/setup-protoc@v3
  with:
    version: "25.x"
```

The `arduino/setup-protoc` approach installs the latest upstream protoc and is the more commonly recommended approach in the Tonic community.

**Warning signs:**
- CI workflow has `cargo build` or `cargo test` steps without a prior `protoc` installation step
- Local build works but CI build fails on the `build.rs` step
- Error message mentions `tonic_prost_build` or `compile_protos`

**Phase to address:**
CI setup phase — the `protoc` step must be added before `cargo build` in the workflow YAML, or the very first CI run will fail.

---

### Pitfall 6: `cargo publish` Dry Run Fails Due to Missing Cargo.toml Fields

**What goes wrong:**
The current `Cargo.toml` is missing fields required by crates.io: `description`, `license`, `repository`, `categories`, and `keywords`. Running `cargo publish --dry-run` will fail with:

```
error: failed to publish package `openrouter`
...
Caused by:
  missing field `description` in manifest
```

Even for a project that is not publishing to crates.io, the missing fields prevent `cargo install` from working cleanly from a GitHub URL (crates.io discovery aside, the metadata is used by users who find the repo). Missing `license` field is particularly important — without a SPDX identifier in `Cargo.toml` and a `LICENSE` file in the repo root, the project is legally "all rights reserved" by default, which discourages contributions.

**Why it happens:**
`cargo new` only generates a minimal `Cargo.toml` with `name`, `version`, and `edition`. The additional metadata fields are only required when publishing, so they are often deferred indefinitely. Internal projects never hit the crates.io validation gate.

**How to avoid:**
Before making the repo public, add to `Cargo.toml`:

```toml
[package]
name = "openrouter"
version = "0.1.0"
edition = "2021"
description = "A Rust BGP router implementing RFC 4271, MP-BGP, Graceful Restart, RPKI, Add-Path, and BGP security extensions"
license = "MIT OR Apache-2.0"
repository = "https://github.com/<username>/openrouter"
keywords = ["bgp", "networking", "router", "routing", "rpki"]
categories = ["network-programming", "command-line-utilities"]
readme = "README.md"
```

Create both `LICENSE-MIT` and `LICENSE-APACHE` files (or a combined `LICENSE` file). MIT OR Apache-2.0 is the standard for Rust projects and aligns with the Rust toolchain itself.

**Warning signs:**
- `cargo publish --dry-run` exits non-zero
- `Cargo.toml` has no `description`, `license`, or `repository` fields
- No `LICENSE` file exists in the repo root

**Phase to address:**
Cargo.toml polish phase — add metadata fields and license files as a dedicated phase deliverable, with `cargo publish --dry-run` as the verification step.

---

### Pitfall 7: CI Times Out or Burns Minutes Due to Missing Build Cache

**What goes wrong:**
This project has 382 tracked source files and dependencies including `tokio`, `tonic`, `prost`, `rtnetlink`, `reedline`, and `clap`. A cold `cargo build` from scratch on GitHub Actions takes 8–15 minutes. Without dependency caching, every CI run is a cold build. GitHub Actions provides 10 GB of cache storage and 10 minutes default timeout — a cold build may hit the timeout or consume the monthly free tier minutes rapidly if CI runs on every push.

**Why it happens:**
The standard `cargo test` step in CI documentation does not include caching. Caching is an optimization that developers add after experiencing slow CI, but it should be built in from the start.

**How to avoid:**
Use `Swatinem/rust-cache` as the first optimization step:

```yaml
- uses: Swatinem/rust-cache@v2
```

This action caches `~/.cargo/registry`, `~/.cargo/git`, and `./target` using a key derived from `Cargo.lock` and the OS. It handles cache invalidation correctly when dependencies change. Place it immediately after the `actions/checkout` and `rustup` setup steps, before any `cargo` command.

Do not use raw `actions/cache` with `./target` — the `./target` directory can exceed the 10 GB GitHub cache limit for a project with many dependencies, causing silent cache save failures.

**Warning signs:**
- CI workflow has no `Swatinem/rust-cache` or equivalent step
- CI runs take 10+ minutes consistently
- GitHub Actions cache storage is near 10 GB limit

**Phase to address:**
CI setup phase — add caching from the first CI commit. Measure CI time before and after to confirm the cache is working.

---

### Pitfall 8: Clippy Warnings Silently Pass Because `-D warnings` Is Missing

**What goes wrong:**
`cargo clippy` exits 0 even when there are warnings, unless the `-D warnings` flag is passed. A CI step of:

```yaml
- run: cargo clippy
```

will pass even if clippy emits 50 warnings. External contributors who run `cargo clippy -- -D warnings` locally will see failures that CI does not catch, creating inconsistency. The correct invocation is:

```yaml
- run: cargo clippy --all-targets -- -D warnings
```

The `--all-targets` flag ensures tests, examples, and benchmarks are also checked (not just the main binary and library).

**Why it happens:**
`cargo clippy` defaults to warning-level output (exit 0) for historical compatibility. The `-D warnings` flag is documented but not the default, so CI templates often omit it.

**How to avoid:**
Use `cargo clippy --all-targets -- -D warnings` in CI. Run this locally first and fix all existing warnings before adding CI — a project that has never run clippy with `-D warnings` will likely have accumulated suppressible warnings.

Check for existing `#[allow(...)]` attributes that may be suppressing real issues. The codebase currently has minimal suppressions (1 instance found in `src/`), so the surface area is small.

**Warning signs:**
- CI clippy step does not include `-- -D warnings`
- `cargo clippy -- -D warnings` locally shows warnings that CI does not report
- `#[allow(unused_imports)]` or similar suppressions scattered through the codebase hiding real issues

**Phase to address:**
CI setup phase — add `-D warnings` before CI is considered done. Run `cargo clippy --all-targets -- -D warnings` locally first to establish a clean baseline.

---

### Pitfall 9: README Assumes Lab Infrastructure That New Users Cannot Reproduce

**What goes wrong:**
The `labs/` directory contains 14 Containerlab topology files with references to `frrouting/frr:latest` Docker images and assumes `clab` is installed. If the README's "Getting Started" guide jumps to `clab deploy -t topology.clab.yml` without first explaining that Containerlab requires Linux kernel capabilities (`NET_ADMIN`, `SYS_MODULE`) and does not work in standard cloud VMs or Docker Desktop on macOS, new users hit opaque failures on their first run.

A networking project's primary audience (engineers who know BGP) will expect a lab setup guide. Engineers who are learning will be blocked by the lab prerequisites and have no path forward if the README only covers the lab.

**Why it happens:**
The developer wrote the lab scripts for their own environment (bare-metal Linux with Containerlab pre-installed). The README in `labs/README.md` covers the lab but the top-level README will be the entry point for most GitHub visitors.

**How to avoid:**
Structure the README with two distinct getting-started paths:
1. **Unit/integration tests only** (no special tooling beyond Rust + Linux): `cargo test --workspace` — this works on any Linux system including GitHub Codespaces, CI, and standard VMs.
2. **Full Containerlab lab** (requires Linux with Docker and Containerlab installed): `clab deploy -t labs/topology.clab.yml` — explicitly document the requirements and point to the Containerlab installation guide.

Document the Linux requirement at the top of the README with a `> [!NOTE]` callout: this router uses Linux netlink interfaces and only runs on Linux.

**Warning signs:**
- README has `clab deploy` as the first command in "Getting Started"
- No mention of Linux requirement in README
- No path for users who want to run unit tests without lab tooling
- Containerlab prerequisites are buried inside `labs/README.md` rather than the top-level README

**Phase to address:**
README phase — structure the getting-started section before publishing. Getting-started is the first thing reviewers read.

---

### Pitfall 10: `cargo fmt --check` Fails on CI Because Code Was Never Formatted

**What goes wrong:**
If the project was developed without enforcing `cargo fmt`, there will be formatting inconsistencies in the existing 27,500 LOC. Adding `cargo fmt --check` to CI will cause it to fail on the first run. The fix (running `cargo fmt` on the whole codebase) produces a large diff that obscures meaningful code changes in git history.

**Why it happens:**
`cargo fmt` is often run opportunistically ("I'll format this file before committing") rather than enforced globally. Over 29 phases, small inconsistencies accumulate. CI enforcement was not in place, so there was no gate.

**How to avoid:**
Run `cargo fmt --all` on the entire codebase as a single dedicated commit before adding the CI check. This creates a clear "formatting normalization" commit that is easy to exclude from `git blame` using `.git-blame-ignore-revs`. Then add the CI check:

```yaml
- run: cargo fmt --all -- --check
```

Commit the formatting normalization commit SHA to `.git-blame-ignore-revs` so that `git blame` continues to show meaningful authorship on lines that were only reformatted.

**Warning signs:**
- `cargo fmt --all -- --check` exits non-zero on the current codebase
- CI fmt check fails on the first run after being added
- Large reformatting diffs mixed with feature commits in git history

**Phase to address:**
Code cleanup phase — run `cargo fmt --all` as the first step of code cleanup, before any other changes, so the normalization commit is isolated.

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Skip `protoc` install in CI | Simpler workflow YAML | Every CI run fails at `cargo build`; no green badge | Never |
| CI matrix includes macOS/Windows | Appears "professional" | Build fails on first run due to Linux-specific syscalls; red badge is worse than no badge | Never for this project |
| Keep `.planning/` tracked publicly | No migration work | 281 internal artifacts in public repo; confuses contributors; indexes as project code | Acceptable only if explicitly documented as "this is how we build" |
| Skip `Swatinem/rust-cache` | One less CI step | 8-15 min CI runs; minutes burn through free tier | Never for a project this size |
| Clippy without `-D warnings` | CI stays green | Warnings accumulate undetected; clippy becomes decorative | Never |
| `cargo fmt` check without first normalizing | CI step exists | CI always fails; team ignores it | Never |
| Compiled binary in git | Quick lab startup for developer | 9 MB in every clone; binary becomes stale; signals poor practices to public audience | Never in a public repo |
| Missing `license` in Cargo.toml | No action required | Project is legally "all rights reserved"; discourages contributions; `cargo publish` fails | Never — add before going public |

---

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| GitHub Actions + `tonic-prost-build` | No `protoc` install step | Add `sudo apt-get install -y protobuf-compiler` before `cargo build` |
| GitHub Actions + Rust | Missing `actions/checkout` before `rustup` setup | Checkout first, then `dtolnay/rust-toolchain@stable`, then `Swatinem/rust-cache` |
| GitHub Actions + Containerlab | Running `clab` in CI requires `NET_ADMIN` capability | Do not run Containerlab in standard CI — use unit/integration tests only in CI; document Containerlab for local use |
| GitHub Releases + binary packaging | Building release binary on the CI runner's glibc version | Build on `ubuntu-22.04` (not `ubuntu-latest`) to target a stable glibc baseline; document minimum glibc requirement |
| `cargo install` from GitHub | Missing `repository` field in Cargo.toml | Add `repository = "https://github.com/user/openrouter"` to enable `cargo install --git` to work predictably |
| GitHub Secret Scanning | Hardcoded test passwords in config files | Replace with documented placeholders before repo goes public |
| `docs.rs` auto-documentation | Missing `lib` doc comment (crate-level `//!`) | Add `//! [description]` to `src/lib.rs` so docs.rs renders a useful landing page |

---

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| No dependency caching in CI | Every run rebuilds all dependencies from source | Use `Swatinem/rust-cache@v2` from day one | Immediately — first CI run takes 10-15 min |
| `cargo test` without `--workspace` | Integration tests in separate crates are not run | Use `cargo test --workspace` | When integration tests are added outside the main crate |
| Large git objects from binary files | `git clone` is slow; `git push` hangs | Never commit compiled artifacts; use `.gitignore` or `git rm --cached` | Any time a binary exceeds ~1 MB in git history |

---

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| Hardcoded test password in tracked config file | GitHub Secret Scanning alert; sets bad example for security project | Replace with placeholder `<md5-test-password>` before repo goes public |
| Planning artifacts with internal notes publicly visible | No security risk, but may contain unfinished thinking or wrong assumptions stated as fact | Remove from tracking with `git rm -r --cached .planning/` |
| No `LICENSE` file | All rights reserved by default; legal blocker for users and contributors | Add `LICENSE-MIT` and `LICENSE-APACHE` files; add `license = "MIT OR Apache-2.0"` to Cargo.toml |
| Binary committed to git with `chmod +x` | Executable binary served directly from GitHub could be downloaded and run by trusting users (no signature) | Remove binary from git; publish only via GitHub Releases with checksums |

---

## "Looks Done But Isn't" Checklist

- [ ] **Repo hygiene:** `git ls-files labs/` shows no binary files. `labs/openrouter-binary` is in `.gitignore` and untracked.
- [ ] **Repo hygiene:** `grep -r "password" labs/` shows no hardcoded credential values — only comments or placeholders.
- [ ] **Planning artifacts:** `.planning/` is either removed from tracking (`git ls-files | grep "^\.planning/"` returns nothing) or its presence is explicitly documented in the README.
- [ ] **License:** `LICENSE-MIT` and/or `LICENSE-APACHE` files exist in the repo root. `Cargo.toml` has `license = "MIT OR Apache-2.0"`.
- [ ] **Cargo.toml metadata:** `cargo publish --dry-run` exits 0. Fields `description`, `license`, `repository`, `keywords`, and `categories` are populated.
- [ ] **CI basics:** `.github/workflows/ci.yml` exists with at minimum: `cargo build`, `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`.
- [ ] **CI Linux-only:** CI matrix does not include `macos-latest` or `windows-latest`. `runs-on: ubuntu-latest` only.
- [ ] **CI protoc:** Workflow installs `protobuf-compiler` (or uses `arduino/setup-protoc`) before `cargo build`.
- [ ] **CI cache:** Workflow uses `Swatinem/rust-cache@v2`. CI run time is under 5 minutes on a warm cache.
- [ ] **CI green:** First CI run on `main` is green (no red badges at launch time).
- [ ] **Formatting:** `cargo fmt --all -- --check` exits 0 on the current codebase. A normalization commit exists before the CI check was added.
- [ ] **Clippy clean:** `cargo clippy --all-targets -- -D warnings` exits 0 with no suppressions hiding real issues.
- [ ] **README:** Top-level README exists with: what it is, Linux-only requirement, `cargo build` getting-started path (no Containerlab required), feature matrix, Containerlab lab section (separate from quick-start).
- [ ] **docs.rs:** `src/lib.rs` has a `//!` crate-level doc comment describing what the crate is.

---

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| Compiled binary tracked in git | LOW (repo is still private) | `git rm --cached labs/openrouter-binary`, update `.gitignore`, commit before going public |
| Binary committed to public repo | HIGH | `git filter-repo --path labs/openrouter-binary --invert-paths`; force-push; invalidate all existing forks/clones |
| Hardcoded password in public repo | MEDIUM | Rotate the credential immediately (it's a test secret, so low severity); replace in file; commit; optionally rewrite history with `git filter-repo` |
| CI fails on first run (wrong matrix) | LOW | Edit workflow YAML to remove macOS/Windows matrix; CI passes on next push |
| CI fails due to missing protoc | LOW | Add `protoc` install step to workflow YAML; push fix |
| `cargo fmt --check` fails in CI | MEDIUM | Run `cargo fmt --all` locally; commit as "style: normalize formatting"; add commit SHA to `.git-blame-ignore-revs` |
| Missing license causes legal concern | LOW | Add LICENSE files and Cargo.toml field; push; no history rewrite needed |

---

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| Compiled binary in git | Repo hygiene phase | `git ls-files labs/` shows no binaries |
| Hardcoded password in tracked file | Repo hygiene phase | `grep -r "password" labs/` shows only comments/placeholders |
| `.planning/` publicly visible | Repo hygiene phase | `git ls-files \| grep "^\.planning/"` returns nothing (or is documented) |
| Missing license | Cargo.toml polish phase | `ls LICENSE*` shows license files; `cargo publish --dry-run` exits 0 |
| Missing Cargo.toml metadata | Cargo.toml polish phase | `cargo publish --dry-run` exits 0 |
| CI fails on macOS/Windows | CI setup phase | Workflow YAML has `runs-on: ubuntu-latest` only; CI is green |
| CI fails due to missing protoc | CI setup phase | CI runs `cargo build` successfully without manual intervention |
| Slow CI without cache | CI setup phase | CI warm run completes under 5 minutes |
| Clippy without `-D warnings` | CI setup phase | `cargo clippy --all-targets -- -D warnings` is in workflow and exits 0 |
| `cargo fmt` check without normalization | Code cleanup phase | `cargo fmt --all -- --check` exits 0; normalization commit predates CI check |
| README assumes lab prerequisites | README phase | README has two getting-started paths; Linux requirement is documented prominently |

---

## Sources

- Direct codebase inspection: `git ls-files`, `labs/openrouter-auth.toml`, `build.rs`, `Cargo.toml`, `.gitignore`, `src/gtsm.rs`, `src/fib/netlink.rs` (HIGH — actual state of the tracked repository)
- [Cargo — Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html) (HIGH — required fields, `cargo publish --dry-run` behavior)
- [Cargo — The Manifest Format](https://doc.rust-lang.org/cargo/reference/manifest.html) (HIGH — `license`, `description`, `categories`, `keywords` field requirements)
- [Cargo Issue #9398 — Sensitive information in dirty working tree during publish](https://github.com/rust-lang/cargo/issues/9398) (HIGH — untracked files included by `cargo publish --allow-dirty`)
- [GitHub Docs — Removing sensitive data from a repository](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository) (HIGH — `git filter-repo` approach, cost of history rewrite after public exposure)
- [shift.click — GitHub Actions recipes for Rust](https://shift.click/blog/github-actions-rust/) (MEDIUM — clippy `-D warnings`, fmt check, build matrix guidance)
- [InfinyOn — GitHub Actions best practices for Rust projects](https://infinyon.com/blog/2021/04/github-actions-best-practices/) (MEDIUM — caching, matrix optimization, step ordering)
- [Swatinem/rust-cache GitHub Action](https://github.com/Swatinem/rust-cache) (HIGH — de facto standard Rust cache action, cache key strategy)
- [arduino/setup-protoc GitHub Action](https://github.com/arduino/setup-protoc) (MEDIUM — standard approach for installing protoc in CI for Tonic/prost projects)
- [rust-netlink/rtnetlink — Linux-only nature confirmed](https://github.com/rust-netlink/rtnetlink) (HIGH — confirms rtnetlink is Linux-specific, makes macOS/Windows CI non-viable)
- [Depot — Fast Rust Builds with sccache and GitHub Actions](https://depot.dev/blog/sccache-in-github-actions) (MEDIUM — cache limits, why `Swatinem/rust-cache` is preferred over raw `actions/cache`)

---

*Pitfalls research for: OpenRouter v3.0 — GitHub publishing readiness (CI, packaging, repo hygiene, documentation)*
*Researched: 2026-03-28*
