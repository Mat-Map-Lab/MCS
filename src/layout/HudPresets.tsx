// LAYOUT > HUD presets: pick a layout from the dropdown (the system default or a user preset),
// or save the current layout into one of the user slots.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { ask } from "@tauri-apps/plugin-dialog";
import { useSetting } from "../core/settings";
import { ConfirmButton } from "../shell/ConfirmButton";
import { HUD_LAYOUT_KEY } from "../panels/hud/hudWidgets";
import { PRESETS_KEY, type PresetId, USER_SLOTS, getPresets, loadPreset, matchingPresets, presetName, saveCurrentAsPreset } from "./presetStore";
import "./layout.css";

const when = (ms: number) => new Date(ms).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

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
  const activeName = presetName(active);

  const load = async (id: PresetId) => {
    if (unsaved) {
      const name = presetName(id);
      const ok = await ask(t`The current layout isn't saved in a preset and will be replaced.\n\nLoad ${name} anyway?`, {
        title: t`Load HUD preset`,
        kind: "warning",
      });
      if (!ok) return;
    }
    loadPreset(id);
    setActive(id);
    onLoaded?.();
  };

  return (
    <div className="hud-presets">
      <div className="side-head">
        <span>
          <Trans>Presets</Trans>
        </span>
        {action}
      </div>
      <select
        value={value}
        onChange={(e) => e.target.value && load(e.target.value as PresetId)}
        title={t`Load a saved HUD layout. Default (system) is the built-in layout.`}
      >
        {unsaved && (
          <option value="" disabled>
            {active === "default" ? t`Custom layout (not saved)` : t`${activeName} (modified)`}
          </option>
        )}
        <option value="default">{presetName("default")}</option>
        {USER_SLOTS.map((n) => {
          const p = presets[n];
          return (
            <option key={n} value={`${n}`} disabled={!p}>
              {presetName(`${n}`)} {p ? `· ${when(p.savedAt)}` : t`(empty)`}
            </option>
          );
        })}
      </select>
      <div className="preset-save">
        <span className="muted">
          <Trans>Save as</Trans>
        </span>
        {USER_SLOTS.map((n) => {
          const id = `${n}` as PresetId;
          // Ask before overwriting a slot that holds a different layout.
          const overwrite = !!presets[n] && !matches.includes(id);
          const name = presetName(id);
          const saved = presets[n] ? when(presets[n]!.savedAt) : "";
          return (
            <ConfirmButton
              key={n}
              confirmId="overwritePreset"
              label={name}
              confirmLabel={t`Overwrite?`}
              needsConfirm={overwrite}
              title={presets[n] ? t`Replace ${name} (saved ${saved}) with the current layout` : t`Save the current layout as ${name}`}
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
