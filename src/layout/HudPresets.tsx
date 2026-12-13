// LAYOUT > HUD presets: pick a layout from the dropdown (the system default or a user preset),
// or save the current layout into one of the user slots.
import { ask } from "@tauri-apps/plugin-dialog";
import { useSetting } from "../core/settings";
import { ConfirmButton } from "../shell/ConfirmButton";
import { HUD_LAYOUT_KEY } from "../panels/hud/hudWidgets";
import {
  PRESETS_KEY,
  type PresetId,
  USER_SLOTS,
  getPresets,
  loadPreset,
  matchingPresets,
  presetName,
  saveCurrentAsPreset,
} from "./presetStore";
import "./layout.css";

const when = (ms: number) =>
  new Date(ms).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

export function HudPresets({ onLoaded, action }: { onLoaded?: () => void; /** A button in the heading. */ action?: React.ReactNode }) {
  // Re-render when the layout or the presets change.
  useSetting(HUD_LAYOUT_KEY, {});
  useSetting(PRESETS_KEY, {});
  /** The preset last loaded or saved, so the dropdown can say "Preset 2 (modified)". */
  const [active, setActive] = useSetting<PresetId>("hud.preset.active", "default");
  const presets = getPresets();
  const matches = matchingPresets();
  const unsaved = matches.length === 0;
  const value = matches.includes(active) ? active : (matches[0] ?? "");

  const load = async (id: PresetId) => {
    if (unsaved) {
      const ok = await ask(
        `The current layout isn't saved in a preset and will be replaced.\n\nLoad ${presetName(id)} anyway?`,
        { title: "Load HUD preset", kind: "warning" },
      );
      if (!ok) return;
    }
    loadPreset(id);
    setActive(id);
    onLoaded?.();
  };

  return (
    <div className="hud-presets">
      <div className="side-head">
        <span>Presets</span>
        {action}
      </div>
      <select
        value={value}
        onChange={(e) => e.target.value && load(e.target.value as PresetId)}
        title="Load a saved HUD layout. Default (system) is the built-in layout."
      >
        {unsaved && (
          <option value="" disabled>
            {active === "default" ? "Custom layout (not saved)" : `${presetName(active)} (modified)`}
          </option>
        )}
        <option value="default">{presetName("default")}</option>
        {USER_SLOTS.map((n) => {
          const p = presets[n];
          return (
            <option key={n} value={`${n}`} disabled={!p}>
              {presetName(`${n}`)} {p ? `· ${when(p.savedAt)}` : "(empty)"}
            </option>
          );
        })}
      </select>
      <div className="preset-save">
        <span className="muted">Save as</span>
        {USER_SLOTS.map((n) => {
          const id = `${n}` as PresetId;
          // Ask before overwriting a slot that holds a different layout.
          const overwrite = !!presets[n] && !matches.includes(id);
          return (
            <ConfirmButton
              key={n}
              confirmId="overwritePreset"
              label={presetName(id)}
              confirmLabel="Overwrite?"
              needsConfirm={overwrite}
              title={
                presets[n]
                  ? `Replace ${presetName(id)} (saved ${when(presets[n]!.savedAt)}) with the current layout`
                  : `Save the current layout as ${presetName(id)}`
              }
              onConfirm={() => {
                saveCurrentAsPreset(n);
                setActive(id);
              }}
            />
          );
        })}
      </div>
    </div>
  );
}
