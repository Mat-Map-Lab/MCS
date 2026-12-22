// PLAN "Mission Graph": the mission (the vehicle list, whatever the plan mode) as a graph along its
// route, one of several (graphs.ts): height above terrain, altitude over the terrain, climb angle,
// distance and elevation angle from home, turns. The ground is looked up as the mission table
// does (terrainLegs.ts useGroundLookup: one cache). Hover: the values there, and the leg lights
// on the PLAN map as when hovered in the table; click: selects the nearest waypoint.
// Each copy picks its own graph (setting `plan.graph`).
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useStore, useThrottledStore } from "../../core/store";
import { type Units, convert, formatQ, unit, useUnits } from "../../core/units";
import { paramStore } from "../../vehicle/paramStore";
import { PLANE, catalogStore } from "../../mission/catalog";
import { useFallbackValues } from "../../mission/fallbacks";
import { climbLimits } from "../../mission/pitchLimits";
import { missionJumps } from "../../mission/jumps";
import { firstSeq, graphCursorStore, litLegsStore, planStore, rallyStore, select, selectedUids, usePlanFamily } from "../../mission/planStore";
import { routeLegs, routePoints, routeProfile } from "../../mission/profile";
import { missionRadii } from "../../mission/radii";
import { ALT_SLOPE_MIN_DEFAULT, groundAt, groundNear, loiterPaths, useClearance, useGroundLookup } from "../../mission/terrainLegs";
import { hasTerrainWaypoint, terrainOffStore } from "../../mission/terrainOff";
import { usePanelSetting } from "../instances";
import {
  GRAPHS,
  type Graph,
  type GraphKind,
  type RouteMark,
  type YQuantity,
  buildGraph,
  isGraphKind,
  niceTicks,
  routeMarks,
  terrainAssumption,
  yRange,
} from "./graphs";
import { useGroundCheck } from "../../mission/groundCheck";
import graphCss from "./graph.css?inline";
import { GraphTip } from "./GraphTip";

/** The panel's styles, put into the window that shows it: the code (and so the CSS) loads when
 *  the panel first shows, and a pop-out opened before that never got it (dockview copies the
 *  main window's styles only when it opens one). */
function ensureGraphCss(doc: Document | undefined) {
  if (!doc || doc.getElementById("mcs-graph-css")) return;
  const style = doc.createElement("style");
  style.id = "mcs-graph-css";
  style.textContent = graphCss;
  doc.head.appendChild(style);
}

/** Room round the plot for the axes' labels (px). */
const PAD = { left: 52, right: 12, top: 18, bottom: 24 };

/** The x axis's unit: a route is usually kilometers (miles) long, meters (feet) when short. */
function xUnit(lengthM: number, units: Units): { units: Units; label: string } {
  if (units.dist === "m" && lengthM >= 2000) return { units, label: "km" };
  if (units.dist === "ft" && lengthM >= 1609.344) return { units: { ...units, dist: "mi" }, label: "mi" };
  return { units, label: unit("dist", units).label };
}

/** A distance along the route in the x axis's unit (km: meters / 1000). */
const xValue = (m: number, x: { units: Units; label: string }) => (x.label === "km" ? m / 1000 : convert("dist", m, x.units));

function formatY(q: YQuantity, v: number, units: Units): string {
  if (q === "deg") return `${v.toFixed(1)}°`;
  return formatQ(q, v, 0, units);
}
const yShown = (q: YQuantity, v: number, units: Units) => (q === "deg" ? v : convert(q, v, units));
const ySI = (q: YQuantity, v: number, units: Units) => (q === "deg" ? v : v / convert(q, 1, units));

