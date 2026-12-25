---
name: mcs-format
description: "Use when committing code, when the pre-commit hook or a formatting check in CI complains, or when changing formatting rules: rustfmt, scripts/format.mjs, .githooks."
---

# Formatting

Rust is formatted by rustfmt (`rustfmt.toml`: 160 columns). Nothing formats other files: keep to the
style around your change. Line endings are LF everywhere (`.gitattributes`, `.editorconfig`,
`newline_style` in `rustfmt.toml`).

## Only the files you change
- The app (`src/`, `tests/`, `examples/`) is formatted throughout: `cargo fmt -p mcs`.
- The library crates in `crates/` aren't all yet: a file is formatted, whole, when a commit changes
  it. Never run plain `cargo fmt`, `cargo fmt --all` or `node scripts/format.mjs --all` unless the user
  asks: it rewrites thousands of lines and conflicts with every open PR.
- When the real change is small and the file isn't formatted yet, commit the formatting alone first
  ("Format <file>"), so the reviewer sees each on its own.

## Commands
- `node scripts/format.mjs`: the Rust files changed against origin/main, committed or not.
- `node scripts/format.mjs <files…>`: those. `--check`: report, don't write.
- rustfmt missing: `rustup component add rustfmt` (the script skips Rust with a warning).

## What enforces it
- **Pre-commit hook** (`.githooks/pre-commit`; on once `git config core.hooksPath .githooks` was run in
  the checkout): formats the staged files and stages the result. A partly staged file is only
  checked: stage it whole, or format it and stage again. No `--no-verify` unless the user asks.
- **CI** (`.github/workflows/check.yml`, job Rust): `cargo fmt -p mcs --check`. The library crates are
  not checked there, only by the hook.
