// CONFIG > System > Theme: pick a theme (built-in or saved), change its colours live, save it as a
// preset, export / import it as a file. The theme itself lives in core/theme.ts.
import { Fragment, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useStore } from "../core/store";
import {
  BUILTIN_THEMES, DEFAULT_THEME, THEME_VARS, type Theme, type ThemeVar, allPresets, deletePreset, isBuiltin,
  sameColors, savePreset, setTheme, themeFromText, themePresetsStore, themeStore, themeToText,
} from "../core/theme";
import { ConfirmButton } from "../shell/ConfirmButton";

const FILTERS = [{ name: "MCS theme", extensions: ["mcstheme", "json"] }];
const GROUPS = [...new Set(THEME_VARS.map((v) => v.group))];

export function ThemeSection() {
  const theme = useStore(themeStore);
  const presets = useStore(themePresetsStore);
  const [naming, setNaming] = useState<string | null>(null);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  const all = allPresets();
  const preset = all.find((p) => p.name === theme.name);
  const edited = !preset || !sameColors(preset, theme);
  const userPreset = presets.some((p) => p.name === theme.name);

  const setColor = (key: ThemeVar, value: string) => setTheme({ ...theme, colors: { ...theme.colors, [key]: value } });
  const run = (fn: () => Promise<string | null> | string | null) => {
    Promise.resolve()
      .then(fn)
      .then((t) => t && setNote({ ok: true, text: t }))
      .catch((e) => setNote({ ok: false, text: String(e instanceof Error ? e.message : e) }));
  };

  return (
    <section className="system-section theme-section">
      <div className="system-head">
        <h3>Theme</h3>
      </div>
      <p className="muted small">
        The colours of MCS's windows, menus and panels. Changes show straight away and are kept. The HUD and the maps
        keep their own colours (HUD colours: LAYOUT).
      </p>

      <div className="theme-row">
        <span className="theme-label">Theme</span>
        <select
          value={preset ? theme.name : ""}
          onChange={(e) => {
            const p = all.find((x) => x.name === e.target.value);
            if (p) {
              setTheme(p);
              setNote(null);
            }
          }}
        >
          {!preset && <option value="">{theme.name}</option>}
          <optgroup label="Built-in">
            {BUILTIN_THEMES.map((p) => (
              <option key={p.name} value={p.name}>{p.name}</option>
            ))}
          </optgroup>
          {presets.length > 0 && (
            <optgroup label="Your themes">
              {presets.map((p) => (
                <option key={p.name} value={p.name}>{p.name}</option>
              ))}
            </optgroup>
          )}
        </select>
        {edited && preset && (
          <span className="theme-edited" title="The colours were changed: save them as a preset to keep them under a name">
            edited
          </span>
        )}
        {edited && preset && (
          <button onClick={() => setTheme(preset)} title={`Back to the colours of "${preset.name}"`}>Undo changes</button>
        )}
      </div>

      <div className="theme-row theme-actions">
        {naming === null ? (
          <button
            className="primary"
            onClick={() => {
              setNaming(isBuiltin(theme.name) ? "" : theme.name);
              setNote(null);
            }}
            title="Keep these colours under a name, to pick them again later"
          >
            Save as preset…
          </button>
        ) : (
          <span className="theme-name">
            <input
              autoFocus
              value={naming}
              placeholder="Preset name"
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
                  const p = savePreset(naming);
                  setNaming(null);
                  return `${replaced ? "Updated" : "Saved"} the preset "${p.name}".`;
                })
              }
            >
              Save
            </button>
            <button onClick={() => setNaming(null)}>Cancel</button>
          </span>
        )}
        {userPreset && naming === null && (
          <ConfirmButton
            confirmId="delete"
            label="Delete preset"
            confirmLabel="Delete it?"
            onConfirm={() => {
              const name = theme.name;
              deletePreset(name);
              setNote({ ok: true, text: `Deleted the preset "${name}" (its colours stay in use until you pick another theme).` });
            }}
          />
        )}
        <span className="logic-spacer" />
        <button
          title="Load a theme from an .mcstheme file (it is also added to your presets)"
          onClick={() =>
            run(async () => {
              const path = await open({ filters: FILTERS, multiple: false, directory: false });
              if (typeof path !== "string") return null;
              const t = themeFromText(await api.textFileRead(path));
              if (isBuiltin(t.name)) {
                setTheme({ ...t, name: `${t.name} (imported)` });
                savePreset(`${t.name} (imported)`);
                return `Loaded "${t.name}" as "${t.name} (imported)" (a built-in theme has that name).`;
              }
              setTheme(t);
              savePreset(t.name);
              return `Loaded the theme "${t.name}" and added it to your presets.`;
            })
          }
        >
          Import…
        </button>
        <button
          title="Save these colours to an .mcstheme file, e.g. to use on another PC"
          onClick={() =>
            run(async () => {
              const path = await save({ filters: FILTERS, defaultPath: `${theme.name.replace(/[\\/:*?"<>|]/g, "") || "theme"}.mcstheme` });
              if (!path) return null;
              await api.textFileWrite(path, themeToText(theme));
              return `Saved to ${path.split(/[\\/]/).pop()}.`;
            })
          }
        >
          Export…
        </button>
      </div>
      {note && <div className={`small theme-note ${note.ok ? "" : "bad"}`}>{note.text}</div>}

      <div className="theme-row">
        <span className="theme-label" title="How Windows draws drop-down lists, scroll bars and similar controls">
          Controls
        </span>
        <select value={theme.scheme} onChange={(e) => setTheme({ ...theme, scheme: e.target.value as Theme["scheme"] })}>
          <option value="dark">Dark</option>
          <option value="light">Light</option>
        </select>
        <span className="theme-label theme-label-right">Text size</span>
        <select value={theme.fontSize} onChange={(e) => setTheme({ ...theme, fontSize: Number(e.target.value) })}>
          {[12, 13, 14, 15, 16].map((n) => (
            <option key={n} value={n}>{n} px{n === DEFAULT_THEME.fontSize ? " (default)" : ""}</option>
          ))}
        </select>
      </div>

      <div className="theme-colours">
        {GROUPS.map((g) => (
          <Fragment key={g}>
            <div className="theme-group">{g}</div>
            {THEME_VARS.filter((v) => v.group === g).map((v) => (
              <ColourRow key={v.key} label={v.label} hint={v.hint} value={theme.colors[v.key]} onChange={(c) => setColor(v.key, c)} />
            ))}
          </Fragment>
        ))}
      </div>
    </section>
  );
}

/** A colour: swatch picker + its hex code (typed codes apply on Enter / leaving the box). */
function ColourRow(props: { label: string; hint?: string; value: string; onChange: (c: string) => void }) {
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
    <label className="theme-colour" title={props.hint}>
      <input type="color" value={props.value} onChange={(e) => props.onChange(e.target.value)} />
      <span className="theme-colour-label">{props.label}</span>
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
