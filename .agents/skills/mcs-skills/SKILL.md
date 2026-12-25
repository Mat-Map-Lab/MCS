---
name: mcs-skills
description: "Use when editing AGENTS.md, .agents/skills/README.md or any SKILL.md (adding, growing, trimming, renaming or splitting a skill): run the size and consistency check before pushing, and keep under the limits."
---

# Editing AGENTS.md and the skills

`node scripts/check-agents.mjs` is a CI step and fails the PR when the router or a skill breaks a
rule. It takes a second and builds nothing: never learn about it from CI.

## The rule
- After any change to `AGENTS.md`, `.agents/skills/README.md` or a `SKILL.md` (review fixes too), run it
  and fix every problem **before committing**. Say in your reply that it passed, or what it printed.
- Before adding text, see the room left: `node scripts/check-agents.mjs --sizes`.
- It can't see whether a sentence is true. Every command and path in a skill was run or opened by
  whoever wrote it; when code changes what a skill says, the skill changes in the same PR.

## What it checks (limits are constants in the script)
- Each SKILL.md is at most `SKILL_MAX` (4000) characters, front matter included; AGENTS.md at
  most `ROUTER_MAX` (5600). Characters with LF line ends, not bytes: `wc -c` overstates.
- Front matter `name` equals the folder; there is a `description`.
- The AGENTS.md table and the README table list exactly the skills that have a SKILL.md.
- Every backticked path that starts at a top-level folder exists, and every relative link. So a
  crate's test is written with its crate: `crates/mcs-rtk/tests/loopback.rs`, not from `tests/` on.
- No npm scripts: the app has none (only `site/` does: `mcs-docs`).

## What goes in
- What an agent would get wrong without it: user requirements, traps, where things are. Not what the
  code's own comments say: name the file.
- A rule names what enforces it (a test, a script), or says that nothing does.

## Over the limit: make room, don't raise it
Never raise the limits unless the user asks. Instead: one statement per fact; name another skill
rather than repeat it; detail that explains code goes in a comment in that code; move a topic to the
skill whose name it fits, or split a skill in two. AGENTS.md is a router: a hard rule is one line.

## A new skill
`.agents/skills/<name>/SKILL.md` with front matter `name` (the folder) and a `description` that
says when to load it; a row in the AGENTS.md table and in the README table; then the check.
