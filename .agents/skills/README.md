# Skills for working on MCS

Rules and how-tos for coding assistants (and people) working on MCS, one folder per skill in
the [Agent Skills](https://agentskills.io) format. `AGENTS.md` routes to them; `npm run check:agents`
keeps the router, this table and the folders consistent.

`.claude/skills` is meant to be a symlink to this folder so Claude Code finds them by itself.
That needs symlinks in git (Windows: Developer Mode on, then `git config core.symlinks true`);
until then agents read them by path from `AGENTS.md`.

| Skill | Loads when the agent |
|---|---|
| [`mcs-contract`](mcs-contract/SKILL.md) | changes a Tauri command, an event or a Rust type the UI sends or receives |
| [`mcs-tests`](mcs-tests/SKILL.md) | writes, places or runs tests, stress tests or the latency benchmark |
| [`mcs-startup`](mcs-startup/SKILL.md) | touches what runs while MCS starts, adds a dependency, or sees check:bundle / check:startup fail |
| [`drive-mcs`](drive-mcs/SKILL.md) | launches MCS and drives it from a script: clicks, state, screenshots |
