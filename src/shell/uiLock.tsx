// The layout lock (🔒 button under the ⚙ in the top bar, setting `ui.locked`): while on, screens and
// panels can't be changed by accident. Panels can't be dragged, closed, popped out or added (they
// can still be resized); screens can't be added, reordered, renamed, hidden, deleted or reset. Switching screens
// and tabs, and everything inside a panel, still work. Pop-out windows that are already open stay
// open (closing one returns its panel to MCS, as always).
import { t } from "@lingui/core/macro";
import { getSetting, setSetting } from "../core/settings";
import { createStore, useStore } from "../core/store";

export const uiLockStore = createStore<boolean>(getSetting<boolean>("ui.locked", false));
uiLockStore.subscribe(() => setSetting("ui.locked", uiLockStore.get()));

export const isUiLocked = () => uiLockStore.get();
export const useUiLocked = () => useStore(uiLockStore);

/** Marks `doc` (the main window or a pop-out) as locked for the stylesheet (`.ui-locked`). */
export function lockClassFor(doc: Document): () => void {
  const apply = () => doc.documentElement.classList.toggle("ui-locked", uiLockStore.get());
  apply();
  return uiLockStore.subscribe(apply);
}

/** The 🔒 / 🔓 button under the ⚙ (icon only, so it keeps its size). */
export function LockButton() {
  const locked = useUiLocked();
  return (
    <button
      className={`lock-button${locked ? " locked" : ""}`}
      onClick={() => uiLockStore.set(!locked)}
      title={
        locked
          ? t`Screens and panels are locked. Click to unlock.`
          : t`Lock screens and panels: no moving, closing, popping out or adding panels, and no changes to the screens (switching screens and tabs still works)`
      }
    >
      {locked ? "🔒" : "🔓"}
    </button>
  );
}
