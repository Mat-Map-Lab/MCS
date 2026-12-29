---
name: mcs-features
description: "Use before adding any new feature (ArduPilot / Mission Planner behavior from their docs, not memory) or changing one shown, pressed, configured or stored in more than one place (a button, a tile, a setting): map every surface, one shared editor per setting, every surface in the same change."
---

# A new feature, and a feature on several pages

## 0. Behavior from the docs, not memory (user requirement)
How ArduPilot or Mission Planner behaves (parameter meanings, defaults, units, failsafe stages and
timings, mode logic, protocol and file formats) is looked up before it is coded (failsafes written
from memory were wrong in three places, PR #147): ardupilot.org (the vehicle's pages and parameter
list), Mission Planner's docs, the parameter dictionary. Cite the page in a code comment
(numbers: `mcs-constants`); where the docs are silent or disagree, say so in the PR. Basic actions
(arm, a mode change, a plain parameter write) need no lookup.

What MCS itself did before the Rust UI (texts, defaults, saved formats) is in the tag
`react-reference`: `git show react-reference:src/…`. Port from it; don't guess. **Why** it did so is in
its pull requests and issues: look them up before porting, fixing or changing a feature.
```sh
gh pr list --state merged --search "spiral" --json number,title
gh pr view <N> --comments      # and: gh issue list / view
```
What was asked for there still holds; the tag's code is newer than a PR's text. Name the PRs used.

## 1. Map the surfaces before writing code
User requirement: a thing the user can adjust offers the **same** settings everywhere it can be
adjusted. A partial copy is a bug (PR #68: custom buttons had half their settings on one page).

List every place the thing appears, then every setting it has, as a table in the plan and the
PR description (surfaces × settings, each cell: edits / shows / links / n/a):
- **Edited:** its VEHICLE or SETTINGS page, a panel's own settings, a map's right-click menu.
- **Used:** panels (Actions, Logic Controls, HUD), map menus, pop-out windows, joystick buttons.
- **Referenced:** logic functions (`crates/mcs-logic/src/catalog.rs`, `crates/ui/mcs-services/src/logic/model.rs`),
  joystick setups (`crates/ui/mcs-services/src/joystick/setups.rs`), confirmations.
- **Carried:** settings keys, the layout file, logic functions' export, plan files.
- **Lifecycle:** create, rename, duplicate, delete (and what refers to it), reset to default,
  layout lock, armed state.

Find them by searching for the type and the settings key, not from memory. An empty or surprising
cell is a question for the user, not a silent choice.

## 2. One editor per setting
- A setting is edited by **one function or struct**, in the module that owns the thing, called
  from everywhere else: `crates/ui/mcs-setup/src/gcs_id.rs` (SETTINGS and VEHICLE > Failsafes), `servo::ServoTable` (Servo
  Output and ESC Calibration), the parameter tree (a page and a panel: `vehicle::Shared`). Never
  rebuild a field on a second page.
- A page where the user selects the thing shows its whole editor, not a subset. A page about one
  aspect of many things may show only that, and links to the full editor.
- One `settings::Key` or store, so a change on one page shows on the others at once.

## 3. Finish every surface in the same change
Or the PR says which cell is left and the user agreed. Update the skill that owns the thing.

## 4. Tests that hold it together
Change a setting through one surface and read it back on another; delete and rename from each;
export and import keep it. Clicks without a window: `draw::testing::Hand` (`mcs-tests`).

## 5. Before calling it done
Run MCS (`drive-mcs`), open each surface in the table with the same item selected, a picture of
each for the PR. Say in the final message which surfaces were checked.
