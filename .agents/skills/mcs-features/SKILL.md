---
name: mcs-features
description: "Use before adding any new feature (ArduPilot / Mission Planner behavior from their docs, not memory) or changing one shown, pressed, configured or stored in more than one place (a button, a tile, a setting): map every surface, one shared editor per setting, every surface in the same change."
---

# A new feature, and a feature on several pages

## 0. Behavior from the docs, not memory (user requirement)
How ArduPilot or Mission Planner behaves (parameter meanings, defaults, units, failsafe stages
and timings, mode logic, protocol and file formats) is looked up before it is coded: ardupilot.org
(the vehicle's pages and parameter list), Mission Planner's docs, the parameter dictionary. Cite
the page in a code comment; where the docs are silent or disagree, say so in the PR. Basic actions (arm, a mode change, a plain parameter write) need no lookup.

User requirement: a thing the user can adjust offers the **same** settings everywhere it can be
adjusted. A partial copy is a bug (custom buttons: SETTINGS › Buttons & Switches edited name,
actions, confirmation, allow-while-armed and revert; SETTINGS › Actions tab, where the button is
placed and selected, offered only size and Remove).

## 1. Map the surfaces before writing code
List every place the thing appears, then every setting it has, as a table in the plan and the
PR description (surfaces × settings, each cell: edits / shows / links / n/a):
- **Edited:** its VEHICLE or SETTINGS page, other SETTINGS pages (Actions tab, Confirmations, HUD), a tile's detail pane.
- **Used:** DATA tabs (Actions, Logic Controls), HUD, map menus, pop-outs.
- **Referenced:** logic function conditions / actions (`src/logic/model.ts`), the button bank
  (`src/layout/actionsBank.ts`), the confirmation list (`src/shell/confirmStyles.ts`).
- **Carried:** UI profiles (`src/profiles/`), presets per vehicle type, Rust storage.
- **Lifecycle:** create, rename, duplicate, delete (and what refers to it, e.g.
  `removeControlTiles`, rule conditions), reset to default, layout lock, armed state.

Find them by grepping for the store and type (e.g. `controlsStore`, `LogicControl`), not from
memory. An empty or surprising cell is a question for the user, not a silent choice.

## 2. One editor per setting
- A setting is edited by **one component**, exported from the page that owns the thing, and
  embedded everywhere else: e.g. `ConfirmStyleFields` / `AllowArmedField` on Buttons & Switches
  and Confirmations. Never rebuild a field inline on a second page.
- The whole thing's settings are one component too (e.g. a `ControlEditor`). A page where the
  user selects the thing (a tile's detail pane) embeds that whole editor, not a subset.
- A page that is about **one aspect across many things** (SETTINGS › Confirmations) may show only
  that aspect's shared fields, and links to the full editor for each thing.
- One store, one save function; every surface reads and writes through it, so a change on one
  page shows on the others without reload.

## 3. Finish every surface in the same change
A new setting lands on every surface in the table, or the PR says which cell is left and the user
agreed. Update the owning skill's "where it's edited" list and each other area's skill
(mcs-actions, mcs-logic, mcs-ui-controls…) that names the thing.

## 4. Tests that hold it together
- A parity test per thing: render each surface that edits it, select the same item, and assert
  the same settings (by label) are present; adding a setting to one editor fails it until the
  others have it.
- A round trip: change a setting on surface A, read it back on surface B.
- Delete / rename from each surface where that's possible; profile export → import keeps it.

## 5. Before calling it done
Drive MCS (drive-mcs skill) and open each surface in the table with the same item selected;
screenshot each for the PR. Say in the final message which surfaces were checked.
