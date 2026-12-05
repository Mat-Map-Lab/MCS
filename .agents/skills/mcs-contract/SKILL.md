---
name: mcs-contract
description: "Use when changing anything that crosses between Rust and the UI: adding, renaming or changing a Tauri command (its arguments or result), an event, or a Rust type the UI sends or receives (a serde struct or enum in mcs-vehicle, mcs-logic or src-tauri)."
---

# The UI ↔ Rust contract

Rust is the source of truth. The UI's types and its command and event maps are generated from
it into `src/core/generated/` (committed, never edited by hand) by `npm run check:contract`,
which regenerates, fails on any difference, rejects calls that bypass the typed wrappers and
runs tsc. After a Rust change: `npm run check:contract -- --write`, then commit the generated
files in the same commit as the Rust change.

## A type
1. Every serde type that crosses gets `#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]`
   under its `derive`, and structs `#[serde(rename_all = "camelCase")]`. A type it uses must have
   it too (the check names the missing one). Rust doc comments become the TypeScript docs.
2. A closed set of values is a Rust enum (`#[serde(rename_all = "lowercase")]` or camelCase), never
   a `String` / `&'static str` the UI compares with literals.
3. `u64` / `i64` fields: `#[cfg_attr(feature = "ts", ts(type = "number"))]` (JSON numbers, not
   bigint); keep the values below 2^53.
4. A field the UI may leave out (`#[serde(default)]`): `ts(optional)` on an `Option`, or
   `ts(as = "Option<T>", optional)`.
5. A TypeScript type narrower than Rust can say (`ts(type = "1 | 2 | 3 | 4")`) only with a Rust
   test that enforces it, named in the field's doc comment.
6. `src/core/types.ts` re-exports the generated types; only UI-side helpers are written there.
7. Type names are one namespace for every crate (each becomes `src/core/generated/<Name>.ts`): a
   second `Choice` would overwrite the first, so the check rejects duplicates. Rename the new one
   (`InputChoice`).

## A command
- `#[tauri::command]` `async fn` (blocking work in `spawn_blocking`), listed in `generate_handler!`.
  Arguments are camelCase in the UI (Tauri's default; no `rename_all`).
- The UI calls it only through `src/core/api.ts`: `call("name", { … })`, typed by
  `generated/commands.ts`. Never `invoke` anywhere else.
- `[T; N]` becomes an N-tuple: build it with a helper (`commandParams` for `send_command`).
- Errors are `Result<T, String>`: the text reaches the user, so make it readable.
- Behaviour the UI relies on gets a `tauri::test` case in `src-tauri/src/ipc_tests.rs`.

## An event
- Declare it once in `ui_events!` (`src-tauri/src/lib.rs`: name => payload type) and send it with
  `emit_ui`. Never `.emit(` / `Emitter::emit`.
- The UI listens only with `onEvent(name, f)` from `src/core/events.ts`.
- Tests emit it with `startApp().emit` (`src/test/harness.ts`).

## Renames and removals
After `--write`, tsc lists every UI use of what changed: fix them in the same change. The
contract has no versions (UI and Rust ship as one exe), but saved data does: settings in
localStorage, `.waypoints` / `.param` / `.mcstheme` files keep their own compatibility rules
(`.agents/skills/mcs-mission/SKILL.md`, `.agents/skills/mcs-params/SKILL.md`, `.agents/skills/mcs-ui-controls/SKILL.md`).

## What the check cannot see
Values and behaviour: ranges, SI units across the boundary (`.agents/skills/mcs-ui-controls/SKILL.md`), timing. Those are
tests: `.agents/skills/mcs-tests/SKILL.md`.
