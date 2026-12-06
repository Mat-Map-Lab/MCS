// CONFIG > Plugins: the plugins MCS knows (crates/mcs-plugin registry): add a plugin's folder,
// turn plugins on / off, change their settings (numbers shown in the user's units, kept in SI),
// run one on the PLAN mission and read its log. Manifests are read fresh on Refresh, so a plugin
// being developed shows its changes without restarting MCS.
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { api } from "../core/api";
import { useStore } from "../core/store";
import type { PluginInfo, PluginParam, PluginParamValue } from "../core/types";
import { convert, toSI, unit, useUnits } from "../core/units";
import { cancelPlugin, NO_RUN, pluginsStore, refreshPlugins, runPlugin, runsStore } from "../plugins/pluginStore";

const INPUT_LABEL: Record<string, string> = {
  mission: "the PLAN mission (unsaved edits included)",
  terrain: "SRTM terrain around the mission (downloaded first while the maps are online)",
};

export function PluginsSettings() {
  const { loaded, list, folder, error } = useStore(pluginsStore);
  const [selected, setSelected] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    void refreshPlugins();
  }, []);
  const current = list.find((p) => p.dir === selected) ?? list[0] ?? null;

  const act = async (f: () => Promise<unknown>) => {
    setProblem(null);
    try {
      await f();
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
    }
    await refreshPlugins();
  };
  const add = () =>
    act(async () => {
      const dir = await open({ directory: true, title: "The plugin's folder (with its mcs-plugin.json)" });
      if (typeof dir !== "string") return;
      const info = await api.pluginAdd(dir);
      setSelected(info.dir);
    });

  // A second column like CONFIG's own: the plugins, with Add plugin folder at its top; the
  // selected plugin's settings beside it (one plugin at a time, however many there are).
  return (
    <div className="layout-screen plugins-settings">
      <nav className="layout-nav plugins-nav">
        <div className="layout-nav-title">Plugins</div>
        <button className="plugins-add" onClick={() => void add()} title="A plugin you add is turned on: only add programs you trust">
          Add plugin folder…
        </button>
        {list.map((p) => (
          <button key={p.dir} className={`layout-nav-item ${current?.dir === p.dir ? "active" : ""}`} onClick={() => setSelected(p.dir)} title={p.dir}>
            <span className="layout-nav-label">{p.manifest?.name ?? "(no manifest)"}</span>
            <span className={p.error ? "layout-nav-desc bad" : "layout-nav-desc"}>
              {[p.manifest?.version, p.error ? "Problem" : p.enabled ? "On" : "Off", p.installed ? "installed" : ""].filter(Boolean).join(" · ")}
            </span>
          </button>
        ))}
        {loaded && list.length === 0 && <div className="layout-nav-desc plugins-none">No plugins yet.</div>}
        <button className="plugins-refresh" onClick={() => void act(async () => {})} title="Read every plugin's mcs-plugin.json again">
          Refresh
        </button>
      </nav>
      <div className="system-settings plugins-body">
        {(problem || error) && <div className="system-status bad">{problem ?? error}</div>}
        {current ? (
          <PluginDetail key={current.dir} p={current} act={act} />
        ) : (
          <About folder={folder} />
        )}
      </div>
    </div>
  );
}

function About({ folder }: { folder: string }) {
  return (
    <p className="muted small">
      A plugin is a program outside MCS, in any language, described by an <code>mcs-plugin.json</code> in its folder. MCS
      runs it in its own process (no window, low priority, stopped if it takes too long or when MCS closes) and shows its
      page in a panel under the plugin's name, where it can't reach MCS, your files or the network. A plugin you add is
      turned on: only add programs you trust. Plugins in <span className="system-path-text">{folder || "…"}</span> are
      listed too, turned off until you turn them on.
    </p>
  );
}

