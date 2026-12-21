---
name: mcs-format
description: "Use when committing code, when the pre-commit hook or the Format CI job complains, or when changing formatting rules: rustfmt, Prettier, npm run format, .githooks."
---

# Formatting

Rust is formatted by rustfmt (`src-tauri/rustfmt.toml`), every type Prettier knows (TS, JS, CSS,
JSON, YAML, HTML, Markdown) by Prettier (`.prettierrc.json`); both at 160 columns.
`scripts/format.mjs` runs both, one whole file at a time.
Line endings are LF everywhere: `.gitattributes` (`eol=lf`, whatever `core.autocrlf` says),
`.editorconfig`, Prettier's `endOfLine` and rustfmt's `newline_style`; keep the four in step.

## Only the files you change
The repository isn't formatted yet. It catches up file by file: a file is formatted, whole,
when a commit changes it. Rarely edited code is reformatted later in one go (`--all`), not now.
- Never reformat files your change doesn't otherwise touch, and never run `--all` or
  `cargo fmt` on the workspace unless the user asks: it rewrites thousands of lines and
  conflicts with every open PR. `cargo fmt` on one crate is the same mistake.
- A file's first formatting can bury a small change. When the real change is small and the
  file isn't formatted yet, format it first and commit that alone ("Format <file>"), then make
  the change, so the reviewer sees each on its own.
- `.prettierignore` leaves out what must not change: generated files (`src/core/generated/`,
  lock files), frozen test data, and the agent Markdown (AGENTS.md, CLAUDE.md, `.agents/`):
  Prettier pads tables, which breaks `npm run check:agents`' size limits.

## What enforces it
- **Pre-commit hook** (`.githooks/pre-commit`, installed by `npm install` through the
  `prepare` script, `scripts/install-hooks.mjs`): formats the staged files and stages the
  result. A partly staged file is only checked (formatting it would stage the rest): stage it
  whole, or format it and stage again. Don't bypass it with `--no-verify` unless the user asks.
- **CI** (`.github/workflows/check.yml`, job Format, required through `check`): checks the
  files the PR changes; `npm run check:format` does the same locally. When it fails, run
  `npm run format` and push the result.

## Commands
- `npm run format`: files changed against origin/main, committed or not.
- `npm run format -- <files…>`: those files. `--check`: report, don't write.
- rustfmt missing: `rustup component add rustfmt` (the script skips Rust with a warning).

## Changing the rules
A new option or width changes how every file formats: change `.prettierrc.json` and
`src-tauri/rustfmt.toml` together (same width), and say in the PR that touched files will
reformat. To leave a file out, add it to `.prettierignore` with the reason.
