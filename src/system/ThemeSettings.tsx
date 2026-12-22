// SYSTEM > Settings > Theme: pick a theme (built-in or saved), change its colors live, save it as a
// preset, export / import it as a file. The theme itself lives in core/theme.ts.
import { Fragment, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useStore } from "../core/store";
import {
  BUILTIN_THEMES,
  DEFAULT_THEME,
  THEME_VARS,
  type Theme,
  type ThemeVar,
  allPresets,
  deletePreset,
  isBuiltin,
  sameColors,
  savePreset,
  setTheme,
  themeDisplayName,
  themeFromText,
  themePresetsStore,
  themeStore,
  themeToText,
} from "../core/theme";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import "./logic.css";
import "./system.css";

const filters = () => [{ name: t`MCS theme`, extensions: ["mcstheme", "json"] }];

export function ThemeSection() {
  const theme = useStore(themeStore);
  const presets = useStore(themePresetsStore);
  const [naming, setNaming] = useState<string | null>(null);

  const all = allPresets();
  const preset = all.find((p) => p.name === theme.name);
  const edited = !preset || !sameColors(preset, theme);
  const userPreset = presets.some((p) => p.name === theme.name);
  const groups = [...new Set(THEME_VARS.map((v) => v.group))];
  const presetName = preset ? themeDisplayName(preset.name) : "";

  const setColor = (key: ThemeVar, value: string) => setTheme({ ...theme, colors: { ...theme.colors, [key]: value } });
  const run = (fn: () => Promise<string | null> | string | null) => {
    Promise.resolve()
      .then(fn)
      .then((msg) => msg && toast(msg, { severity: "info" }))
      .catch((e) => toast(String(e instanceof Error ? e.message : e)));
  };

  return (
    <section className="system-section theme-section">
      <div className="system-head">
        <h3>
          <Trans>Theme</Trans>
        </h3>
      </div>
      <p className="muted small">
        <Trans>
          The colors of MCS's windows, menus and panels. Changes show straight away and are kept. The HUD and the maps keep their own colors (HUD colors:
          SETTINGS › AHRS / HUD).
        </Trans>
      </p>

      <div className="theme-row">
        <span className="theme-label">
          <Trans>Theme</Trans>
        </span>
        <select
          value={preset ? theme.name : ""}
          onChange={(e) => {
            const p = all.find((x) => x.name === e.target.value);
            if (p) setTheme(p);
          }}
        >
          {!preset && <option value="">{theme.name}</option>}
          <optgroup label={t`Built-in`}>
            {BUILTIN_THEMES.map((p) => (
              <option key={p.name} value={p.name}>
                {themeDisplayName(p.name)}
              </option>
            ))}
          </optgroup>
          {presets.length > 0 && (
            <optgroup label={t`Your themes`}>
              {presets.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name}
                </option>
              ))}
            </optgroup>
          )}
        </select>
        {edited && preset && (
          <span className="theme-edited" title={t`The colors were changed: save them as a preset to keep them under a name`}>
            <Trans context="theme colors changed">edited</Trans>
          </span>
        )}
        {edited && preset && (
          <button onClick={() => setTheme(preset)} title={t`Back to the colors of "${presetName}"`}>
            <Trans>Undo changes</Trans>
          </button>
        )}
      </div>

      <div className="theme-row theme-actions">
        {naming === null ? (
          <button
            className="primary"
            onClick={() => setNaming(isBuiltin(theme.name) ? "" : theme.name)}
            title={t`Keep these colors under a name, to pick them again later`}
          >
            <Trans>Save as preset…</Trans>
          </button>
        ) : (
          <span className="theme-name">
            <input
              autoFocus
              value={naming}
              placeholder={t`Preset name`}
              maxLength={60}
              onChange={(e) => setNaming(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setNaming(null);
                if (e.key === "Enter") (e.currentTarget.nextSibling as HTMLButtonElement | null)?.click();
              }}
            />
            <button
              className="primary"
              disabled={!naming.trim()}
              onClick={() =>
                run(() => {
                  const replaced = presets.some((p) => p.name.toLowerCase() === naming.trim().toLowerCase());
                  const name = savePreset(naming).name;
                  setNaming(null);
                  return replaced ? t`Updated the preset "${name}".` : t`Saved the preset "${name}".`;
                })
              }
            >
              <Trans>Save</Trans>
            </button>
            <button onClick={() => setNaming(null)}>
              <Trans>Cancel</Trans>
            </button>
          </span>
        )}
        {userPreset && naming === null && (
          <ConfirmButton
            confirmId="delete"
            label={t`Delete preset`}
            confirmLabel={t`Delete it?`}
            onConfirm={() => {
              const name = theme.name;
              deletePreset(name);
              toast(t`Deleted the preset "${name}" (its colors stay in use until you pick another theme).`, { severity: "info" });
            }}
          />
        )}
        <span className="logic-spacer" />
        <button
          title={t`Load a theme from an .mcstheme file (it is also added to your presets)`}
          onClick={() =>
            run(async () => {
              const path = await open({ filters: filters(), multiple: false, directory: false });
              if (typeof path !== "string") return null;
              const th = themeFromText(await api.textFileRead(path));
              const name = th.name;
              if (isBuiltin(name)) {
                // Stored under this name: kept in English, as the built-in names are.
                const imported = `${name} (imported)`;
                setTheme({ ...th, name: imported });
                savePreset(imported);
                return t`Loaded "${name}" as "${imported}" (a built-in theme has that name).`;
              }
              setTheme(th);
              savePreset(name);
              return t`Loaded the theme "${name}" and added it to your presets.`;
            })
          }
        >
          <Trans>Import…</Trans>
        </button>
        <button
          title={t`Save these colors to an .mcstheme file, e.g. to use on another PC`}
          onClick={() =>
            run(async () => {
              const path = await save({ filters: filters(), defaultPath: `${theme.name.replace(/[\\/:*?"<>|]/g, "") || "theme"}.mcstheme` });
              if (!path) return null;
              await api.textFileWrite(path, themeToText(theme));
              const file = path.split(/[\\/]/).pop() ?? path;
              return t`Saved to ${file}.`;
            })
          }
        >
          <Trans>Export…</Trans>
        </button>
      </div>

      <div className="theme-row">
        <span className="theme-label" title={t`How Windows draws drop-down lists, scroll bars and similar controls`}>
          <Trans>Controls</Trans>
        </span>
        <select value={theme.scheme} onChange={(e) => setTheme({ ...theme, scheme: e.target.value as Theme["scheme"] })}>
          <option value="dark">{t({ message: "Dark", context: "color scheme" })}</option>
          <option value="light">{t({ message: "Light", context: "color scheme" })}</option>
        </select>
        <span className="theme-label theme-label-right">
          <Trans>Text size</Trans>
        </span>
        <select value={theme.fontSize} onChange={(e) => setTheme({ ...theme, fontSize: Number(e.target.value) })}>
          {[12, 13, 14, 15, 16].map((n) => (
            <option key={n} value={n}>
              {n === DEFAULT_THEME.fontSize ? t`${n} px (default)` : `${n} px`}
            </option>
          ))}
        </select>
      </div>

      <div className="theme-colors">
        {groups.map((g) => (
          <Fragment key={g}>
            <div className="theme-group">{g}</div>
            {THEME_VARS.filter((v) => v.group === g).map((v) => (
              <ColorRow key={v.key} label={v.label} hint={v.hint} value={theme.colors[v.key]} onChange={(c) => setColor(v.key, c)} />
            ))}
          </Fragment>
        ))}
      </div>
    </section>
  );
}

/** A color: swatch picker + its hex code (typed codes apply on Enter / leaving the box). */
function ColorRow(props: { label: string; hint?: string; value: string; onChange: (c: string) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft === null) return;
    let c = draft.trim().toLowerCase();
    if (/^[0-9a-f]{6}$/.test(c)) c = `#${c}`;
    if (/^#[0-9a-f]{3}$/.test(c)) c = `#${c[1]}${c[1]}${c[2]}${c[2]}${c[3]}${c[3]}`;
    if (/^#[0-9a-f]{6}$/.test(c)) props.onChange(c);
    setDraft(null);
  };
  const bad = draft !== null && !/^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.test(draft.trim());
  return (
    <label className="theme-color" title={props.hint}>
      <input type="color" value={props.value} onChange={(e) => props.onChange(e.target.value)} />
      <span className="theme-color-label">{props.label}</span>
      <input
        type="text"
        className={`theme-hex ${bad ? "bad" : ""}`}
        value={draft ?? props.value}
        spellCheck={false}
        maxLength={7}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
          if (e.key === "Escape") setDraft(null);
        }}
      />
    </label>
  );
}
