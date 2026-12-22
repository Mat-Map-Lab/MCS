// SYSTEM > Plugins: the plugins MCS knows (crates/mcs-plugin registry): add a plugin's folder,
// turn plugins on / off, change their settings (numbers shown in the user's units, kept in SI),
// run one on the PLAN mission and read its log. Manifests are read fresh on Refresh, so a plugin
// being developed shows its changes without restarting MCS.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { api } from "../core/api";
import { useStore } from "../core/store";
import type { PluginInfo, PluginParam, PluginParamValue, PluginPermission } from "../core/types";
import { convert, toSI, unit, useUnits } from "../core/units";
import { servicesStore } from "../plugins/pluginServices";
import { cancelPlugin, NO_RUN, pluginsStore, refreshPlugins, runPlugin, runsStore } from "../plugins/pluginStore";
import "./system.css";

/** What a plugin gets (its manifest's `inputs`), in words; an unknown one as it is written. */
function inputLabel(input: string): string {
  if (input === "mission") return t`the mission (MISSION screen, unsaved edits included)`;
  if (input === "terrain") return t`SRTM terrain around the mission (downloaded first while the maps are online)`;
  return input;
}

export function PluginsSettings() {
  const { loaded, list, folder, error } = useStore(pluginsStore);
  const services = useStore(servicesStore);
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
      const dir = await open({ directory: true, title: t`The plugin's folder (with its mcs-plugin.json)` });
      if (typeof dir !== "string") return;
      const info = await api.pluginAdd(dir);
      setSelected(info.dir);
    });

  // A second column like SYSTEM's own: the plugins (on / off, running), with Add plugin folder at
  // its top; the selected plugin's settings beside it (one plugin at a time, however many).
  return (
    <div className="layout-screen plugins-settings">
      <nav className="layout-nav plugins-nav">
        <div className="layout-nav-title">
          <Trans>Plugins</Trans>
        </div>
        <button className="plugins-add" onClick={() => void add()} title={t`A plugin you add is turned on: only add programs you trust`}>
          <Trans>Add plugin folder…</Trans>
        </button>
        {list.map((p) => (
          <button key={p.dir} className={`layout-nav-item ${current?.dir === p.dir ? "active" : ""}`} onClick={() => setSelected(p.dir)} title={p.dir}>
            <span className="layout-nav-label">{p.manifest?.name ?? t`(no manifest)`}</span>
            <span className={p.error ? "layout-nav-desc bad" : "layout-nav-desc"}>
              {[
                p.manifest?.version,
                p.error
                  ? t({ message: "Problem", context: "plugin state" })
                  : p.enabled
                    ? t({ message: "On", context: "plugin state" })
                    : t({ message: "Off", context: "plugin state" }),
                services[p.manifest?.id ?? ""]?.state === "running" ? t({ message: "running", context: "plugin state" }) : "",
                p.installed ? t({ message: "installed", context: "plugin state" }) : "",
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </button>
        ))}
        {loaded && list.length === 0 && (
          <div className="layout-nav-desc plugins-none">
            <Trans>No plugins yet.</Trans>
          </div>
        )}
        <button className="plugins-refresh" onClick={() => void act(async () => {})} title={t`Read every plugin's mcs-plugin.json again`}>
          <Trans>Refresh</Trans>
        </button>
      </nav>
      <div className="system-settings plugins-body">
        {(problem || error) && <div className="system-status bad">{problem ?? error}</div>}
        {current ? <PluginDetail key={current.dir} p={current} act={act} /> : <About folder={folder} />}
      </div>
    </div>
  );
}

function About({ folder: dir }: { folder: string }) {
  const folder = dir || "…";
  return (
    <p className="muted small">
      <Trans>
        A plugin is a program outside MCS, in any language, described by an <code>mcs-plugin.json</code> in its folder. MCS runs it in its own process (no
        window, low priority, stopped if it takes too long or when MCS closes) and shows its page in a panel under the plugin's name, where it can't reach MCS,
        your files or the network. A plugin you add is turned on: only add programs you trust. Plugins in <span className="system-path-text">{folder}</span> are
        listed too, turned off until you turn them on.
      </Trans>
    </p>
  );
}

function PluginDetail({ p, act }: { p: PluginInfo; act: (f: () => Promise<unknown>) => Promise<void> }) {
  const m = p.manifest;
  const run = useStore(runsStore)[m?.id ?? ""] ?? NO_RUN;
  const dir = p.dir;
  const page = m?.page;
  const name = m?.name ?? "";
  const timeout = m?.timeoutS ?? 0;
  return (
    <section className="plugins-detail">
      <div className="system-head">
        <h3>{m?.name ?? p.dir}</h3>
        {m?.version && <span className="muted">{m.version}</span>}
        <label className="plugins-on" title={t`A plugin that is off isn't offered as a panel and can't run`}>
          <input type="checkbox" checked={p.enabled} onChange={(e) => void act(() => api.pluginSetEnabled(p.dir, e.target.checked))} />
          <Trans>Turned on</Trans>
        </label>
        {!p.installed && (
          <button onClick={() => void act(() => api.pluginRemove(p.dir))} title={t`Take it off the list (its folder stays as it is)`}>
            <Trans>Remove from list</Trans>
          </button>
        )}
      </div>
      {p.error && <div className="system-status bad plugins-error">{p.error}</div>}
      {m && (
        <>
          {m.description && <p>{m.description}</p>}
          <dl className="plugins-facts">
            <dt>
              <Trans>Folder</Trans>
            </dt>
            <dd className="system-path-text">{p.installed ? t`${dir} (installed)` : dir}</dd>
            <dt>
              <Trans>Program</Trans>
            </dt>
            <dd className="system-path-text">{p.exe ?? m.exe}</dd>
            <dt>
              <Trans>Gets</Trans>
            </dt>
            <dd>{m.inputs.length ? m.inputs.map(inputLabel).join("; ") : t`nothing from MCS`}</dd>
            <dt>
              <Trans>Page</Trans>
            </dt>
            <dd>{page ? t`${page}: right-click a tab bar, Mission > ${name}` : t({ message: "none", context: "no page" })}</dd>
            <dt>
              <Trans>Time limit</Trans>
            </dt>
            <dd>{m.service ? t`${timeout} s a run (its service has none)` : `${timeout} s`}</dd>
          </dl>
          {m.params.length > 0 && <ParamEditor p={p} params={m.params} act={act} />}
          {m.permissions.length > 0 && <Permissions p={p} asked={m.permissions} act={act} />}
          {m.service && <ServiceSection p={p} act={act} />}
          <div className="system-head plugins-run">
            <h3>
              <Trans context="heading: running the plugin">Run</Trans>
            </h3>
            <button disabled={!p.enabled || !!p.error || run.running} onClick={() => void runPlugin(m.id)}>
              <Trans>Run now</Trans>
            </button>
            <button disabled={!run.running} onClick={() => cancelPlugin(m.id)}>
              <Trans>Cancel</Trans>
            </button>
            <span className={run.failed ? "plugin-status plugin-failed" : "plugin-status"}>{run.status}</span>
          </div>
          <div className="plugins-log">
            {run.log.length === 0 && (
              <span className="muted">
                <Trans>The last run's output shows here.</Trans>
              </span>
            )}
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

function permission(perm: PluginPermission): { label: string; hint: string } {
  switch (perm) {
    case "telemetry":
      return { label: t`Vehicle telemetry`, hint: t`every vehicle's position, attitude, speeds and state, up to 10 times a second` };
    case "mission":
      return { label: t`Mission (MISSION screen)`, hint: t`the mission on the MISSION screen as you edit it (unsaved edits included)` };
    case "map":
      return { label: t`Draw on the maps`, hint: t`shapes and markers on the MISSION and FLIGHT maps, markers you can drag` };
    case "command":
      return {
        label: t`Send vehicle commands`,
        hint: t`mode, RTL, waypoint, servo / relay, parameters, arm / disarm, the mission; asks you first unless ticked below`,
      };
  }
}

/** What the plugin asks for, each granted by the user (its service and its pages are refused the rest). */
function Permissions({ p, asked, act }: { p: PluginInfo; asked: PluginPermission[]; act: (f: () => Promise<unknown>) => Promise<void> }) {
  const set = (perm: PluginPermission, on: boolean) => {
    const granted = asked.filter((a) => (a === perm ? on : p.granted.includes(a)));
    return act(() => api.pluginSetGranted(p.dir, granted));
  };
  return (
    <div className="plugins-params">
      <h4>
        <Trans>Permissions</Trans>
      </h4>
      <p className="muted small">
        <Trans>What it asks for. Its service and pages are refused what isn't ticked; a change stops its service.</Trans>
      </p>
      {asked.map((perm) => (
        <label key={perm} className="plugins-permission">
          <input type="checkbox" checked={p.granted.includes(perm)} onChange={(e) => void set(perm, e.target.checked)} />
          <span>{permission(perm).label}</span>
          <span className="muted small">{permission(perm).hint}</span>
        </label>
      ))}
      {p.granted.includes("command") && (
        <label className="plugins-permission plugins-sub" title={t`Only for a plugin you trust: its commands reach the vehicle without a question`}>
          <input type="checkbox" checked={p.sendWithoutAsking} onChange={(e) => void act(() => api.pluginSetSendWithoutAsking(p.dir, e.target.checked))} />
          <span>
            <Trans>Send without asking</Trans>
          </span>
          <span className="muted small">
            <Trans>its commands go straight to the vehicle while it is disarmed (arm and disarm still ask)</Trans>
          </span>
        </label>
      )}
      {p.granted.includes("command") && p.sendWithoutAsking && (
        <label
          className="plugins-permission plugins-sub2"
          title={t`Only for a plugin you trust in flight: its commands reach the armed vehicle without a question`}
        >
          <input
            type="checkbox"
            checked={p.sendWithoutAskingArmed}
            onChange={(e) => void act(() => api.pluginSetSendWithoutAskingArmed(p.dir, e.target.checked))}
          />
          <span>
            <Trans>…also while armed</Trans>
          </span>
          <span className="muted small">
            <Trans>in flight too; unticked, each command asks you while the vehicle is armed</Trans>
          </span>
        </label>
      )}
    </div>
  );
}

/** Its service: running or not, what it last said, Start / Stop, and whether it starts with MCS. */
function ServiceSection({ p, act }: { p: PluginInfo; act: (f: () => Promise<unknown>) => Promise<void> }) {
  const id = p.manifest!.id;
  const s = useStore(servicesStore)[id];
  const running = s?.state === "running";
  const usable = p.enabled && !p.error;
  return (
    <>
      <div className="system-head plugins-run">
        <h3>
          <Trans context="a plugin's background service">Service</Trans>
        </h3>
        <button disabled={!usable || running} onClick={() => void act(() => api.pluginServiceStart(id))}>
          <Trans context="start the service">Start</Trans>
        </button>
        <button disabled={!running} onClick={() => void act(() => api.pluginServiceStop(id))}>
          <Trans context="stop the service">Stop</Trans>
        </button>
        <span className={s?.state === "failed" ? "plugin-status plugin-failed" : "plugin-status"}>
          {s
            ? s.status || (running ? t({ message: "Running", context: "service state" }) : t({ message: "Stopped", context: "service state" }))
            : t({ message: "Not started", context: "service state" })}
        </span>
      </div>
      <label className="plugins-permission" title={t`Started a few seconds after MCS opens, while the plugin is turned on`}>
        <input type="checkbox" checked={p.autostart} onChange={(e) => void act(() => api.pluginSetAutostart(p.dir, e.target.checked))} />
        <span>
          <Trans>Start with MCS</Trans>
        </span>
        <span className="muted small">
          <Trans>runs beside MCS from when it opens until it closes</Trans>
        </span>
      </label>
    </>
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
        const setting = q.label;
        if (d === "" || !Number.isFinite(n)) throw new Error(t`${setting}: type a number`);
        const si = q.quantity ? toSI(q.quantity, n) : n;
        if ((q.min != null && si < q.min) || (q.max != null && si > q.max)) {
          const show = (x?: number | null) => (x == null ? "…" : String(+(q.quantity ? convert(q.quantity, x) : x).toFixed(4)));
          const min = show(q.min);
          const max = show(q.max);
          if (q.quantity) {
            const symbol = unit(q.quantity, units).label;
            throw new Error(t`${setting}: ${min} to ${max} ${symbol}`);
          }
          throw new Error(t`${setting}: ${min} to ${max}`);
        }
        out[q.id] = si;
      } else out[q.id] = String(d);
    }
    return out;
  };

  return (
    <div className="plugins-params">
      <h4>
        <Trans>Settings</Trans>
      </h4>
      {params.map((q) => (
        <label key={q.id} className="plugins-param" title={q.help || undefined}>
          <span>{q.label}</span>
          {q.type === "flag" ? (
            <input type="checkbox" checked={draft[q.id] === true} onChange={(e) => setDraft({ ...draft, [q.id]: e.target.checked })} />
          ) : q.type === "choice" ? (
            <select value={String(draft[q.id])} onChange={(e) => setDraft({ ...draft, [q.id]: e.target.value })}>
              {q.choices.map((c) => (
                <option key={c.value} value={c.value}>
                  {c.label}
                </option>
              ))}
            </select>
          ) : (
            <span className="plugins-param-value">
              <input
                type={q.type === "number" ? "number" : "text"}
                step="any"
                value={String(draft[q.id])}
                onChange={(e) => setDraft({ ...draft, [q.id]: e.target.value })}
              />
              {q.quantity && <span className="muted">{unit(q.quantity, units).label}</span>}
            </span>
          )}
          {q.help && <span className="muted small">{q.help}</span>}
        </label>
      ))}
      <div className="plugins-param-buttons">
        <button disabled={!dirty} onClick={() => void act(() => api.pluginSetValues(p.dir, values()))}>
          <Trans>Save settings</Trans>
        </button>
        <button disabled={!dirty} onClick={() => setDraft(initial)}>
          <Trans>Undo changes</Trans>
        </button>
        <button onClick={() => void act(() => api.pluginSetValues(p.dir, {}))} title={t`Every setting back to the plugin's default`}>
          <Trans>Defaults</Trans>
        </button>
      </div>
    </div>
  );
}
