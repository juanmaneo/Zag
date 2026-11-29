# Agent notes

Rules for any agent (Zed, CLI, or human-scripted) working in this repo.

## Git policy (hard rule)

- **Always commit** completed work. Keep the working tree clean; don't leave
  finished changes uncommitted at the end of a task.
- **NEVER push.** Do not run `git push` against any remote, for any branch,
  ever. This includes:
  - the `zag` repo itself (`trunk` or any branch),
  - the `vendor/rust` submodule,
  - any fork used to prepare upstream rustc PRs.

  Opening upstream PRs is a deliberate human action. Prepare commits and
  format-patches (`patches/`); the human pushes and opens the PR.

## Conventions

- All logic lives in `lib.rs`; `src/main.rs` files are thin wrappers and are
  excluded from coverage. Keep this split.
- `cargo xtask ci` must pass before committing: rustfmt, clippy
  `-D warnings`, and 100% coverage (lines/regions/functions) via
  cargo-llvm-cov.
- Shell out to `git` and `x.py`; do not reimplement them.
- Repo root detection walks up until it finds `vendor/rust`.
- Nightly is pinned at the repo root (`rust-toolchain.toml`); per-experiment
  pins override it inside `experiments/<idea>/`.
