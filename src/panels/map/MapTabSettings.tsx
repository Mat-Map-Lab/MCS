// A Map tab's settings, in the tab's right-click menu (PanelDef.tabSettings): the mode it opens in.
// The tab's title follows (mapModes.ts: the mode is the Map module's variant). Loaded at startup
// with the registry: keep it small.
import { MAP_MODES, mapModeOf, setMapMode } from "./mapModes";

export function MapTabSettings({ panelId, done }: { panelId: string; done: () => void }) {
  const current = mapModeOf(panelId);
  return (
    <div className="tab-setting" role="group" aria-label="Opens in">
      <div className="tab-setting-label">Opens in</div>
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
          {m.label}
        </button>
      ))}
    </div>
  );
}