export function MissionGraphPanel() {
  const [saved, setKind] = usePanelSetting<GraphKind>("plan.graph", "agl");
  const kind: GraphKind = isGraphKind(saved) ? saved : "agl";
  const plan = useThrottledStore(planStore, 100);
  const rallyPlan = useThrottledStore(rallyStore, 100);
  const units = useUnits();
  const { family } = usePlanFamily();
  const fallbacks = useFallbackValues(family);
  const params = useStore(paramStore);
  const limits = useMemo(() => (params.component === null ? climbLimits(family, (n) => params.byName.get(n)?.value) : null), [params, family]);
  const slopeMin = family === PLANE ? (fallbacks.get("ALT_SLOPE_MIN") ?? ALT_SLOPE_MIN_DEFAULT) : null;

  // The number DO_JUMP targets give the first row (the same on every vehicle).
  const seq0 = firstSeq();
  // Loiter circles as the maps draw them (the parameter's radius where the firmware flies it),
  // each flown once round; left on the exit tangent where set. Which column is a radius comes from
  // the catalog, which may arrive after the mission: worked out again then.
  const catalog = useStore(catalogStore);
  const legs = useMemo(() => {
    const circles = missionRadii(plan.items, family, (n) => fallbacks.get(n));
    const rtl = { family, param: (n: string) => fallbacks.get(n), rally: rallyPlan.items };
    return routeLegs(plan.home, plan.items, missionJumps(plan.home, plan.items, family, seq0), loiterPaths(plan.items, family, circles), rtl);
    // `catalog`: the columns missionRadii reads.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [plan.home, plan.items, rallyPlan.items, family, seq0, fallbacks, catalog]);
  const points = useMemo(() => routePoints(legs), [legs]);
  const groundVersion = useGroundLookup(points);
  const homeAlt = legs.length ? legs[0].a.alt : null;
  const profile = useMemo(
    () => routeProfile(legs, homeAlt, (lat, lon) => groundAt(lat, lon), slopeMin, groundNear),
    // `groundVersion`: more of the ground is known.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [legs, homeAlt, slopeMin, groundVersion],
  );
  // The ground check's marks (as the mission table and the PLAN map show them), on the route.
  const { marks: groundMarks } = useGroundCheck(plan.home, plan.items, family, seq0, true, rallyPlan.items);
  const marks = useMemo(() => routeMarks(profile, groundMarks), [profile, groundMarks]);
  const cautionM = useClearance();
  const cautionText = formatQ("alt", cautionM, 0, units);
  const graph = useMemo(() => buildGraph(kind, profile, limits, { m: cautionM, text: cautionText }), [kind, profile, limits, cautionM, cautionText]);

  const homeSet = !!plan.home && (plan.home.x !== 0 || plan.home.y !== 0);
  const off = useStore(terrainOffStore);
  const assumption = terrainAssumption(kind, hasTerrainWaypoint(plan.items), off);
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => ensureGraphCss(root.current?.ownerDocument));
  const empty = !homeSet ? t`Set home to draw the mission along its route.` : !legs.length ? t`Add waypoints to the mission to draw it.` : null;
  const status =
    !graph.needsGround || profile.status === "ok"
      ? null
      : profile.status === "loading"
        ? t`Looking up terrain…`
        : t`No terrain data for part of the route (offline?)`;

  return (
    <div className="graph-panel" ref={root}>
      <div className="panel-toolbar">
        <select value={kind} onChange={(e) => setKind(e.target.value as GraphKind)} title={GRAPHS.find((g) => g.id === kind)?.title}>
          {GRAPHS.map((g) => (
            <option key={g.id} value={g.id} title={g.title}>
              {g.label}
            </option>
          ))}
        </select>
        {graph.series.length > 1 && (
          <span className="graph-legend">
            {graph.series.map((s) => (
              <span key={s.name}>
                <i style={{ background: s.color }} />
                {s.name}
              </span>
            ))}
          </span>
        )}
        <span className="graph-status muted">{status}</span>
      </div>
      {empty ? (
        <div className="graph-empty muted">{empty}</div>
      ) : (
        <Plot
          graph={graph}
          profile={profile}
          units={units}
          selected={selectedUids(plan)}
          itemUids={plan.items.map((it) => it.uid)}
          marks={marks}
          itemSurveys={plan.items.map((it) => it.survey)}
          surveyNames={new Map((plan.surveys ?? []).map((v) => [v.id, v.name]))}
        />
      )}
      {assumption && <div className={assumption.warn ? "graph-assumption warn" : "graph-assumption muted"}>{assumption.text}</div>}
      <div className="graph-note muted" title={graph.note}>
        {graph.note}
      </div>
    </div>
  );
}

interface PlotProps {
  graph: Graph;
  profile: ReturnType<typeof routeProfile>;
  units: Units;
  selected: number[];
  itemUids: number[];
  /** The ground check's marks on the route (graphs with `markSeries`). */
  marks: RouteMark[];
  /** The survey each item belongs to (mission/surveyRows.ts): a survey is drawn as one band. */
  itemSurveys?: (number | undefined)[];
  surveyNames?: ReadonlyMap<number, string>;
}

/** A survey band's tooltip. */
function surveyTitle(v: { label: string; first: number; last: number }): string {
  const name = v.label;
  const first = v.first + 1;
  const last = v.last + 1;
  return t`${name}: items ${first}–${last}`;
}

/** A ground check mark's tooltip. */
function markTitle(gm: RouteMark): string {
  const item = gm.index + 1;
  const text = gm.mark.text;
  return t`Item ${item}: ${text}`;
}

/** What kind of leg the hover readout is on, after its from → to. */
function legNote(leg: { jump?: number; loiter?: number }): string {
  if (leg.jump !== undefined) {
    const item = leg.jump + 1;
    return ` ${t`(jump, item ${item})`}`;
  }
  return leg.loiter !== undefined ? ` ${t`(loiter circle)`}` : "";
}

function altitudeLine(alt: string): string {
  return t`Altitude ${alt} AMSL`;
}

function waypointLine(n: number): string {
  return t`Waypoint ${n}`;
}

/** A turn's size and direction (the angle as shown). */
function TurnLine({ angle, value }: { angle: string; value: number }) {
  if (value > 0)
    return (
      <Trans>
        <b>{angle}</b> right
      </Trans>
    );
  if (value < 0)
    return (
      <Trans>
        <b>{angle}</b> left
      </Trans>
    );
  return (
    <Trans>
      <b>{angle}</b> straight on
    </Trans>
  );
}

function inOutLine(legIn: string, legOut: string): string {
  return t`${legIn} in, ${legOut} out`;
}

/** Rough width of a waypoint label (11 px tabular figures), for keeping labels apart. */
const labelW = (text: string) => text.length * 6.6 + 6;

/** The element's size, kept up to date. */
function useSize(box: React.RefObject<HTMLDivElement | null>) {
  const [size, setSize] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const fit = () => {
      ensureGraphCss(el.ownerDocument); // moved into a pop-out: its size changes
      setSize({ w: el.clientWidth, h: el.clientHeight });
    };
    fit();
    // Next frame: resizing the SVG inside the observer's callback would loop it.
    let frame = 0;
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(fit);
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [box]);
  return size;
}

