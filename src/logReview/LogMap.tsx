// LOG REVIEW map: where the vehicle went, as each GPS recorded it and as the EKF estimated it
// (POS), with a dot on each track at the moment pointed at on the graph. Click near a track: that
// moment on the graph. With Waypoints on: the mission as the vehicle stored it, and a mark where
// the vehicle was as each item started (.bin) or was reached (.tlog) (click: that moment). With
// Messages on: a dot where the vehicle was at each text, colored by its level (hover: what it said;
// click: that moment).
import { useEffect, useRef, useState } from "react";
import type { Feature, FeatureCollection } from "geojson";
import { type GeoJSONSource, LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker } from "maplibre-gl";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import type { ReviewPath } from "../core/types";
import { MapTypeControls, createBaseMap, useMapTypeSync } from "../panels/map/baseMap";
import { useLineColors } from "../panels/tuning/LivePlot";
import {
  ALL_LEVELS,
  LEVELS_KEY,
  MESSAGES_KEY,
  MISSION_KEY,
  SEVERITY_NAMES,
  cursorStore,
  docStore,
  fmtTime,
  indexAtOrBefore,
  isEkfPath,
  levelOf,
  missionItemLabel,
  missionVerb,
  positionAt,
  showMoment,
} from "./reviewStore";

/** Where the map was last (center, zoom). */
const VIEW_KEY = "logReview.view";
const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };
/** Most "item started" marks drawn (a long loiter mission can start the same items many times). */
const MAX_HITS = 500;
/** A message dot's color by level: the theme's, read when drawn (MapLibre paints take values, not variables). */
const LEVEL_VARS = { error: "--danger", warn: "--warn", info: "--text-muted" } as const;
/** Most messages listed when hovering dots that overlap. */
const MAX_TIP = 6;

/** The messages under the pointer, where it is in the map and the map's size (px). */
interface Tip {
  x: number;
  y: number;
  w: number;
  h: number;
  lines: { time: number; severity: string; level: string; text: string }[];
  more: number;
}

/** How near a click must be to a track to pick its moment (px). */
const PICK_PX = 12;

/** A track's color: the EKF's the first line color, each GPS the next ones. */
export function pathColor(paths: ReviewPath[], i: number, colors: string[]): string {
  const gps = paths.slice(0, i).filter((p) => !isEkfPath(p.name)).length;
  return isEkfPath(paths[i].name) ? colors[0] : colors[(1 + gps) % colors.length];
}

