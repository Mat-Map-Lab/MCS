---
name: mcs-format
description: "Use when committing code, when the pre-commit hook or the Format CI job complains, or when changing formatting rules: rustfmt, Prettier, npm run format, .githooks."
---

# Formatting

Rust is formatted by rustfmt (`src-tauri/rustfmt.toml`), TS / TSX / JS / MJS by Prettier
(`.prettierrc.json`, `.prettierignore`); both at 160 columns. Everything else (Markdown, YAML,
JSON, CSS) is not formatted by a tool. `scripts/format.mjs` runs both, one whole file at a time.

## Only the files you change
The repository isn't formatted yet. It catches up file by file: a file is formatted, whole,
when a commit changes it. Rarely edited code is reformatted later in one go (`--all`), not now.
- Never reformat files your change doesn't otherwise touch, and never run `--all` or
  `cargo fmt` on the workspace unless the user asks: it rewrites thousands of lines and
  conflicts with every open PR. `cargo fmt` on one crate is the same mistake.
- A file's first formatting can bury a small change. When the real change is small and the
  file isn't formatted yet, format it first and commit that alone ("Format <file>"), then make
  the change, so the reviewer sees each on its own.
- `src/core/generated/` is never formatted (`npm run check:contract` compares it byte for byte).

## What enforces it
- **Pre-commit hook** (`.githooks/pre-commit`, installed by `npm install` through the
  `prepare` script, `scripts/install-hooks.mjs`): formats the staged files and stages the
  result. A partly staged file is only checked (formatting it would stage the rest): stage it
  whole, or format it and stage again. Don't bypass it with `--no-verify` unless the user asks.
- **CI** (`.github/workflows/check.yml`, job Format): checks the files the PR changes.
  Advisory for now: it is not in `npm run check` nor required by the `check` job. When it
  fails, run `npm run format` and push the result.

## Commands
- `npm run format`: files changed against origin/main, committed or not.
- `npm run format -- <files…>`: those files. `--check`: report, don't write.
- rustfmt missing: `rustup component add rustfmt` (the script skips Rust with a warning).

## Changing the rules
A new option or width changes how every file formats: change `.prettierrc.json` and
`src-tauri/rustfmt.toml` together (same width), and say in the PR that touched files will
reformat. A new file type to format goes in `PRETTIER_EXT` in `scripts/format.mjs`.
