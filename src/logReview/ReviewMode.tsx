// The map's Review mode (panels/map/MapView.tsx; the Log Map: a Map panel opening in it, REVIEW's
// by default): where the vehicle went, as each GPS recorded it and as the EKF estimated it
// (POS), with a dot on each track at the moment pointed at (graph, messages, map). With Waypoints
// on: the mission as the vehicle stored it, and a mark where the vehicle was as each item started
// (.bin) or was reached (.ulg, .tlog). With Messages on: a dot where the vehicle was at each text,
// colored by its level. Pointing at a track, a mark, a mission item or a message dot points at its
// moment everywhere (hoverMoment); a click keeps it there (showMoment, the graph pans to it). The
// map follows the moment too: the item the vehicle was on is lit, the latest message's dot ringed.
// The log's bookmarks are numbered marks where the vehicle was (bookmarkMarks.ts); with the
// Bookmark tool (Tools column) a click on a track or a dot bookmarks its moment (where the track
// passes more than once, a menu asks which pass).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useRef, useState } from "react";
import type { Feature, FeatureCollection } from "geojson";
import { type GeoJSONSource, LngLatBounds, type Map as MlMap, type MapMouseEvent, Marker, type PointLike } from "maplibre-gl";
import { useSetting } from "../core/settings";
import { themeStore } from "../core/theme";
import { useStore } from "../core/store";
import type { MissionItem } from "../core/types";
import { useGroundCheck } from "../mission/groundCheck";
import { firstSeq, usePlanFamily } from "../mission/planStore";
import { type DataLayer, applyHiddenLayers } from "../panels/map/dataLayers";
import { GroundMarkers } from "../panels/map/groundMarks";
import { MapControls } from "../panels/map/MapControls";
import { OverlayLayer } from "../panels/map/overlayLayer";
import type { ModeChrome } from "../panels/map/MapView";
import { onStyleReady } from "../panels/map/styleReady";
import { rightDragGuard } from "../panels/map/rightDrag";
import { missionColor } from "../panels/map/missionColors";
import { useLineColors } from "../panels/tuning/LivePlot";
import {
  ALL_LEVELS,
  LEVELS_KEY,
  MESSAGES_KEY,
  MISSION_KEY,
  cursorStore,
  docStore,
  fmtTime,
  hoverMoment,
  indexAtOrBefore,
  keptMoment,
  latestAt,
  missionItemLabel,
  showMoment,
} from "./reviewStore";
import { passesNear, pathColor } from "./logGeometry";
import { BookmarkMenu, type BookmarkMenuAt } from "./BookmarkMenu";
import { bookmarkMarkEl, useBookmarkMarks } from "./bookmarkMarks";
import { BookmarkTool } from "./BookmarkTool";
import { LogLayerSections, useLogLayers } from "./logLayers";
import { lightLatest, missionEventsByTime, missionHitEl, missionHits, pointAtMoment } from "./missionHits";
import { fittedTo } from "./logShown";
import { bookmarkHere } from "./timeline";
import { type MessageDot, MessageTip, messageDots, tipLines } from "./messageDots";
import "./logReview.css";

/** The sources and layers this mode adds (taken off when the map leaves it). */
const SOURCES = ["log-paths", "log-mission", "log-texts", "log-text-now", "log-cursor"];
const EMPTY: FeatureCollection = { type: "FeatureCollection", features: [] };

/** The overlay files' style layers, hidden with the Overlays layer. */
const KML_LAYER: DataLayer[] = [{ id: "kml", label: "", layers: ["kml-overlays-"] }];
const NO_ITEMS: MissionItem[] = [];

/** The messages under the pointer, where it is in the map and the map's size (px). */
interface Tip {
  x: number;
  y: number;
  w: number;
  h: number;
  lines: ReturnType<typeof tipLines>;
}

