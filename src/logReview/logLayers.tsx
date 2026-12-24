// What the Log Map draws of its own, and the switches for it in its Layers panel: one list and one
// setting for the 2D map (ReviewMode.tsx) and the 3D view (map3d/Map3dPanel.tsx), so both offer the
// same layers and a switch between them changes nothing. Mission and Messages are the Log Graph's
// own settings (its bar has them too); the rest are the map's, per tab.
import { plural, t } from "@lingui/core/macro";
import { useStore } from "../core/store";
import { useSetting } from "../core/settings";
import { usePanelSetting } from "../panels/instances";
import { LayerToggle, LayersSection } from "../panels/map/MapControls";
import { MAP_KEYS } from "../panels/map/mapModes";
import { useLineColors } from "../panels/tuning/LivePlot";
import { pathColor } from "./logGeometry";
import { MESSAGES_KEY, MISSION_KEY, docStore } from "./reviewStore";

/** The map's own layers: the mission's waypoints, where each item started or was reached, its
 *  ground check, the bookmarks, the overlay files. */
export type LogLayerId = "waypoints" | "events" | "groundCheck" | "bookmarks" | "kml";
/** A track's layer id (GPS, EKF…). */
type TrackLayerId = `log:${string}`;

const NONE: string[] = [];

export interface LogLayers {
  /** The layers hidden, by id. */
  hidden: readonly string[];
  /** Is this layer switched on? (Those of the mission are drawn only with Mission on.) */
  shown: (id: LogLayerId | TrackLayerId) => boolean;
  show: (id: LogLayerId | TrackLayerId, on: boolean) => void;
}

/** This Log Map tab's layers, the same in 2D and 3D. */
export function useLogLayers(): LogLayers {
  const [hidden, setHidden] = usePanelSetting<string[]>(MAP_KEYS.reviewHidden, NONE);
  return {
    hidden,
    shown: (id) => !hidden.includes(id),
    show: (id, on) => {
      const rest = hidden.filter((x) => x !== id);
      setHidden(on ? rest : [...rest, id]);
    },
  };
}

/** A track's tooltip: how many points it has. */
function pointsTitle(n: number): string {
  const count = n.toLocaleString();
  return plural(n, { one: `${count} point`, other: `${count} points` });
}

/** The Layers panel's sections of the Log Map, after the base map. */
export function LogLayerSections({ layers }: { layers: LogLayers }) {
  const { summary } = useStore(docStore);
  const colors = useLineColors();
  const [mission, setMission] = useSetting(MISSION_KEY, true);
  const [messages, setMessages] = useSetting(MESSAGES_KEY, true);
  const paths = summary?.paths ?? [];
  const own = (id: LogLayerId) => ({ checked: layers.shown(id), onChange: (on: boolean) => layers.show(id, on) });
  /** A layer of the mission: nothing to show with Mission off. */
  const ofMission = (id: LogLayerId, title: string) => ({
    ...own(id),
    checked: mission && layers.shown(id),
    disabled: !mission,
    title: mission ? title : t`Switch Mission on to show it`,
  });
  // A .tlog and a .ulg report the items reached, a .bin the items started.
  const reached = !!summary && summary.format !== "bin";
  return (
    <>
      {paths.length > 0 && (
        <LayersSection title={t`Log tracks`}>
          {paths.map((p, i) => (
            <LayerToggle
              key={p.name}
              label={p.label}
              swatch={pathColor(paths, i, colors)}
              title={pointsTitle(p.time.length)}
              checked={layers.shown(`log:${p.name}`)}
              onChange={(on) => layers.show(`log:${p.name}`, on)}
            />
          ))}
        </LayersSection>
      )}
      <LayersSection title={t`On this map`}>
        <LayerToggle
          label={t({ message: "Mission", context: "map layer: mission path" })}
          swatch="var(--mission-vehicle)"
          checked={mission}
          onChange={setMission}
          title={t`The log's mission (as the vehicle stored it, or as last sent in a .tlog); also on the Log Graph`}
        />
        <LayerToggle label={t`Waypoints`} {...ofMission("waypoints", t`Numbered markers at the mission's waypoints`)} />
        <LayerToggle
          label={reached ? t`Waypoints reached` : t`Waypoints started`}
          swatch="var(--accent)"
          {...ofMission(
            "events",
            reached
              ? t`A numbered flag where the vehicle was as it reached each mission item`
              : t`A numbered flag where the vehicle was as it started each mission item`,
          )}
        />
        <LayerToggle
          label={t`Terrain warnings`}
          {...ofMission(
            "groundCheck",
            t`The mission's ground check: a yellow ! where its path comes within the terrain caution distance of the ground (SYSTEM > Settings > Mission planning), a red ! where it goes into it. Point at one for why.`,
          )}
        />
        <LayerToggle
          label={t({ message: "Messages", context: "map layer: log messages" })}
          checked={messages}
          onChange={setMessages}
          title={t`A dot where the vehicle was at each message (the levels the Log Graph shows); point at one to read it`}
        />
        <LayerToggle
          label={t({ message: "Bookmarks", context: "map layer: the log's bookmarks" })}
          swatch="var(--warn)"
          {...own("bookmarks")}
          title={t`A numbered mark where the vehicle was at each of the log's bookmarks`}
        />
        <LayerToggle label={t`Overlays`} {...own("kml")} title={t`The overlay files loaded on the MISSION screen (Overlay)`} />
      </LayersSection>
    </>
  );
}