function PluginDetail({ p, act }: { p: PluginInfo; act: (f: () => Promise<unknown>) => Promise<void> }) {
  const m = p.manifest;
  const run = useStore(runsStore)[m?.id ?? ""] ?? NO_RUN;
  return (
    <section className="plugins-detail">
      <div className="system-head">
        <h3>{m?.name ?? p.dir}</h3>
        {m?.version && <span className="muted">{m.version}</span>}
        <label className="plugins-on" title="A plugin that is off isn't offered as a panel and can't run">
          <input type="checkbox" checked={p.enabled} onChange={(e) => void act(() => api.pluginSetEnabled(p.dir, e.target.checked))} />
          Turned on
        </label>
        {!p.installed && <button onClick={() => void act(() => api.pluginRemove(p.dir))} title="Take it off the list (its folder stays as it is)">Remove from list</button>}
      </div>
      {p.error && <div className="system-status bad plugins-error">{p.error}</div>}
      {m && (
        <>
          {m.description && <p>{m.description}</p>}
          <dl className="plugins-facts">
            <dt>Folder</dt>
            <dd className="system-path-text">{p.dir}{p.installed ? " (installed)" : ""}</dd>
            <dt>Program</dt>
            <dd className="system-path-text">{p.exe ?? m.exe}</dd>
            <dt>Gets</dt>
            <dd>{m.inputs.length ? m.inputs.map((i) => INPUT_LABEL[i] ?? i).join("; ") : "nothing from MCS"}</dd>
            <dt>Page</dt>
            <dd>{m.page ? `${m.page}: right-click a tab bar, Plan > ${m.name}` : "none"}</dd>
            <dt>Time limit</dt>
            <dd>{m.timeoutS} s</dd>
          </dl>
          {m.params.length > 0 && <ParamEditor p={p} params={m.params} act={act} />}
          <div className="system-head plugins-run">
            <h3>Run</h3>
            <button disabled={!p.enabled || !!p.error || run.running} onClick={() => void runPlugin(m.id)}>Run now</button>
            <button disabled={!run.running} onClick={() => cancelPlugin(m.id)}>Cancel</button>
            <span className={run.failed ? "plugin-status plugin-failed" : "plugin-status"}>{run.status}</span>
          </div>
          <div className="plugins-log">
            {run.log.length === 0 && <span className="muted">The last run's output shows here.</span>}
            {run.log.map((l, i) => (
              <div key={i} className={`plugins-log-line ${l.kind}`}>
                <span className="muted">{l.at}</span> {l.line}
              </div>
            ))}
          </div>
        </>
      )}
    </section>
  );
}

/** A param's value as typed (numbers in the user's units). */
function shown(param: PluginParam, v: PluginParamValue | undefined): string | boolean {
  if (param.type === "flag") return v === true;
  if (param.type === "number" && typeof v === "number") return String(+(param.quantity ? convert(param.quantity, v) : v).toFixed(4));
  return typeof v === "string" ? v : String(v ?? "");
}

function ParamEditor({ p, params, act }: { p: PluginInfo; params: PluginParam[]; act: (f: () => Promise<unknown>) => Promise<void> }) {
  const units = useUnits();
  const initial = useMemo(() => Object.fromEntries(params.map((q) => [q.id, shown(q, p.values[q.id])])), [p, params, units]);
  const [draft, setDraft] = useState<Record<string, string | boolean>>(initial);
  useEffect(() => setDraft(initial), [initial]);
  const dirty = params.some((q) => draft[q.id] !== initial[q.id]);

  const values = (): Record<string, PluginParamValue> => {
    const out: Record<string, PluginParamValue> = {};
    for (const q of params) {
      const d = draft[q.id];
      if (q.type === "flag") out[q.id] = d === true;
      else if (q.type === "number") {
        const n = Number(d);
        if (d === "" || !Number.isFinite(n)) throw new Error(`${q.label}: type a number`);
        const si = q.quantity ? toSI(q.quantity, n) : n;
        if ((q.min != null && si < q.min) || (q.max != null && si > q.max)) {
          const show = (x?: number | null) => (x == null ? "…" : String(+(q.quantity ? convert(q.quantity, x) : x).toFixed(4)));
          const label = q.quantity ? ` ${unit(q.quantity, units).label}` : "";
          throw new Error(`${q.label}: ${show(q.min)} to ${show(q.max)}${label}`);
        }
        out[q.id] = si;
      } else out[q.id] = String(d);
    }
    return out;
  };

  return (
    <div className="plugins-params">
      <h4>Settings</h4>
      {params.map((q) => (
        <label key={q.id} className="plugins-param" title={q.help || undefined}>
          <span>{q.label}</span>
          {q.type === "flag" ? (
            <input type="checkbox" checked={draft[q.id] === true} onChange={(e) => setDraft({ ...draft, [q.id]: e.target.checked })} />
          ) : q.type === "choice" ? (
            <select value={String(draft[q.id])} onChange={(e) => setDraft({ ...draft, [q.id]: e.target.value })}>
              {q.choices.map((c) => (
                <option key={c.value} value={c.value}>{c.label}</option>
              ))}
            </select>
          ) : (
            <span className="plugins-param-value">
              <input type={q.type === "number" ? "number" : "text"} step="any" value={String(draft[q.id])} onChange={(e) => setDraft({ ...draft, [q.id]: e.target.value })} />
              {q.quantity && <span className="muted">{unit(q.quantity, units).label}</span>}
            </span>
          )}
          {q.help && <span className="muted small">{q.help}</span>}
        </label>
      ))}
      <div className="plugins-param-buttons">
        <button disabled={!dirty} onClick={() => void act(() => api.pluginSetValues(p.dir, values()))}>Save settings</button>
        <button disabled={!dirty} onClick={() => setDraft(initial)}>Undo changes</button>
        <button onClick={() => void act(() => api.pluginSetValues(p.dir, {}))} title="Every setting back to the plugin's default">Defaults</button>
      </div>
    </div>
  );
}
