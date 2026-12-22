// A Map tab's settings, in the tab's right-click menu (PanelDef.tabSettings): its map type, the
// mode it opens in, each named as the tab is titled by it (Flight Map, Mission Map, Simulator Start,
// Log Map). The tab's title follows (mapModes.ts: the mode is the Map module's variant). Loaded at startup
// with the registry: keep it small.
import { MAP_MODES, mapModeOf, setMapMode } from "./mapModes";

export function MapTabSettings({ panelId, done }: { panelId: string; done: () => void }) {
  const current = mapModeOf(panelId);
  return (
    <div className="tab-setting" role="group" aria-label="Map type">
      <div className="tab-setting-label">Map type</div>
      {MAP_MODES.map((m) => (
        <button
          key={m.id}
          role="menuitemradio"
          aria-checked={m.id === current}
          className={m.id === current ? "checked" : undefined}
          title={m.title}
          onClick={() => {
            setMapMode(panelId, m.id);
            done();
          }}
        >
          {m.tab}
        </button>
      ))}
    </div>
  );
}
