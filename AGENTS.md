# MCS: instructions for agents

MCS (Mission Control System): ground control station for ArduPilot and PX4, Rust core + Tauri 2
+ React UI. This file holds the hard rules and the skill router. It is being filled from
CLAUDE.md one area at a time; anything not here yet is still in CLAUDE.md, which also applies.

## Hard rules (what enforces each)
- Rust is the source of truth for everything that crosses to the UI. The UI's types, command map
  and event map are generated into `src/core/generated/` and never edited by hand:
  `npm run check:contract`.
- The UI calls Rust only through `src/core/api.ts` (`call`) and listens only through
  `src/core/events.ts` (`onEvent`); Rust sends events only with `emit_ui`, after declaring them in
  `ui_events!`: `npm run check:contract`.
- A closed set of values that crosses the boundary is a Rust enum, not a string:
  `.agents/skills/mcs-contract/SKILL.md`.
- Tests and benchmarks bind 127.0.0.1 only, use fake vehicles, and never a port Mission Planner
  holds: `.agents/skills/mcs-tests/SKILL.md`.
- Startup stays fast (window ~0.5 s, first frame ~0.75 s): the JS / CSS loaded before the first
  render stays within `scripts/startup-budget.json` (`npm run check:bundle`), and the timing
  budget holds (`npm run check:startup`, release build): `.agents/skills/mcs-startup/SKILL.md`.
- Before committing: `npm run check`. `npm run check:agents` checks this router and the skills.

## Skills: read the one for your task
Dev skills live in `.agents/skills/` (see `.agents/skills/README.md`).

| Skill | When |
|---|---|
| `.agents/skills/mcs-contract/SKILL.md` | a Tauri command, an event, a Rust type the UI sends or receives |
| `.agents/skills/mcs-tests/SKILL.md` | writing, placing or running tests; stress tests; the latency benchmark |
| `.agents/skills/mcs-startup/SKILL.md` | Tauri setup, main.tsx, what the first screen imports, a new dependency |
| `.agents/skills/drive-mcs/SKILL.md` | running MCS and driving it from a script, screenshots |
