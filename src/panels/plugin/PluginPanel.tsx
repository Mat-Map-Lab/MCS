// "Plugin" panel: a plugin's page. The add-panel menu lists each plugin by name (pluginVariants);
// a panel shows the plugin it was added for, with Run on the PLAN mission, Cancel and the latest
// line. The page runs in a sandboxed iframe from its own origin (mcsplugin://): scripts only, no
// access to MCS, Tauri or the network (CSP from src-tauri/src/plugins.rs). It talks to MCS only
// through plugins/pageBridge (theme, its saved data).
import { useEffect, useRef } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { usePanelSetting } from "../instances";
import type { PanelVariants } from "../registry";
import { useStore } from "../../core/store";
import type { PluginInfo } from "../../core/types";
import { connectPage } from "../../plugins/pageBridge";
import { cancelPlugin, NO_RUN, pluginsStore, refreshPlugins, runPlugin, runsStore } from "../../plugins/pluginStore";

/** The per-copy setting naming a panel's plugin (its id). */
const PLUGIN_KEY = "plugin.panel.id";

/** Plugins a panel can show: with a page, working and turned on. */
const usable = (list: PluginInfo[]) => list.filter((p) => p.manifest?.page && p.enabled && !p.error);

/** The plugin a panel shows: its own; a panel from before plugins were listed by name has none
 *  and shows the first usable one. */
const shownPlugin = (chosen: string, list: PluginInfo[]) => (chosen ? list.find((p) => p.manifest?.id === chosen) : usable(list)[0]);

/** The add-panel menu's rows (one per usable plugin) and the panels' tab titles. */
export const pluginVariants: PanelVariants = {
  key: PLUGIN_KEY,
  list: () => usable(pluginsStore.get().list).map((p) => ({ value: p.manifest!.id, title: p.manifest!.name })),
  titleOf: (value) => shownPlugin(value, pluginsStore.get().list)?.manifest?.name ?? null,
  subscribe: (fn) => pluginsStore.subscribe(fn),
  refresh: () => void refreshPlugins(),
};

export function PluginPanel() {
  const [chosen] = usePanelSetting<string>(PLUGIN_KEY, "");
  const { loaded, list } = useStore(pluginsStore);
  const runs = useStore(runsStore);
  useEffect(() => {
    if (!loaded) void refreshPlugins();
  }, [loaded]);
  const plugin = shownPlugin(chosen, list);
  const id = plugin?.manifest?.id ?? "";
  const name = plugin?.manifest?.name ?? chosen;
  const run = runs[id] ?? NO_RUN;

  if (!loaded) return <div className="plugin-panel" />;
  if (!plugin || !usable([plugin]).length) {
    return (
      <div className="plugin-panel">
        <div className="plugin-empty muted">
          {!plugin && !chosen
            ? t`No plugin with a page is turned on. Add one, or turn one on, in SETTINGS > Plugins.`
            : !plugin
              ? t`The plugin "${chosen}" isn't in SETTINGS > Plugins any more.`
              : t`${name} is turned off or has a problem: see SETTINGS > Plugins.`}
        </div>
      </div>
    );
  }
  return (
    <div className="plugin-panel">
      <div className="plugin-bar">
        <button disabled={run.running} onClick={() => void runPlugin(id)} title={t`Run ${name} (on the mission when it reads one)`}>
          <Trans context="run a plugin">Run</Trans>
        </button>
        <button disabled={!run.running} onClick={() => cancelPlugin(id)}>
          <Trans>Cancel</Trans>
        </button>
        <span className={run.failed ? "plugin-status plugin-failed" : "plugin-status"} title={run.status}>
          {run.status}
        </span>
      </div>
      {run.page ? (
        <PluginFrame key={`${id} ${run.page}`} pluginId={id} src={run.page} title={name} />
      ) : (
        <div className="plugin-empty muted">
          <Trans>{name}: press Run to make its page.</Trans>
        </div>
      )}
    </div>
  );
}

function PluginFrame({ pluginId, src, title }: { pluginId: string; src: string; title: string }) {
  const ref = useRef<HTMLIFrameElement>(null);
  useEffect(() => (ref.current ? connectPage(ref.current, pluginId) : undefined), [pluginId]);
  return <iframe ref={ref} className="plugin-frame" src={src} sandbox="allow-scripts" title={title} />;
}