/** How near the pointer must be to a track to pick its moment (px). */
const PICK_PX = 12;
export function ReviewMode({ map, typeKey, chrome }: { map: MlMap; typeKey: string; chrome: ModeChrome }) {
  const { summary, id: logId } = useStore(docStore);
  const theme = useStore(themeStore);
  const colors = useLineColors();
  const [ready, setReady] = useState(false);
  const layers = useLogLayers();
  const hiddenKey = layers.hidden.join();
  const [tip, setTip] = useState<Tip | null>(null);
  // Right-click: a menu for the moment there (a track's point, a message dot), as the Log Graph's.
  const [menu, setMenu] = useState<BookmarkMenuAt | null>(null);
  // The Bookmark tool: a click on a track or a dot bookmarks its moment.
  const [marking, setMarking] = useState(false);
  const markingRef = useRef(marking);
  markingRef.current = marking;
  const marks = useBookmarkMarks(layers.shown("bookmarks") || marking);
  const paths = summary?.paths ?? [];
  const shown = paths.map((p, i) => ({ p, color: pathColor(paths, i, colors) })).filter(({ p }) => layers.shown(`log:${p.name}`));
  const shownRef = useRef(shown);
  shownRef.current = shown;

  useEffect(() => {
    const m = map;
    const subs: { unsubscribe(): void }[] = [];
    // The overlay files first, so they are drawn under the log.
    const overlays = new OverlayLayer(m);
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
      m.addLayer({
        id: "log-mission",
        type: "line",
        source: "log-mission",
        paint: { "line-color": missionColor("vehicle"), "line-width": 2, "line-dasharray": [2, 2] },
      });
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
          const all = tipLines((e.features ?? []).map((f) => f.properties as MessageDot));
          if (all.length) hoverMoment(all[0].time);
          const c = m.getContainer();
          setTip({ x: e.point.x, y: e.point.y, w: c.clientWidth, h: c.clientHeight, lines: all });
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
    /** The shown tracks on screen (for passesNear). */
    const tracksOnScreen = () =>
      shownRef.current.map(({ p }) => {
        const q = p.time.map((_, i) => m.project([p.lon[i], p.lat[i]]));
        return { x: q.map((v) => v.x), y: q.map((v) => v.y), time: p.time };
      });
    // Right-click: the moment there; where the tracks pass more than once (a loiter circle), each
    // pass, to pick one first.
    // A right-drag turned the map: no menu when it is let go.
    const rightDrag = rightDragGuard(m.getCanvasContainer());
    subs.push({ unsubscribe: rightDrag.dispose });
    subs.push(
      m.on("contextmenu", (e: MapMouseEvent) => {
        e.preventDefault();
        if (rightDrag.dragged(e.originalEvent)) return;
        const dot = dotAt(e.point);
        let passes = dot !== null ? [dot] : [];
        if (dot === null && trackAt(e.point) !== null) passes = passesNear(tracksOnScreen(), e.point, PICK_PX);
        setMenu({ x: e.originalEvent.clientX, y: e.originalEvent.clientY, passes });
      }),
    );
    subs.push(
      m.on("click", (e: MapMouseEvent) => {
        // A message dot, else a track: its moment, kept (one handler, so nothing carries over).
        const dot = dotAt(e.point);
        const at = dot ?? trackAt(e.point);
        if (at === null) return;
        showMoment(at);
        if (!markingRef.current) return;
        // The Bookmark tool: that moment; where the track passes more than once, which pass.
        const passes = dot !== null ? [dot] : passesNear(tracksOnScreen(), e.point, PICK_PX);
        if (passes.length > 1) setMenu({ x: e.originalEvent.clientX, y: e.originalEvent.clientY, passes, pick: true });
        else bookmarkHere(passes[0] ?? at);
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
      overlays.remove();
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

  const showKml = layers.shown("kml");
  useEffect(() => applyHiddenLayers(map, KML_LAYER, new Set(showKml ? [] : ["kml"])), [map, showKml]);

  // The mission's path, as stored.
  const [mission] = useSetting(MISSION_KEY, true);
  useEffect(() => {
    if (!map || !ready) return;
    const route = mission ? (summary?.mission ?? []).filter((i) => i.lat !== null && i.lon !== null && !i.home) : [];
    (map.getSource("log-mission") as GeoJSONSource | undefined)?.setData({
      type: "FeatureCollection",
      features:
        route.length > 1 ? [{ type: "Feature", properties: {}, geometry: { type: "LineString", coordinates: route.map((i) => [i.lon!, i.lat!]) } }] : [],
    });
  }, [map, ready, summary, mission]);

  // Its waypoints; the one the vehicle was on at the moment pointed at is lit.
  const showWaypoints = mission && layers.shown("waypoints");
  useEffect(() => {
    if (!ready || !showWaypoints) return;
    const doc = map.getContainer().ownerDocument;
    const events = missionEventsByTime(summary);
    const itemEls = new Map<number, HTMLElement>();
    const markers = (summary?.mission ?? [])
      .filter((i) => i.lat !== null && i.lon !== null)
      .map((i) => {
        const el = doc.createElement("div");
        el.className = `wp-marker ${i.home ? "home" : ""}`;
        el.textContent = i.home ? "H" : String(i.seq);
        // The times it started: pointing at it shows the next after the moment kept, a click keeps
        // that one (click again: the time after; a loiter mission starts the same items many times).
        const times = events.filter((e) => e.seq === i.seq).map((e) => e.time);
        const name = i.home ? t({ message: "Home", context: "mission home position" }) : missionItemLabel(i);
        if (times.length) {
          const reached = events.find((e) => e.seq === i.seq)!.reached;
          const timeList = `${times
            .slice(0, 8)
            .map((time) => fmtTime(time))
            .join(", ")}${times.length > 8 ? ", …" : ""}`;
          const said = reached ? t`${name} (the mission as stored), reached at ${timeList}` : t`${name} (the mission as stored), started at ${timeList}`;
          el.title = times.length > 1 ? `${said}\n${t`Click: each time in turn`}` : said;
          pointAtMoment(el, () => times.find((time) => time > (keptMoment() ?? -Infinity)) ?? times[0]);
          itemEls.set(i.seq, el);
        } else el.title = i.home ? t`${name} (the mission as stored)` : t`${name} (the mission as stored), never started in this log`;
        return new Marker({ element: el }).setLngLat([i.lon!, i.lat!]).addTo(map);
      });
    const stop = lightLatest(
      events.map((e) => e.time),
      (i) => itemEls.get(events[i].seq),
    );
    return () => {
      stop();
      markers.forEach((m) => m.remove());
    };
  }, [map, ready, summary, showWaypoints]);

  // Where each item started or was reached.
  const showEvents = mission && layers.shown("events");
  useEffect(() => {
    if (!ready || !showEvents) return;
    const doc = map.getContainer().ownerDocument;
    const hits = missionHits(summary);
    const els = hits.map((e) => missionHitEl(doc, e, setMenu));
    // A flag off its point (its corner there), clear of the mission's own marker, which an item
    // usually starts on: both can be pointed at.
    const markers = hits.map((e, i) => new Marker({ element: els[i], anchor: "bottom-left", offset: [6, -6] }).setLngLat([e.lon, e.lat]).addTo(map));
    const stop = lightLatest(
      hits.map((e) => e.time),
      (i) => els[i],
    );
    return () => {
      stop();
      markers.forEach((m) => m.remove());
    };
  }, [map, ready, summary, showEvents]);

  // The mission's ground check, as in the 3D view.
  const showGround = mission && layers.shown("groundCheck");
  const plan = showGround ? (summary?.missionPlan ?? null) : null;
  const items = plan?.items ?? NO_ITEMS;
  const { family } = usePlanFamily();
  const { marks: groundMarks } = useGroundCheck(plan?.home ?? null, items, family, firstSeq(), plan !== null, null);
  const groundMarkers = useRef<GroundMarkers | null>(null);
  useEffect(() => {
    // No group: Flight mode's hidden vehicle mission must not hide them here.
    const g = new GroundMarkers(map, () => {});
    groundMarkers.current = g;
    return () => {
      g.remove();
      groundMarkers.current = null;
    };
  }, [map]);
  useEffect(
    () =>
      groundMarkers.current?.set(
        groundMarks,
        items.map((it, i) => ({ uid: i, x: it.x, y: it.y })),
        (i) => String(i + 1),
      ),
    [groundMarks, items, map],
  );

  // The texts, where the vehicle was at each, by level.
  const [messages] = useSetting(MESSAGES_KEY, true);
  const [levels] = useSetting(LEVELS_KEY, ALL_LEVELS);
  useEffect(() => {
    if (!map || !ready) return;
    const features: Feature[] = (messages ? messageDots(summary, levels, theme.colors) : []).map((d) => ({
      type: "Feature",
      properties: { color: d.color, time: d.time, severity: d.severity, level: d.level, text: d.text },
      geometry: { type: "Point", coordinates: [d.lon, d.lat] },
    }));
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
  }, [map, ready, hiddenKey, colors, summary]);

  // The bookmarks: a numbered mark each where the vehicle was.
  // (Shown while the Bookmark tool is down, whatever the layer says: what it adds is seen.)
  const marksKey = marks.map((b) => `${b.n}@${b.time}`).join();
  useEffect(() => {
    const doc = map.getContainer().ownerDocument;
    const placed = marks.map((b) =>
      new Marker({ element: bookmarkMarkEl(doc, b, setMenu), anchor: "bottom", offset: [0, -6] }).setLngLat([b.lon, b.lat]).addTo(map),
    );
    return () => placed.forEach((mk) => mk.remove());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, marksKey]);
  // The tool's crosshair over the map.
  useEffect(() => {
    if (!marking) return;
    const c = map.getCanvas();
    c.classList.add("bookmarking");
    return () => c.classList.remove("bookmarking");
  }, [map, marking]);

  return (
    <>
      {menu && <BookmarkMenu at={menu} container={map.getContainer()} onClose={() => setMenu(null)} />}
      {tip && <MessageTip {...tip} />}
      <MapControls
        map={map}
        typeKey={typeKey}
        tools={
          <>
            {chrome.tools}
            {summary && <BookmarkTool active={marking} onClick={() => setMarking(!marking)} />}
          </>
        }
        view={chrome.view}
        layersTop={chrome.layersTop}
        layers={<LogLayerSections layers={layers} />}
      >
        {!summary && (
          <div className="map-status">
            <Trans>No log open: LOG in the top bar opens one</Trans>
          </div>
        )}
        {summary && paths.length === 0 && (
          <div className="map-status">
            <Trans>No positions in this log</Trans>
          </div>
        )}
      </MapControls>
    </>
  );
}
