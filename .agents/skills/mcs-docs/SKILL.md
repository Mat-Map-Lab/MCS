---
name: mcs-docs
description: "Use when writing or changing the website or its user guide (site/): a guide page, its pictures, the sidebar, or when a UI change makes a guide page or picture wrong."
---

# The website and user guide

VitePress in `site/`, with its own `package.json`. The website is the `site/` of the latest release
(`.github/workflows/pages.yml`): a change on main shows there with the next one. So a guide change goes in with the
feature it describes, and main's guide describes main's app. Don't merge steps that a known bug breaks. To correct
the live guide sooner, the user runs that workflow with a branch made from the release's tag as `site_from`.

## A page
- `site/docs/guide/<page>.md`, a `description` in its front matter, and a line in the sidebar
  (`site/docs/.vitepress/config.mts`). One topic a page: surveys and the 3D view are two pages.
- Written for someone who flies, not a developer: what it's for, then numbered steps. Short
  sentences, American English.
- Screens, buttons and fields are named exactly as MCS shows them, in **bold** (screens in
  capitals: FLIGHT, MISSION). Check them in the running app or the code, not from memory.
- ArduPilot behavior comes from its docs, with a link (`mcs-features`). Safety steps first:
  props off, what can move, what can't be undone.
- A tip that works around a bug names its issue in an HTML comment, so it goes when the bug does.

## Pictures
- The guide's pictures are still the earlier app's; the scripts that took them are gone with it. New
  ones: `drive-mcs`, the page's own name for the file, in
  `site/docs/guide/images/<page>/`.
- Open map sources only; `--fake-tiles` has no place in a guide.
- **Nothing private.** Look at every picture for user names, computer names, paths, network
  addresses and real places. Fly at Meigs Field, Chicago. SITL's messages show the computer's name for
  a few seconds after connecting.
- The page shows each with alt text that says what it shows. No picture stays that no page uses.

## Before pushing
- `npm ci`, then `npm run dev` in `site/` shows pages as you write. Neither it nor a local build proves the
  commit is whole: they read files git ignores. The root `.gitignore` has broad names (`logs`), which
  hid the Logs page's pictures until CI failed. This must list no guide file:
  `git status --short --ignored site/docs/guide`. If it does, add an exception to `.gitignore`.
- `npm run build` in `site/` fails on a missing picture or a dead page link, not on a wrong
  `#section`: check those yourself.
- The PR has before / after screenshots. Only `site/` or skills changed: CI skips the app.
