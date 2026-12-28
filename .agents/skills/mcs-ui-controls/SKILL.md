---
name: mcs-ui-controls
description: "Use when adding or changing a button (especially a risky one), a confirmation, a color or theme variable, a typed or displayed quantity (speed, altitude, distance, position), a toast, or UI wording."
---

# Buttons, confirmations, units and themes

Files named without a folder are in `crates/ui/mcs-ui/src/`.

User requirements that hold on every panel and page.

- **Buttons never change size when clicked:** one that grows moves away from the cursor. `Confirm` asks
  inside its own size; give a label that changes (a count, progress) room for its widest text.
- **Risky buttons ask first:** `Risky` (`confirm.rs`; `Confirm` with `How::As` for one drawn another
  way), in the way the user chose on SETTINGS > Confirmations. A new one is a line in `CONFIRMABLE`
  (`confirm_styles.rs`), with its default: click twice, hold or a window. Its id names the vehicle and the command, so an answer is never for
  something else than was asked. The conditions (same vehicle and link, disarmed) are checked again
  just before the command is sent. Setup pages: `kit::ask` (`crates/ui/mcs-setup/src/setup/kit.rs`).
- **Closing the window** asks in one window for all there is to lose (`src/closing.rs`), noticed in
  `App::logic`, which also runs while minimized; closing again always closes.
- **Questions from work on a thread:** `Params::ask`; logic functions and plugins ask through
  `crates/ui/mcs-services/src/logic/asks.rs`. Arm / disarm always ask.
- **Force** (arm / disarm) is for one command: sending it clears the box.
- **Units:** everything internal is SI (telemetry, plans, files, what is sent). Convert only where a
  value is shown or typed, with `units::of(ctx)` and `units::Input` (`units.rs`), positions with
  `position` (`coords.rs`: degrees, DMS, UTM, MGRS). Never a literal "m" or "m/s" beside a value the
  user has a unit for. **Parameters and raw P1-P4 are never converted.** A negative mission speed means
  "no change": shown as such, not converted.
- **Number cells step with the mouse wheel** while they have the focus (`units::Input::wheel`,
  `units::wheel_ticks`; Shift ×10, Ctrl ×0.1), and the page under them doesn't scroll.
- **Colors** come from the theme (`theme::of(ctx)`, `theme.rs`), not literals, unless both the
  background and the text are fixed (badges, map markers). Look at new UI in a dark and a light theme.
  A new color: the theme's macro table, both built-in themes; saved themes' keys stay (tested).
- **What the user just did is a toast** (`toast::info` / `warn` / `bad`, `toast.rs`): done, refused or
  failed. Never a line that pushes the layout around. A wrong entry is marked at its field; a lasting
  state (offline, locked by policy) stays in place.
- **Right-click menus:** egui's `context_menu`, with the same entries and words wherever the thing is.
- **Icons:** the app's own from `crates/ui/mcs-ui/src/icons.rs` wherever the earlier app shows one.
- **Text** is plain American English in `tr!` / `msg!` (`mcs-i18n`), in whole sentences, not from
  pieces, so that it can be translated. Options are bare
  names (TCP, UDP), without explaining common terms. Never respell names (parameters, MAVLink,
  firmware) or anything stored.
- A setting edited on several pages has one editor: `mcs-features`.

## What enforces it
Tests in `confirm.rs`, `units.rs`, `coords.rs`, `theme.rs` cover the parts, not their use:
a stray literal color or a forgotten confirmation is found only by review and by looking
(`drive-mcs`).