function Plot(props: PlotProps) {
  return props.graph.bars ? <BarPlot {...props} /> : <LinePlot {...props} />;
}

/** Lights the legs on the PLAN map while hovered here (as a hovered row in the table does). */
function useLitLegs(legs: number[]) {
  const key = legs.join(",");
  useEffect(() => {
    if (!key) return;
    litLegsStore.set({ ...litLegsStore.get(), hovered: key.split(",").map(Number) });
    return () => litLegsStore.set({ ...litLegsStore.get(), hovered: [] });
  }, [key]);
}

/** Shows the point on the PLAN map while hovered here. */
function useGraphCursor(p: { lat: number; lon: number } | null) {
  const lat = p?.lat;
  const lon = p?.lon;
  useEffect(() => {
    if (lat === undefined || lon === undefined) return;
    graphCursorStore.set({ lat, lon });
    return () => graphCursorStore.set(null);
  }, [lat, lon]);
}

/** Series along the route, over its distance. */
function LinePlot({ graph, profile, units, selected, itemUids, marks, itemSurveys = [], surveyNames }: PlotProps) {
  const box = useRef<HTMLDivElement>(null);
  const size = useSize(box);
  const [hover, setHover] = useState<number | null>(null);

  // A jump's leg lights its jump line (by the DO_JUMP's index).
  const hl = hover === null ? undefined : profile.legs[profile.points[hover]?.leg];
  const hoverLeg = hl ? (hl.jump ?? hl.to) : null;
  useLitLegs(hoverLeg === null ? [] : [hoverLeg]);
  useGraphCursor(hover === null ? null : (profile.points[hover] ?? null));

  const { w, h } = size;
  const pw = Math.max(1, w - PAD.left - PAD.right);
  const ph = Math.max(1, h - PAD.top - PAD.bottom);
  const x = xUnit(profile.length, units);
  const [ylo, yhi] = yRange(graph);
  const sx = (s: number) => PAD.left + (profile.length > 0 ? (s / profile.length) * pw : 0);
  const sy = (v: number) => PAD.top + (1 - (v - ylo) / (yhi - ylo)) * ph;
  const bottom = PAD.top + ph;

  const xTicks = niceTicks(0, xValue(profile.length, x), Math.max(2, Math.floor(pw / 80)));
  const shownLo = yShown(graph.y, ylo, units);
  const shownHi = yShown(graph.y, yhi, units);
  const yTicks = niceTicks(shownLo, shownHi, Math.max(2, Math.floor(ph / 40)));
  const xPerM = profile.length > 0 ? xValue(profile.length, x) / profile.length : 1;

  /** Each series as path data, broken where a value is missing. */
  const paths = graph.series.map((s) => {
    let line = "";
    let area = "";
    let run: [number, number][] = [];
    const flush = () => {
      if (run.length) {
        line += run.map(([px, py], k) => `${k ? "L" : "M"}${px.toFixed(1)},${py.toFixed(1)}`).join("");
        if (s.area)
          area +=
            `M${run[0][0].toFixed(1)},${bottom}` +
            run.map(([px, py]) => `L${px.toFixed(1)},${py.toFixed(1)}`).join("") +
            `L${run[run.length - 1][0].toFixed(1)},${bottom}Z`;
      }
      run = [];
    };
    s.values.forEach((v, k) => {
      if (v === null) flush();
      else run.push([sx(profile.points[k].s), sy(v)]);
    });
    flush();
    return { s, line, area };
  });

  /** DO_JUMP legs (the route takes each jump once) and loiter laps: where each runs along the x
   *  axis, as a band, a bracket and a label. */
  const jumps = profile.legs.flatMap((l): { kind: "jump" | "loiter"; x0: number; x1: number; text: string; title: string }[] => {
    if (l.jump === undefined && l.loiter === undefined) return [];
    const x0 = sx(l.s0);
    const x1 = sx(l.s0 + l.samples[l.samples.length - 1].s);
    // As much of the label as fits over the leg.
    const fit = (full: string, short: string, mark: string) => (x1 - x0 >= full.length * 6.2 + 8 ? full : x1 - x0 >= short.length * 6.2 + 8 ? short : mark);
    if (l.loiter !== undefined) {
      const item = l.loiter + 1;
      const exits = l.b.lat !== l.a.lat || l.b.lon !== l.a.lon;
      return [
        {
          kind: "loiter",
          x0,
          x1,
          text: fit(t`Loiter ${item}, once round`, t`Loiter ${item}`, "⟳"),
          title: exits
            ? t`Loiter (item ${item}): its circle flown once round, from where the leg in reaches it on to where it leaves on the exit tangent.`
            : t`Loiter (item ${item}): its circle flown once round, from where the leg in reaches it.`,
        },
      ];
    }
    const jumpItem = l.jump! + 1;
    const target = l.to + 1;
    const fromItem = l.from + 1;
    return [
      {
        kind: "jump",
        x0,
        x1,
        text: fit(t`Jump (item ${jumpItem}) to ${target}`, t`Jump ${target}`, "↩"),
        title:
          l.from < 0
            ? t`DO_JUMP (item ${jumpItem}): from home back to item ${target}. The loop is drawn once more after it.`
            : t`DO_JUMP (item ${jumpItem}): from item ${fromItem} back to item ${target}. The loop is drawn once more after it.`,
      },
    ];
  });
  /** The jump bracket's line, inside the top of the plot. */
  const jumpY = PAD.top + 14;

  const selectedIdx = new Set(selected.map((uid) => itemUids.indexOf(uid)));
  /** Every waypoint along the route (a click picks the nearest). */
  const allWps = profile.waypoints.map((wp) => ({ wp, px: sx(wp.s) }));
  /** A survey's waypoints, flown one after another: one band, labeled with its name, instead of a
   *  line and a number each. */
  const surveys: { id: number; x0: number; x1: number; first: number; last: number; sel: boolean; label: string }[] = [];
  for (const { wp, px } of allWps) {
    const id = wp.index >= 0 ? itemSurveys[wp.index] : undefined;
    if (id === undefined) continue;
    const cur = surveys[surveys.length - 1];
    // The next waypoint of the same block (the rows between are its camera commands); a jump
    // back into it starts a new band.
    if (cur && cur.id === id && wp.index > cur.last && itemSurveys.slice(cur.last + 1, wp.index).every((g) => g === id)) {
      cur.x1 = px;
      cur.last = wp.index;
    } else surveys.push({ id, x0: px, x1: px, first: wp.index, last: wp.index, sel: selectedIdx.has(wp.index), label: surveyNames?.get(id) ?? t`Survey` });
  }
  /** Labels, placed so none overlap: the selected first, then surveys, then the rest in order. */
  const placed: [number, number][] = [];
  const place = (px: number, text: string) => {
    const half = labelW(text) / 2;
    if (placed.some(([a, b]) => px + half > a && px - half < b)) return false;
    placed.push([px - half, px + half]);
    return true;
  };
  const wps = allWps
    .filter(({ wp }) => wp.index < 0 || itemSurveys[wp.index] === undefined)
    .map(({ wp, px }) => ({
      wp,
      px,
      show: false,
      label: wp.index < 0 ? t({ message: "H", context: "graph label: home (one letter)" }) : String(wp.index + 1),
      sel: selectedIdx.has(wp.index),
    }));
  const surveyLabels = surveys.map((v) => ({ v, show: false }));
  for (const w of wps) if (w.sel) w.show = place(w.px, w.label);
  for (const l of surveyLabels) l.show = place((l.v.x0 + l.v.x1) / 2, l.v.label);
  for (const w of wps) if (!w.sel) w.show = place(w.px, w.label);

  /** The profile point nearest the mouse (binary search on s). */
  const pointAt = (clientX: number) => {
    const r = box.current!.getBoundingClientRect();
    const s = ((clientX - r.left - PAD.left) / pw) * profile.length;
    const pts = profile.points;
    let lo = 0;
    let hi = pts.length - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (pts[mid].s < s) lo = mid;
      else hi = mid;
    }
    return Math.abs(pts[lo].s - s) <= Math.abs(pts[hi].s - s) ? lo : hi;
  };
  const onClick = (e: React.MouseEvent) => {
    const r = box.current!.getBoundingClientRect();
    const px = e.clientX - r.left;
    let best: (typeof allWps)[number] | null = null;
    for (const w of allWps) if (w.wp.index >= 0 && (!best || Math.abs(w.px - px) < Math.abs(best.px - px))) best = w;
    if (best) select(itemUids[best.wp.index], "mission");
  };

  const hp = hover !== null ? profile.points[hover] : null;
  const leg = hp ? profile.legs[hp.leg] : null;
  const tipLeft = hp ? sx(hp.s) : 0;

  return (
    <div
      className="graph-plot"
      ref={box}
      onMouseMove={(e) => profile.points.length && setHover(pointAt(e.clientX))}
      onMouseLeave={() => setHover(null)}
      onClick={onClick}
    >
      {w > 0 && h > 0 && (
        <svg width={w} height={h} role="img" aria-label={t`Mission graph`}>
          {/* Grid and axes, recessive. */}
          {yTicks.map((tick) => {
            const py = sy(ySI(graph.y, tick, units));
            return (
              <g key={`y${tick}`}>
                <line className="graph-grid" x1={PAD.left} x2={PAD.left + pw} y1={py} y2={py} />
                <text className="graph-tick" x={PAD.left - 4} y={py} textAnchor="end" dominantBaseline="middle">
                  {graph.y === "deg" ? `${tick}°` : tick}
                </text>
              </g>
            );
          })}
          {xTicks.map((tick) => (
            <text key={`x${tick}`} className="graph-tick" x={sx(tick / xPerM)} y={bottom + 14} textAnchor="middle">
              {tick}
            </text>
          ))}
          <text className="graph-axis-unit" x={4} y={10}>
            {graph.y === "deg" ? "deg" : unit(graph.y, units).label}
          </text>
          <text className="graph-axis-unit" x={PAD.left + pw} y={h - 2} textAnchor="end">
            {x.label}
          </text>

          {/* DO_JUMP legs and loiter laps: a faint band behind everything. */}
          {jumps.map((j, k) => (
            <rect key={`jb${k}`} className={`graph-${j.kind}-band`} x={j.x0} y={PAD.top} width={Math.max(0, j.x1 - j.x0)} height={ph} />
          ))}

          {/* Reference lines (limits, the ground). */}
          {graph.refs.map((r) => {
            const py = sy(r.y);
            return (
              <g key={r.label}>
                {r.shadeBelow && py < bottom && (
                  <rect x={PAD.left} y={Math.max(PAD.top, py)} width={pw} height={bottom - Math.max(PAD.top, py)} fill={r.color} opacity={0.12} />
                )}
                <line x1={PAD.left} x2={PAD.left + pw} y1={py} y2={py} stroke={r.color} strokeWidth={1} strokeDasharray={r.dashed ? "4 3" : undefined} />
                <text className="graph-ref-label" x={PAD.left + pw - 2} y={r.shadeBelow ? py + 12 : py - 3} textAnchor="end">
                  {r.label}
                </text>
              </g>
            );
          })}

          {/* Surveys: a band from their first waypoint to their last, named (selected: brighter). */}
          {surveyLabels.map(({ v, show }, k) => (
            <g key={`s${k}`}>
              <title>{surveyTitle(v)}</title>
              <rect
                className={v.sel ? "graph-survey-band graph-survey-sel" : "graph-survey-band"}
                x={v.x0}
                y={PAD.top}
                width={Math.max(1, v.x1 - v.x0)}
                height={bottom - PAD.top}
              />
              <line className="graph-survey-edge" x1={v.x0} x2={v.x0} y1={PAD.top} y2={bottom} />
              <line className="graph-survey-edge" x1={v.x1} x2={v.x1} y1={PAD.top} y2={bottom} />
              {show && (
                <text className="graph-survey-label" x={(v.x0 + v.x1) / 2} y={PAD.top - 5} textAnchor="middle">
                  {v.label}
                </text>
              )}
            </g>
          ))}

          {/* Waypoints: a faint line each, labeled where there is room; the selected ones in the accent color. */}
          {wps.map(({ px, show, label, sel }, k) => (
            <g key={`w${k}`}>
              <line className={sel ? "graph-wp graph-wp-sel" : "graph-wp"} x1={px} x2={px} y1={PAD.top} y2={bottom} />
              {show && (
                <text className={sel ? "graph-wp-label graph-wp-sel-label" : "graph-wp-label"} x={px} y={PAD.top - 5} textAnchor="middle">
                  {label}
                </text>
              )}
            </g>
          ))}

          {paths.map(({ s, line, area }) => (
            <g key={s.name}>
              {area && <path d={area} fill={s.color} opacity={0.25} />}
              <path
                d={line}
                fill="none"
                stroke={s.color}
                strokeWidth={s.dashed ? 1 : 2}
                strokeDasharray={s.dashed ? "4 3" : undefined}
                strokeLinejoin="round"
                strokeLinecap="round"
              />
            </g>
          ))}

          {/* DO_JUMP legs and loiter laps: a bracket along the top, labeled. */}
          {jumps.map((j, k) => (
            <g key={`jl${k}`}>
              <title>{j.title}</title>
              <path className={`graph-${j.kind}-bracket`} d={`M${j.x0 + 1},${jumpY + 5}V${jumpY}H${j.x1 - 1}V${jumpY + 5}`} />
              <text className={`graph-${j.kind}-label`} x={(j.x0 + j.x1) / 2} y={jumpY - 3} textAnchor="middle">
                {j.text}
              </text>
            </g>
          ))}

          {/* The ground check's marks (as on the MISSION map): on the flown line; click selects the item. */}
          {graph.markSeries !== undefined &&
            marks.map((gm, k) => {
              const v = graph.series[graph.markSeries!]?.values[gm.point];
              if (v === null || v === undefined) return null;
              const cx = sx(profile.points[gm.point].s);
              const cy = sy(v);
              return (
                <g
                  key={`gm${k}`}
                  className={`graph-ground-mark ${gm.mark.level}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    select(itemUids[gm.index], "mission");
                  }}
                >
                  <title>{markTitle(gm)}</title>
                  <circle cx={cx} cy={cy} r={8} />
                  <text x={cx} y={cy} textAnchor="middle" dominantBaseline="central">
                    !
                  </text>
                </g>
              );
            })}

          {/* The hover crosshair and dots. */}
          {hp && (
            <g pointerEvents="none">
              <line className="graph-cross" x1={sx(hp.s)} x2={sx(hp.s)} y1={PAD.top} y2={bottom} />
              {graph.series.map((s) => {
                const v = s.values[hover!];
                return v === null ? null : <circle key={s.name} cx={sx(hp.s)} cy={sy(v)} r={4} fill={s.color} stroke="var(--bg-panel)" strokeWidth={2} />;
              })}
            </g>
          )}
        </svg>
      )}
      {hp && leg && (
        <GraphTip x={tipLeft} w={w}>
          <div className="muted">
            {leg.from < 0 ? t({ message: "H", context: "graph label: home (one letter)" }) : leg.from + 1} → {leg.to + 1}
            {legNote(leg)} ·{xValue(hp.s, x).toFixed(x.label === "km" || x.label === "mi" || x.label === "nm" ? 2 : 0)} {x.label}
          </div>
          {graph.series.map((s) => {
            const v = s.values[hover!];
            return (
              <div key={s.name}>
                <i style={{ background: s.color }} />
                {s.name}: <b>{v === null ? "—" : formatY(graph.y, v, units)}</b>
              </div>
            );
          })}
          {graph.y !== "alt" && hp.alt !== null && <div className="muted">{altitudeLine(formatQ("alt", hp.alt, 0, units))}</div>}
        </GraphTip>
      )}
    </div>
  );
}

/** Bars by waypoint, evenly spaced in route order (the turn at each one): its legs in and out
 *  light on the map while hovered, a click selects it. */
function BarPlot({ graph, profile, units, selected, itemUids }: PlotProps) {
  const box = useRef<HTMLDivElement>(null);
  const { w, h } = useSize(box);
  const [hover, setHover] = useState<number | null>(null);
  const bars = graph.bars ?? [];
  const legIn = (index: number) => profile.legs.find((l) => l.to === index);
  // The leg on to the next waypoint, not a loiter's lap (from and to the loiter).
  const legOut = (index: number) => profile.legs.find((l) => l.from === index && l.loiter === undefined);
  const hb = hover === null ? null : (bars[hover] ?? null);
  useLitLegs(hb ? [legIn(hb.index)?.to, legOut(hb.index)?.to].filter((v): v is number => v !== undefined) : []);
  const hbLeg = hb ? legIn(hb.index) : undefined;
  useGraphCursor(hbLeg ? hbLeg.b : null);

  const pw = Math.max(1, w - PAD.left - PAD.right);
  const ph = Math.max(1, h - PAD.top - PAD.bottom);
  const [ylo, yhi] = yRange(graph);
  const sy = (v: number) => PAD.top + (1 - (v - ylo) / (yhi - ylo)) * ph;
  const bottom = PAD.top + ph;
  const slot = pw / Math.max(1, bars.length);
  const cx = (k: number) => PAD.left + slot * (k + 0.5);
  const bw = Math.max(2, Math.min(28, slot * 0.6));
  const yTicks = niceTicks(ylo, yhi, Math.max(2, Math.floor(ph / 40)));
  const selectedIdx = new Set(selected.map((uid) => itemUids.indexOf(uid)));
  /** Labels every n bars when they would crowd. */
  const every = Math.max(1, Math.ceil(18 / slot));
  const barAt = (clientX: number) => {
    const r = box.current!.getBoundingClientRect();
    const k = Math.floor((clientX - r.left - PAD.left) / slot);
    return k >= 0 && k < bars.length ? k : null;
  };

  return (
    <div
      className="graph-plot graph-bars"
      ref={box}
      onMouseMove={(e) => setHover(barAt(e.clientX))}
      onMouseLeave={() => setHover(null)}
      onClick={(e) => {
        const k = barAt(e.clientX);
        if (k !== null) select(itemUids[bars[k].index], "mission");
      }}
    >
      {!bars.length && (
        <div className="graph-empty muted">
          <Trans>No turns: the route needs a waypoint between two others.</Trans>
        </div>
      )}
      {w > 0 && h > 0 && bars.length > 0 && (
        <svg width={w} height={h} role="img" aria-label={t`Turn at each waypoint`}>
          {yTicks.map((tick) => (
            <g key={`y${tick}`}>
              <line className="graph-grid" x1={PAD.left} x2={PAD.left + pw} y1={sy(tick)} y2={sy(tick)} />
              <text className="graph-tick" x={PAD.left - 4} y={sy(tick)} textAnchor="end" dominantBaseline="middle">
                {tick}°
              </text>
            </g>
          ))}
          <text className="graph-axis-unit" x={4} y={10}>
            deg
          </text>
          <text className="graph-axis-unit" x={PAD.left + pw} y={h - 2} textAnchor="end">
            <Trans context="x axis label of the turn graph">waypoint</Trans>
          </text>
          {hb && <rect x={cx(hover!) - slot / 2} y={PAD.top} width={slot} height={ph} fill="var(--hover)" />}
          {bars.map((b, k) => {
            // From 0 out to the value, the end away from 0 rounded (4 px), the base square.
            const y0 = sy(0);
            const y1 = sy(b.value);
            const top = Math.min(y0, y1);
            const len = Math.abs(y1 - y0);
            const r = Math.min(4, len, bw / 2);
            const x0 = cx(k) - bw / 2;
            const d =
              b.value >= 0
                ? `M${x0},${y0}V${top + r}Q${x0},${top} ${x0 + r},${top}H${x0 + bw - r}Q${x0 + bw},${top} ${x0 + bw},${top + r}V${y0}Z`
                : `M${x0},${y0}V${y1 - r}Q${x0},${y1} ${x0 + r},${y1}H${x0 + bw - r}Q${x0 + bw},${y1} ${x0 + bw},${y1 - r}V${y0}Z`;
            const sel = selectedIdx.has(b.index);
            return (
              <g key={k}>
                <path d={d} fill="var(--accent)" opacity={hb && hover !== k ? 0.6 : 1} />
                {(k % every === 0 || sel) && (
                  <text className={sel ? "graph-wp-label graph-wp-sel-label" : "graph-wp-label"} x={cx(k)} y={bottom + 14} textAnchor="middle">
                    {b.index + 1}
                  </text>
                )}
              </g>
            );
          })}
          {graph.refs.map((r) => (
            <g key={r.label}>
              <line x1={PAD.left} x2={PAD.left + pw} y1={sy(r.y)} y2={sy(r.y)} stroke={r.color} strokeWidth={1} />
            </g>
          ))}
        </svg>
      )}
      {hb && (
        <GraphTip x={cx(hover!)} w={w} gap={bw}>
          <div className="muted">{waypointLine(hb.index + 1)}</div>
          <div>
            <TurnLine angle={formatY("deg", Math.abs(hb.value), units)} value={hb.value} />
          </div>
          {legIn(hb.index) && legOut(hb.index) && (
            <div className="muted">
              {inOutLine(formatQ("dist", legIn(hb.index)!.samples.at(-1)!.s, 0, units), formatQ("dist", legOut(hb.index)!.samples.at(-1)!.s, 0, units))}
            </div>
          )}
        </GraphTip>
      )}
    </div>
  );
}
