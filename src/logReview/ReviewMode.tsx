// The map's Review mode (panels/map/MapView.tsx; the Log Map: a Map panel opening in it, REVIEW's
// by default): where the vehicle went, as each GPS recorded it and as the EKF estimated it
// (POS), with a dot on each track at the moment pointed at (graph, messages, map). With Waypoints
// on: the mission as the vehicle stored it, and a mark where the vehicle was as each item started
// (.bin) or was reached (.tlog). With Messages on: a dot where the vehicle was at each text,
// colored by its level. Pointing at a track, a mark, a mission item or a message dot points at its
// moment everywhere (hoverMoment); a click keeps it there (showMoment, the graph pans to it). The
// map follows the moment too: the item the vehicle was on is lit, the latest message's dot ringed.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Feature, FeatureCollection } from "geojson";
import { type GeoJSONSource, LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker, type PointLike } from "maplibre-gl";
import { useSetting } from "../core/settings";
import { themeStore } from "../core/theme";
import { useStore } from "../core/store";
import type { ReviewPath } from "../core/types";
import { LayerToggle, LayersSection, MapControls } from "../panels/map/MapControls";
import type { ModeChrome } from "../panels/map/MapView";
import { onStyleReady } from "../panels/map/styleReady";
import { useMenuDismiss } from "../panels/map/useMenuDismiss";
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
  hoverMoment,
  indexAtOrBefore,
  isEkfPath,
  keptMoment,
  latestAt,
  levelOf,
  missionItemLabel,
  missionVerb,
  positionAt,
  showMoment,
} from "./reviewStore";
import { bookmarkHere, playbackHere } from "./timeline";
import "./logReview.css";

/** The log each map last moved to (a .tlog linked is the same log: the view stays; a map back in
 *  Review mode doesn't move again). */
const fittedTo = new WeakMap<MlMap, number>();
/** The sources and layers this mode adds (taken off when the map leaves it). */
const SOURCES = ["log-paths", "log-mission", "log-texts", "log-text-now", "log-cursor"];
const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };
/** Most "item started" marks drawn (a long loiter mission can start the same items many times). */
const MAX_HITS = 500;
/** A message dot's color by level: the theme's (MapLibre paints take values, not CSS variables). */
const LEVEL_COLORS = { error: "danger", warn: "warn", info: "text-muted" } as const;
/** The mission's route: yellow, as on every MCS map (missionOverlay.ts), in every theme. */
const MISSION_COLOR = "#ffe14d";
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

/** How near the pointer must be to a track to pick its moment (px). */
const PICK_PX = 12;
/** Moments nearer than this are one pass (the EKF and each GPS fly it together), s. */
const SAME_PASS_S = 5;

/** Each pass of these tracks (screen points) within `px` of `pt`: the moment of its nearest point,
 *  in time order. A track that loops (a loiter circle) passes the same spot more than once. */
export function passesNear(tracks: { x: number[]; y: number[]; time: number[] }[], pt: { x: number; y: number }, px: number): number[] {
  const found: number[] = [];
  for (const tr of tracks) {
    let best: { d: number; t: number } | null = null;
    for (let i = 0; i <= tr.time.length; i++) {
      const d = i < tr.time.length ? Math.hypot(tr.x[i] - pt.x, tr.y[i] - pt.y) : Infinity;
      if (d < px) {
        if (!best || d < best.d) best = { d, t: tr.time[i] };
      } else if (best) {
        found.push(best.t);
        best = null;
      }
    }
  }
  found.sort((a, b) => a - b);
  return found.filter((t, i) => i === 0 || t - found[i - 1] >= SAME_PASS_S);
}

/** A track's color: the EKF's the first line color, each GPS the next ones. */
export function pathColor(paths: ReviewPath[], i: number, colors: string[]): string {
  const gps = paths.slice(0, i).filter((p) => !isEkfPath(p.name)).length;
  return isEkfPath(paths[i].name) ? colors[0] : colors[(1 + gps) % colors.length];
}