export function LogMap() {
  const { summary, id: logId } = useStore(docStore);
  const colors = useLineColors();
  const container = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MlMap | null>(null);
  const [ready, setReady] = useState(false);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  /** The log the map last moved to (a .tlog linked is the same log: the view stays). */
  const fitted = useRef<number | null>(null);
  const [tip, setTip] = useState<Tip | null>(null);
  useMapTypeSync(map);
  const paths = summary?.paths ?? [];
  const shown = paths.map((p, i) => ({ p, color: pathColor(paths, i, colors) })).filter(({ p }) => !hidden.has(p.name));
  const shownRef = useRef(shown);
  shownRef.current = shown;

  useEffect(() => {
    const m = createBaseMap(container.current!, VIEW_KEY);
    m.on("load", () => {
      m.addSource("log-paths", { type: "geojson", data: EMPTY });
      m.addLayer({ id: "log-paths", type: "line", source: "log-paths", paint: { "line-color": ["get", "color"], "line-width": 2.5 }, layout: { "line-join": "round", "line-cap": "round" } });
      m.addSource("log-mission", { type: "geojson", data: EMPTY });
      m.addLayer({ id: "log-mission", type: "line", source: "log-mission", paint: { "line-color": "#ffe14d", "line-width": 2, "line-dasharray": [2, 2] } });
      m.addSource("log-texts", { type: "geojson", data: EMPTY });
      m.addLayer({
        id: "log-texts",
        type: "circle",
        source: "log-texts",
        paint: { "circle-radius": 4, "circle-color": ["get", "color"], "circle-stroke-width": 1, "circle-stroke-color": "#000000" },
      });
      m.on("mousemove", "log-texts", (e) => {
        m.getCanvas().style.cursor = "pointer";
        const seen = new Set<string>();
        const all = (e.features ?? [])
          .map((f) => f.properties as { time: number; severity: string; level: string; text: string })
          .sort((a, b) => a.time - b.time)
          .filter((l) => {
            const k = `${l.time}|${l.text}`;
            return !seen.has(k) && !!seen.add(k);
          });
        const c = m.getContainer();
        setTip({ x: e.point.x, y: e.point.y, w: c.clientWidth, h: c.clientHeight, lines: all.slice(0, MAX_TIP), more: Math.max(0, all.length - MAX_TIP) });
      });
      m.on("mouseleave", "log-texts", () => {
        m.getCanvas().style.cursor = "";
        setTip(null);
      });
      m.addSource("log-cursor", { type: "geojson", data: EMPTY });
      m.addLayer({
        id: "log-cursor",
        type: "circle",
        source: "log-cursor",
        paint: { "circle-radius": 6, "circle-color": ["get", "color"], "circle-stroke-width": 2, "circle-stroke-color": "#ffffff" },
      });
      setReady(true);
    });
    m.on("click", (e: MapMouseEvent) => {
      // A message dot under the pointer: its moment (one handler, so nothing carries over).
      const dot = m.getLayer("log-texts") ? m.queryRenderedFeatures(e.point, { layers: ["log-texts"] })[0] : undefined;
      const at = dot?.properties?.time;
      if (typeof at === "number") {
        showMoment(at);
        return;
      }
      // The nearest point of a shown track, if near enough: its moment.
      let best: { d: number; t: number } | null = null;
      for (const { p } of shownRef.current) {
        for (let i = 0; i < p.time.length; i++) {
          const q = m.project([p.lon[i], p.lat[i]]);
          const d = Math.hypot(q.x - e.point.x, q.y - e.point.y);
          if (d < PICK_PX && (!best || d < best.d)) best = { d, t: p.time[i] };
        }
      }
      if (best) showMoment(best.t);
    });
    setMap(m);
    return () => m.remove();
  }, []);

  // The tracks; the map moves to them when another log opens.
  useEffect(() => {
    if (!map || !ready) return;
    const features: Feature[] = shown.map(({ p, color }) => ({
      type: "Feature",
      properties: { color },
      geometry: { type: "LineString", coordinates: p.lon.map((lon, i) => [lon, p.lat[i]]) },
    }));
    (map.getSource("log-paths") as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features });
    if (summary && fitted.current !== logId && paths.length) {
      fitted.current = logId;
      const b = new LngLatBounds();
      for (const p of paths) p.lon.forEach((lon, i) => b.extend([lon, p.lat[i]]));
      map.fitBounds(b, { padding: 40, duration: 0, maxZoom: 18 });
    }
  });

  // The mission (as stored) and where each item started.
  const [mission] = useSetting(MISSION_KEY, true);
  useEffect(() => {
    if (!map || !ready) return;
    const items = mission ? (summary?.mission ?? []).filter((i) => i.lat !== null && i.lon !== null) : [];
    const route = items.filter((i) => !i.home);
    (map.getSource("log-mission") as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features: route.length > 1 ? [{ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: route.map((i) => [i.lon!, i.lat!]) } }] : [],
    });
    const doc = map.getContainer().ownerDocument;
    const markers: Marker[] = items.map((i) => {
      const el = doc.createElement("div");
      el.className = `wp-marker ${i.home ? "home" : ""}`;
      el.textContent = i.home ? "H" : String(i.seq);
      el.title = `${i.home ? "Home" : missionItemLabel(i)} (the mission as stored)`;
      return new Marker({ element: el }).setLngLat([i.lon!, i.lat!]).addTo(map);
    });
    const hits = mission ? (summary?.missionEvents ?? []).filter((e) => e.lat !== null && e.lon !== null).slice(0, MAX_HITS) : [];
    for (const e of hits) {
      const el = doc.createElement("div");
      el.className = "log-wp-hit";
      el.textContent = String(e.seq);
      el.title = `${missionItemLabel(e)} ${missionVerb(e)} at ${fmtTime(e.time)}`;
      el.addEventListener("click", (ev) => {
        ev.stopPropagation();
        showMoment(e.time);
      });
      markers.push(new Marker({ element: el }).setLngLat([e.lon!, e.lat!]).addTo(map));
    }
    return () => markers.forEach((m) => m.remove());
  }, [map, ready, summary, mission]);

  // The texts, where the vehicle was at each, by level.
  const [messages] = useSetting(MESSAGES_KEY, true);
  const [levels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  useEffect(() => {
    if (!map || !ready) return;
    const css = getComputedStyle(map.getContainer());
    const color = (l: keyof typeof LEVEL_VARS) => css.getPropertyValue(LEVEL_VARS[l]).trim() || "#888888";
    const features: Feature[] = [];
    for (const t of messages ? (summary?.texts ?? []) : []) {
      const level = levelOf(t.severity);
      const at = levels[level] ? positionAt(summary, t.time) : null;
      if (!at) continue;
      const severity = t.severity === null ? "" : String(SEVERITY_NAMES[t.severity] ?? t.severity);
      features.push({ type: "Feature", properties: { color: color(level), time: t.time, severity, level, text: t.text }, geometry: { type: "Point", coordinates: at } });
    }
    setTip(null);
    (map.getSource("log-texts") as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features });
  }, [map, ready, summary, messages, levels]);

  // A dot on each track at the moment pointed at.
  useEffect(() => {
    if (!map || !ready) return;
    const update = () => {
      const t = cursorStore.get();
      const features: Feature[] = [];
      if (t !== null)
        for (const { p, color } of shownRef.current) {
          const i = indexAtOrBefore(p.time, t);
          if (i < 0) continue;
          features.push({ type: "Feature", properties: { color }, geometry: { type: "Point", coordinates: [p.lon[i], p.lat[i]] } });
        }
      (map.getSource("log-cursor") as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features });
    };
    update();
    return cursorStore.subscribe(update);
  }, [map, ready, hidden, colors, summary]);

  return (
    <div className="map-panel log-map">
      <div ref={container} className="map-canvas" />
      <div className="map-toolbar">
        <MapTypeControls />
      </div>
      {tip && (
        <div
          className="log-map-tip"
          role="tooltip"
          // Opens toward the side with more room, so it isn't cut off at the map's edge.
          style={{
            ...(tip.x < tip.w / 2 ? { left: tip.x + 14 } : { right: tip.w - tip.x + 14 }),
            ...(tip.y < tip.h / 2 ? { top: tip.y + 14 } : { bottom: tip.h - tip.y + 14 }),
          }}
        >
          {tip.lines.map((l, i) => (
            <div key={i}>
              <span className="log-message-time">{fmtTime(l.time)}</span>
              {l.severity && <span className={`log-severity ${l.level}`}>{l.severity}</span>}
              {l.text}
            </div>
          ))}
          {tip.more > 0 && <div className="log-map-tip-more">and {tip.more} more</div>}
        </div>
      )}
      {paths.length > 0 ? (
        <div className="log-map-legend">
          {paths.map((p, i) => (
            <label key={p.name} title={`${p.time.length.toLocaleString()} points`}>
              <input
                type="checkbox"
                checked={!hidden.has(p.name)}
                onChange={() =>
                  setHidden((h) => {
                    const n = new Set(h);
                    if (!n.delete(p.name)) n.add(p.name);
                    return n;
                  })
                }
              />
              <span className="log-swatch" style={{ background: pathColor(paths, i, colors) }} />
              {p.label}
            </label>
          ))}
        </div>
      ) : (
        summary && <div className="log-map-legend">No positions in this log</div>
      )}
    </div>
  );
}
