---
name: mcs-skills
description: "Use when editing AGENTS.md, .agents/skills/README.md or any SKILL.md (adding, growing, trimming, renaming or splitting a skill): run the size and consistency check before pushing, and keep under the limits."
---

# Editing AGENTS.md and the skills

`npm run check:agents` (`scripts/check-agents.mjs`) is a CI step and fails the PR when the router
or a skill breaks a rule, most often a size limit. It takes a second and builds nothing, so it
is run locally: never learn about it from CI.

## The rule
- After any change to `AGENTS.md`, `.agents/skills/README.md` or a `SKILL.md` (review fixes too),
  run `npm run check:agents` and fix every problem **before committing and before pushing or
  opening a PR**. It is the exception to "don't run the checks first" (`mcs-tests`).
- Before adding text, see the room left: `npm run check:agents -- --sizes`.
- Say in your reply that it passed, or what it printed.

## What it checks (limits are constants in the script)
- Each SKILL.md is at most `SKILL_MAX` (4000) characters, front matter included; AGENTS.md at
  most `ROUTER_MAX` (5600). Characters with LF line ends, not bytes: `wc -c` overstates.
  `drive-mcs` predates the cap (`LONG_SKILLS`).
- Front matter `name` equals the folder; there is a `description`.
- The AGENTS.md table and the README table list exactly the skills that have a SKILL.md.
- Every backticked repository path and relative link exists; every `npm run …` is a script.

## Over the limit: make room, don't raise it
Never raise `SKILL_MAX` / `ROUTER_MAX` or add to `LONG_SKILLS` unless the user asks. Instead:
- Cut words: one statement per fact; don't repeat what another skill or AGENTS.md says, name
  that skill.
- Detail that explains code goes in a comment in that code; the skill keeps the rule and names
  the file.
- Move a topic to the skill whose name it fits (the plugin pop-out rule went to `mcs-windows`),
  or split a skill in two.
- AGENTS.md is a router: a hard rule is one line naming what enforces it; detail goes in a skill.

## A new skill
`.agents/skills/<name>/SKILL.md` with front matter `name` (the folder) and a `description` that
says when to load it; a row in the AGENTS.md table and in the README table; then the check.