export function ReviewMode({ map, typeKey, chrome }: { map: MlMap; typeKey: string; chrome: ModeChrome }) {
  const { summary, id: logId } = useStore(docStore);
  const theme = useStore(themeStore);
  const colors = useLineColors();
  const [ready, setReady] = useState(false);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [tip, setTip] = useState<Tip | null>(null);
  // Right-click: a menu for the moment there (a track's point, a message dot), as the Log Graph's.
  // `passes`: the moments there (none: off the tracks); more than one: a submenu to pick one.
  const [menu, setMenu] = useState<{ x: number; y: number; passes: number[] } | null>(null);
  const [flyout, setFlyout] = useState(false);
  const container = useRef<HTMLElement | null>(map.getContainer());
  useMenuDismiss(
    menu !== null,
    () => {
      hoverMoment(null);
      setMenu(null);
    },
    container,
  );
  const paths = summary?.paths ?? [];
  const shown = paths.map((p, i) => ({ p, color: pathColor(paths, i, colors) })).filter(({ p }) => !hidden.has(p.name));
  const shownRef = useRef(shown);
  shownRef.current = shown;

  useEffect(() => {
    const m = map;
    const subs: { unsubscribe(): void }[] = [];
    const cancel = onStyleReady(m, () => {
      m.addSource("log-paths", { type: "geojson", data: EMPTY });
      m.addLayer({
        id: "log-paths",
        type: "line",
        source: "log-paths",
        paint: { "line-color": ["get", "color"], "line-width": 2.5 },
        layout: { "line-join": "round", "line-cap": "round" },
      });
      m.addSource("log-mission", { type: "geojson", data: EMPTY });
      m.addLayer({ id: "log-mission", type: "line", source: "log-mission", paint: { "line-color": MISSION_COLOR, "line-width": 2, "line-dasharray": [2, 2] } });
      m.addSource("log-texts", { type: "geojson", data: EMPTY });
      m.addLayer({
        id: "log-texts",
        type: "circle",
        source: "log-texts",
        paint: { "circle-radius": 4, "circle-color": ["get", "color"], "circle-stroke-width": 1, "circle-stroke-color": themeStore.get().colors.bg },
      });
      subs.push(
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
          if (all.length) hoverMoment(all[0].time);
          const c = m.getContainer();
          setTip({ x: e.point.x, y: e.point.y, w: c.clientWidth, h: c.clientHeight, lines: all.slice(0, MAX_TIP), more: Math.max(0, all.length - MAX_TIP) });
        }),
      );
      subs.push(
        m.on("mouseleave", "log-texts", () => {
          m.getCanvas().style.cursor = "";
          setTip(null);
          hoverMoment(null);
        }),
      );
      // A ring round the latest message's dot at the moment pointed at.
      m.addSource("log-text-now", { type: "geojson", data: EMPTY });
      m.addLayer({
        id: "log-text-now",
        type: "circle",
        source: "log-text-now",
        paint: { "circle-radius": 8, "circle-color": "rgba(0,0,0,0)", "circle-stroke-width": 2, "circle-stroke-color": ["get", "color"] },
      });
      m.addSource("log-cursor", { type: "geojson", data: EMPTY });
      m.addLayer({
        id: "log-cursor",
        type: "circle",
        source: "log-cursor",
        paint: { "circle-radius": 6, "circle-color": ["get", "color"], "circle-stroke-width": 2, "circle-stroke-color": themeStore.get().colors.text },
      });
      setReady(true);
    });
    /** A message dot under the pointer: its moment. */
    const dotAt = (pt: PointLike) => {
      const dot = m.getLayer("log-texts") ? m.queryRenderedFeatures(pt, { layers: ["log-texts"] })[0] : undefined;
      const at = dot?.properties?.time;
      return typeof at === "number" ? at : null;
    };
    /** The moment of the nearest point of a shown track, if near enough (null: none). */
    const trackAt = (pt: { x: number; y: number }) => {
      if (!m.getLayer("log-paths")) return null;
      // Most of the map is far from every track: ask MapLibre first, then measure.
      const box: [PointLike, PointLike] = [
        [pt.x - PICK_PX, pt.y - PICK_PX],
        [pt.x + PICK_PX, pt.y + PICK_PX],
      ];
      if (!m.queryRenderedFeatures(box, { layers: ["log-paths"] }).length) return null;
      let best: { d: number; t: number } | null = null;
      for (const { p } of shownRef.current) {
        for (let i = 0; i < p.time.length; i++) {
          const q = m.project([p.lon[i], p.lat[i]]);
          const d = Math.hypot(q.x - pt.x, q.y - pt.y);
          if (d < PICK_PX && (!best || d < best.d)) best = { d, t: p.time[i] };
        }
      }
      return best?.t ?? null;
    };
    // Right-click: the moment there; where the tracks pass more than once (a loiter circle), each
    // pass, to pick one first.
    subs.push(
      m.on("contextmenu", (e: MapMouseEvent) => {
        e.preventDefault();
        const dot = dotAt(e.point);
        let passes = dot !== null ? [dot] : [];
        if (dot === null && trackAt(e.point) !== null) {
          const tracks = shownRef.current.map(({ p }) => {
            const q = p.time.map((_, i) => m.project([p.lon[i], p.lat[i]]));
            return { x: q.map((v) => v.x), y: q.map((v) => v.y), time: p.time };
          });
          passes = passesNear(tracks, e.point, PICK_PX);
        }
        setFlyout(false);
        setMenu({ x: e.originalEvent.clientX, y: e.originalEvent.clientY, passes });
      }),
    );
    subs.push(
      m.on("click", (e: MapMouseEvent) => {
        // A message dot, else a track: its moment, kept (one handler, so nothing carries over).
        const at = dotAt(e.point) ?? trackAt(e.point);
        if (at !== null) showMoment(at);
      }),
    );
    // Along a track: its moment pointed at as the pointer moves (at most once a frame; a message
    // dot's own handler has it while on one).
    let onTrack = false;
    let frame = 0;
    let last: { x: number; y: number } | null = null;
    const win = m.getContainer().ownerDocument.defaultView ?? window;
    const scrub = () => {
      frame = 0;
      if (!last) return;
      const t = dotAt([last.x, last.y]) === null ? trackAt(last) : null;
      if (t !== null) {
        onTrack = true;
        m.getCanvas().style.cursor = "crosshair";
        hoverMoment(t);
      } else if (onTrack) {
        onTrack = false;
        if (m.getCanvas().style.cursor === "crosshair") m.getCanvas().style.cursor = "";
        if (dotAt([last.x, last.y]) === null) hoverMoment(null);
      }
    };
    subs.push(
      m.on("mousemove", (e: MapMouseEvent) => {
        // On a marker (a mission item, a mark): its own handlers have it.
        if (e.originalEvent.target !== m.getCanvas()) return;
        last = e.point;
        if (!frame) frame = win.requestAnimationFrame(scrub);
      }),
    );
    subs.push(
      m.on("mouseout", () => {
        last = null;
        if (frame) win.cancelAnimationFrame(frame);
        frame = 0;
        if (onTrack) hoverMoment(null);
        onTrack = false;
      }),
    );
    // The map leaves Review mode (or the tab closes): its layers and handlers go with it.
    return () => {
      cancel();
      if (frame) win.cancelAnimationFrame(frame);
      subs.forEach((s) => s.unsubscribe());
      if (onTrack) hoverMoment(null);
      m.getCanvas().style.cursor = "";
      for (const id of [...SOURCES].reverse()) {
        if (m.getLayer(id)) m.removeLayer(id);
        if (m.getSource(id)) m.removeSource(id);
      }
    };
  }, [map]);

  // The theme changed: the outlines follow it (the dots' own colors are set with their data).
  useEffect(() => {
    if (!map || !ready) return;
    map.setPaintProperty("log-texts", "circle-stroke-color", theme.colors.bg);
    map.setPaintProperty("log-cursor", "circle-stroke-color", theme.colors.text);
  }, [map, ready, theme]);

  // The tracks; the map moves to them when another log opens.
  useEffect(() => {
    if (!map || !ready) return;
    const features: Feature[] = shown.map(({ p, color }) => ({
      type: "Feature",
      properties: { color },
      geometry: { type: "LineString", coordinates: p.lon.map((lon, i) => [lon, p.lat[i]]) },
    }));
    (map.getSource("log-paths") as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features });
    if (summary && fittedTo.get(map) !== logId && paths.length) {
      fittedTo.set(map, logId);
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
      features:
        route.length > 1 ? [{ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: route.map((i) => [i.lon!, i.lat!]) } }] : [],
    });
    const doc = map.getContainer().ownerDocument;
    // By time (a .bin keeps file order, which can step back after a clock reset); equal times
    // keep their order.
    const events = mission ? [...(summary?.missionEvents ?? [])].sort((a, b) => a.time - b.time) : [];
    /** Point at `t` while the pointer is on `el`; a click keeps it (and not the map's click). */
    const pointable = (el: HTMLElement, t: () => number) => {
      el.addEventListener("mouseenter", () => hoverMoment(t()));
      el.addEventListener("mouseleave", () => hoverMoment(null));
      el.addEventListener("click", (ev) => {
        ev.stopPropagation();
        showMoment(t());
      });
    };
    const itemEls = new Map<number, HTMLElement>();
    const markers: Marker[] = items.map((i) => {
      const el = doc.createElement("div");
      el.className = `wp-marker ${i.home ? "home" : ""}`;
      el.textContent = i.home ? "H" : String(i.seq);
      // The times it started: pointing at it shows the next after the moment kept, a click keeps
      // that one (click again: the time after; a loiter mission starts the same items many times).
      const times = events.filter((e) => e.seq === i.seq).map((e) => e.time);
      const name = i.home ? "Home" : missionItemLabel(i);
      if (times.length) {
        const verb = missionVerb(events.find((e) => e.seq === i.seq)!);
        el.title = `${name} (the mission as stored), ${verb} at ${times
          .slice(0, 8)
          .map((t) => fmtTime(t))
          .join(", ")}${times.length > 8 ? ", …" : ""}${times.length > 1 ? "\nClick: each time in turn" : ""}`;
        pointable(el, () => times.find((t) => t > (keptMoment() ?? -Infinity)) ?? times[0]);
        itemEls.set(i.seq, el);
      } else el.title = `${name} (the mission as stored)${i.home ? "" : ", never started in this log"}`;
      return new Marker({ element: el }).setLngLat([i.lon!, i.lat!]).addTo(map);
    });
    const hits = events.filter((e) => e.lat !== null && e.lon !== null).slice(0, MAX_HITS);
    const hitEls = hits.map((e) => {
      const el = doc.createElement("div");
      el.className = "log-wp-hit";
      el.textContent = String(e.seq);
      el.title = `${missionItemLabel(e)} ${missionVerb(e)} at ${fmtTime(e.time)}`;
      pointable(el, () => e.time);
      // A flag off its point (its corner there), clear of the mission's own marker, which an item
      // usually starts on: both can be pointed at.
      markers.push(new Marker({ element: el, anchor: "bottom-left", offset: [6, -6] }).setLngLat([e.lon!, e.lat!]).addTo(map));
      return el;
    });
    // The item the vehicle was on at the moment pointed at: its last start and its marker lit.
    const hitTimes = hits.map((e) => e.time);
    const eventTimes = events.map((e) => e.time);
    let lit: HTMLElement[] = [];
    const follow = () => {
      const at = cursorStore.get();
      const h = latestAt(hitTimes, at);
      const e = latestAt(eventTimes, at);
      const now = [h >= 0 ? hitEls[h] : undefined, e >= 0 ? itemEls.get(events[e].seq) : undefined].filter((x): x is HTMLElement => !!x);
      for (const el of lit) if (!now.includes(el)) el.classList.remove("current");
      for (const el of now) el.classList.add("current");
      lit = now;
    };
    follow();
    const stop = cursorStore.subscribe(follow);
    return () => {
      stop();
      markers.forEach((m) => m.remove());
    };
  }, [map, ready, summary, mission]);

  // The texts, where the vehicle was at each, by level.
  const [messages] = useSetting(MESSAGES_KEY, true);
  const [levels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  useEffect(() => {
    if (!map || !ready) return;
    const color = (l: keyof typeof LEVEL_COLORS) => theme.colors[LEVEL_COLORS[l]];
    const features: Feature[] = [];
    for (const t of messages ? (summary?.texts ?? []) : []) {
      const level = levelOf(t.severity);
      const at = levels[level] ? positionAt(summary, t.time) : null;
      if (!at) continue;
      const severity = t.severity === null ? "" : String(SEVERITY_NAMES[t.severity] ?? t.severity);
      features.push({
        type: "Feature",
        properties: { color: color(level), time: t.time, severity, level, text: t.text },
        geometry: { type: "Point", coordinates: at },
      });
    }
    setTip(null);
    (map.getSource("log-texts") as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features });
    // The latest message's dot at the moment pointed at, ringed (as its row in the Messages list).
    const times = features.map((f) => f.properties!.time as number);
    let ringed = -2;
    const follow = () => {
      const i = latestAt(times, cursorStore.get());
      if (i === ringed) return;
      ringed = i;
      (map.getSource("log-text-now") as GeoJSONSource | undefined)?.setData({ type: "FeatureCollection", features: i < 0 ? [] : [features[i]] });
    };
    follow();
    return cursorStore.subscribe(follow);
  }, [map, ready, summary, messages, levels, theme]);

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

  const playing = menu !== null && !!playbackHere();
  return (
    <>
      {/* In the page's body: a panel kept rendered sits in a transformed layer, where a fixed
          menu would be placed from the layer's corner, not the window's. */}
      {menu &&
        createPortal(
          <div className="context-menu" role="menu" style={{ left: menu.x, top: menu.y }}>
            {menu.passes.length === 1 && <div className="menu-coords">{fmtTime(menu.passes[0], 1)}</div>}
            {menu.passes.length > 1 && playing ? (
              // Passed here more than once (a loiter circle): which pass, in a submenu.
              <div className="menu-sub" onMouseEnter={() => setFlyout(true)} onMouseLeave={() => setFlyout(false)}>
                <button role="menuitem" aria-haspopup="menu" aria-expanded={flyout} onClick={() => setFlyout(true)}>
                  Add bookmark here <span className="menu-sub-arrow">▸</span>
                </button>
                {flyout && (
                  <div className={`context-menu menu-flyout${menu.x > window.innerWidth - 420 ? " menu-flyout-left" : ""}`} role="menu">
                    {menu.passes.map((t) => (
                      <button
                        key={t}
                        role="menuitem"
                        onMouseEnter={() => hoverMoment(t)}
                        onMouseLeave={() => hoverMoment(null)}
                        onClick={() => {
                          hoverMoment(null);
                          bookmarkHere(t);
                          setMenu(null);
                        }}
                      >
                        {fmtTime(t, 1)}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            ) : (
              <button
                role="menuitem"
                disabled={!menu.passes.length || !playing}
                title={
                  !menu.passes.length
                    ? "Right-click a track or a message dot: its moment"
                    : playing
                      ? undefined
                      : "Bookmarks are of the log playing: load this log in Log Playback first"
                }
                onClick={() => {
                  bookmarkHere(menu.passes[0]);
                  setMenu(null);
                }}
              >
                Add bookmark here
              </button>
            )}
          </div>,
          map.getContainer().ownerDocument.body,
        )}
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
      <MapControls
        map={map}
        typeKey={typeKey}
        tools={chrome.tools}
        view={chrome.view}
        layersTop={chrome.layersTop}
        layers={
          paths.length > 0 && (
            <LayersSection title="Log tracks">
              {paths.map((p, i) => (
                <LayerToggle
                  key={p.name}
                  label={p.label}
                  swatch={pathColor(paths, i, colors)}
                  title={`${p.time.length.toLocaleString()} points`}
                  checked={!hidden.has(p.name)}
                  onChange={() =>
                    setHidden((h) => {
                      const n = new Set(h);
                      if (!n.delete(p.name)) n.add(p.name);
                      return n;
                    })
                  }
                />
              ))}
            </LayersSection>
          )
        }
      >
        {!summary && <div className="map-status">No log open: LOG in the top bar opens one</div>}
        {summary && paths.length === 0 && <div className="map-status">No positions in this log</div>}
      </MapControls>
    </>
  );
}
