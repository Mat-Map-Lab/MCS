// Survey mode of the Mission panel (PLAN and the DATA screen): the survey areas, and the one editor
// for a survey's settings. Each survey covers its area with a pattern of waypoints: lines,
// a crosshatch, a zigzag, rings, a spiral, a sector or an expanding square search (mission/survey.ts). In the mission it is one block of rows, one row in the
// Mission table: every change here makes its rows again where the block is, and Decompose on that
// row leaves them as plain rows (mission/surveyStore.ts). The area is drawn and edited on
// the PLAN map.
import { plural, t } from "@lingui/core/macro";
import { Plural, Trans } from "@lingui/react/macro";
import { useEffect, useMemo, useRef, useState } from "react";
import { distanceM } from "../../core/fields";
import { formatDuration } from "../../core/tlog";
import { useStore, useThrottledStore } from "../../core/store";
import { type Units, convert, toSI, useUnits } from "../../core/units";
import { ALT_FRAMES, PLANE } from "../../mission/catalog";
import { overlayStore } from "../../mission/overlays";
import { fenceStore, planStore, redo, requestPlanFit, undo, historyStore, planeLoiterRadius, usePlanFamily } from "../../mission/planStore";
import {
  type SurveyPattern,
  type SurveySettings,
  type Survey,
  MAX_RADIUS,
  MAX_LAPS,
  MAX_SKIP,
  MAX_TURN_RADIUS,
  MIN_RADIUS,
  MIN_SPACING,
  type LatLonPair,
  MAX_WIDTH,
  MIN_TURN_RADIUS,
  MIN_WIDTH,
  SECTOR_PASSES,
  areaM2,
  endsOnly,
  fliesPattern,
  isGrid,
  isLoiterTrack,
  lapsForever,
  isRings,
  isSearch,
  longestEdgeAngle,
  startCornerNames,
} from "../../mission/survey";
import {
  fenceAreas,
  getSurvey,
  inMission,
  newLineSurvey,
  newSurvey,
  overlayAreas,
  pathOf,
  removeSurvey,
  selectSurvey,
  shownSurveys,
  surveyDraftStore,
  surveyDrawingStore,
  surveyPickStore,
  surveyRows,
  surveySelStore,
  updateSurvey,
} from "../../mission/surveyStore";
import { gcsPickStore } from "../../mission/gcsEdit";
import { PositionInput } from "./PositionInput";
import { formatTotal } from "./MissionStatus";
import { PlanModeSwitch } from "./PlanModeSwitch";
import { NumCell } from "./NumCell";

const PATTERNS: { id: SurveyPattern; label: string; title: string }[] = [
  {
    id: "lines",
    get label() {
      return t({ message: "Lines", context: "survey pattern" });
    },
    get title() {
      return t`Parallel lines across the area, flown back and forth (lawnmower)`;
    },
  },
  {
    id: "crosshatch",
    get label() {
      return t({ message: "Crosshatch", context: "survey pattern" });
    },
    get title() {
      return t`The lines, then a second set at 90° to them`;
    },
  },
  {
    id: "zigzag",
    get label() {
      return t({ message: "Zigzag", context: "survey pattern" });
    },
    get title() {
      return t`Diagonal legs from side to side, with one waypoint per turn`;
    },
  },
  {
    id: "concentric",
    get label() {
      return t({ message: "Concentric", context: "survey pattern" });
    },
    get title() {
      return t`Rings inside the boundary, each \`spacing\` inside the last`;
    },
  },
  {
    id: "spiral",
    get label() {
      return t({ message: "Spiral", context: "survey pattern" });
    },
    get title() {
      return t`One continuous path winding in from the boundary (or out to it), without closing each ring`;
    },
  },
  {
    id: "sector",
    get label() {
      return t({ message: "Sector", context: "survey pattern" });
    },
    get title() {
      return t`Sector search: passes through the area's center at even angles, starting and ending there`;
    },
  },
  {
    id: "square",
    get label() {
      return t({ message: "Expanding square", context: "survey pattern" });
    },
    get title() {
      return t`Expanding square search: from the area's center outward in legs of 1, 1, 2, 2, 3, 3… spacings with 90° turns, until a leg would leave the area`;
    },
  },
  {
    id: "loops",
    get label() {
      return t({ message: "Loops", context: "survey pattern" });
    },
    get title() {
      return t`Circles across the strip, one after the other along the line, to look at each stretch from all sides`;
    },
  },
  {
    id: "racetrack",
    get label() {
      return t({ message: "Racetrack", context: "survey pattern" });
    },
    get title() {
      return t`A half-turn loiter at each end of the line, joined by legs that follow the line the turn radius to either side (a waypoint at each bend): each loiter entered on its circle and left on its tangent, lapped with DO_JUMP`;
    },
  },
  {
    id: "figure8",
    get label() {
      return t({ message: "Figure 8", context: "survey pattern" });
    },
    get title() {
      return t`A loiter at each end of the line, turning opposite ways, joined by legs that cross between them (from one end of the line to the other: bends are not followed): each loiter entered on its circle and left on its tangent, lapped with DO_JUMP`;
    },
  },
];

/** Start or cancel a pick (one pick at a time: a ground station's ends). */
const togglePick = (target: number | "new") => {
  gcsPickStore.set(null);
  surveyPickStore.set(surveyPickStore.get() === target ? null : target);
};

export function SurveyPanel() {
  const plan = useThrottledStore(planStore, 50);
  const draft = useThrottledStore(surveyDraftStore, 50);
  const surveys = shownSurveys(plan.surveys ?? [], draft);
  const selId = useStore(surveySelStore);
  const sel = surveys.find((v) => v.id === selId) ?? null;
  const picking = useStore(surveyPickStore);
  const history = useStore(historyStore);
  const fence = useStore(fenceStore);
  const overlays = useStore(overlayStore);
  const sources = useMemo(() => [...fenceAreas(fence.items), ...overlayAreas(overlays)], [fence.items, overlays]);

  const startDrawing = () => {
    const id = newSurvey();
    surveyDrawingStore.set(id);
  };
  const startLine = () => surveyDrawingStore.set(newLineSurvey());
  const startFrom = (key: string) => {
    const src = sources.find((s) => s.key === key);
    if (!src) return;
    if (src.line) newLineSurvey(src.area);
    else newSurvey(src.area);
    requestPlanFit();
  };

  return (
    <div className="wp-table-panel survey-panel">
      <div className="panel-toolbar">
        <PlanModeSwitch />
        <span className="toolbar-sep" />
        <button onClick={startDrawing} title={t`Start a survey area: click the map for each corner, then Finish (or Esc)`}>
          + <Trans>Survey polygon</Trans>
        </button>
        <button
          className={picking === "new" ? "active" : undefined}
          aria-pressed={picking === "new"}
          onClick={() => togglePick("new")}
          title={
            picking === "new"
              ? t`Click the MISSION map or a 3D map's terrain to place its center (Esc cancels)`
              : t`Survey circle: click its center, then drag its edge or type the radius; a click on an area selects it`
          }
        >
          + <Trans>Survey circle</Trans>
        </button>
        <button onClick={startLine} title={t`Start a survey line: click the map along a road, river or shore, then Finish (or Esc)`}>
          + <Trans>Survey line</Trans>
        </button>
        <select
          value=""
          onChange={(e) => startFrom(e.target.value)}
          disabled={!sources.length}
          title={
            sources.length
              ? t`Start a survey from a fence polygon, or a KML overlay's polygon or line (it is copied: changing one doesn't change the other)`
              : t`No fence polygons, KML overlay polygons or lines to start from`
          }
        >
          <option value="">{t`New from a shape…`}</option>
          {sources.map((s) => (
            <option key={s.key} value={s.key}>
              {s.label}
            </option>
          ))}
        </select>
        <span className="toolbar-sep" />
        <button onClick={() => undo()} disabled={!history.canUndo} title={t`Undo (Ctrl+Z): survey edits and their waypoints go back together`}>
          ↶ <Trans>Undo</Trans>
        </button>
        <button onClick={() => redo()} disabled={!history.canRedo} title={t`Redo (Ctrl+Y)`}>
          ↷ <Trans>Redo</Trans>
        </button>
      </div>
      <div className="survey-body">
        {surveys.length > 0 && (
          <div className="survey-list" role="listbox" aria-label={t`Surveys`}>
            {surveys.map((v) => {
              const added = inMission(v.id, plan.items);
              const name = v.name;
              return (
                <div key={v.id} className={`survey-entry ${v.id === selId ? "active" : ""}`}>
                  <button
                    role="option"
                    aria-selected={v.id === selId}
                    onClick={() => selectSurvey(v.id)}
                    title={
                      added
                        ? t`In the mission`
                        : v.line
                          ? t`Not in the mission until it has a path (at least 2 points)`
                          : t`Not in the mission until it has a path (at least 3 corners)`
                    }
                  >
                    <span className={`survey-dot ${added ? "in" : ""}`} />
                    {v.name}
                  </button>
                  <button
                    className="survey-delete"
                    aria-label={t`Delete ${name}`}
                    title={t`Delete the survey and its waypoints (Undo brings them back)`}
                    onClick={() => removeSurvey(v.id)}
                  >
                    ✕
                  </button>
                </div>
              );
            })}
          </div>
        )}
        {/* Keyed: each survey's fields start from its own values. */}
        {sel ? (
          <SurveyEditor key={sel.id} survey={sel} />
        ) : (
          <div className="panel-empty">
            <Trans>
              No surveys. <b>+ Survey polygon</b> and click the map for each corner of the area, or start from a fence or KML polygon. Once it has 3 corners it
              is in the mission; pick a pattern, spacing and altitude.
            </Trans>
          </div>
        )}
      </div>
    </div>
  );
}

/** A length field in the units chosen on SYSTEM > Settings (SI stored); the wheel steps it while focused. */
function LengthField(props: { value: number; units: Units; onCommit: (si: number, continuing?: boolean) => void; title: string; min?: number; max?: number }) {
  const { units } = props;
  return (
    <NumCell
      className="survey-num"
      value={convert("short", props.value, units)}
      decimals={1}
      wheelStep={1}
      wheelScaled
      title={props.title}
      validate={(v) => v >= (props.min ?? 0) && v <= (props.max ?? Infinity)}
      onCommit={(v, c) => props.onCommit(toSI("short", v, units), c)}
    />
  );
}

/** A speed typed in the units chosen (0 or more). */
function SpeedField(props: { value: number; units: Units; onCommit: (si: number, continuing?: boolean) => void; title: string }) {
  const { units } = props;
  return (
    <NumCell
      className="survey-num"
      value={convert("speed", props.value, units)}
      decimals={1}
      wheelStep={1}
      wheelScaled
      title={props.title}
      validate={(n) => n >= 0}
      onCommit={(n, c) => props.onCommit(toSI("speed", n, units), c)}
    />
  );
}

/** Length of a path, m (undefined: no path). */
const pathLength = (pts?: LatLonPair[]) => pts?.reduce((a, p, i) => (i ? a + distanceM(pts[i - 1][0], pts[i - 1][1], p[0], p[1]) : 0), 0);

/** Every setting of one survey (the only editor for them). */
export function SurveyEditor({ survey: v }: { survey: Survey }) {
  const units = useUnits();
  const plan = useThrottledStore(planStore, 50);
  const drawing = useStore(surveyDrawingStore);
  const picking = useStore(surveyPickStore) === v.id;
  const s = v.settings;
  const set = (patch: Partial<SurveySettings>, continuing?: boolean) => updateSurvey(v.id, { settings: patch }, { record: !continuing });
  /** A racetrack's width is two of its loiters': no wider, or tighter, than ArduPlane flies them. */
  const pickPattern = (pattern: SurveyPattern) => {
    const width = v.line && Math.min(2 * MAX_TURN_RADIUS, Math.max(2 * MIN_TURN_RADIUS, v.line.width));
    updateSurvey(v.id, { settings: { pattern }, ...(isLoiterTrack(pattern) && width !== undefined ? { line: { width } } : {}) });
  };
  const lines = isGrid(s.pattern);
  const rings = isRings(s.pattern);
  const search = isSearch(s.pattern);
  const loops = s.pattern === "loops";
  /** A racetrack or figure 8: a loiter at each end, lapped. */
  const racetrack = isLoiterTrack(s.pattern);
  /** Started from either end of the line only (loops, a racetrack). */
  const ends = endsOnly(s.pattern);
  /** Lines or a zigzag along the survey's line. */
  const along = !!v.line && lines;
  const sector = s.pattern === "sector";
  const square = s.pattern === "square";
  const zigzag = s.pattern === "zigzag";
  const path = useMemo(() => pathOf(v, plan), [v, plan]);
  const corners = useMemo(() => startCornerNames(v.area, s), [v.area, s]);
  const { at, rows } = surveyRows(v.id, plan.items);
  const firstRow = at + 1;
  const length = pathLength(path.points) ?? 0;
  const area = areaM2(v.area);
  const shortUnit = units.short === "ft" ? "ft" : "m";
  const acres = (area / 4046.8564224).toFixed(2);
  const hectares = (area / 10000).toFixed(2);
  const areaText = shortUnit === "ft" ? t`${acres} acres` : `${hectares} ha`;
  const altUnit = units.alt;
  const lastRow = firstRow + rows.length - 1;
  const { family } = usePlanFamily();
  // A plane's loops, and its rings over a circle, are loiters, and so are its turns between lines:
  // only the waypoints between them count.
  const betweenLines = s.pattern === "lines" || s.pattern === "crosshatch";
  const canLoiter = family === PLANE && (loops || betweenLines || (rings && !!v.circle));
  const loiters = canLoiter && s.loiterTurns;
  const waypoints = loiters ? rows.filter((r) => r.command === 16).length : path.points.length;
  const passes = path.passes;
  const lengthText = formatTotal(length, units);
  const cam = s.camDist > 0 ? 2 : 0;
  const longest = longestEdgeAngle(v.area);
  const finishCorners = v.line ? t`Finish points` : t`Finish corners`;
  const addCorners = v.line ? t`Add points` : t`Add corners`;
  // A search at a set speed: how long it takes, and how far its center drifts meanwhile.
  const seconds = search && s.speed > 0 ? length / s.speed : 0;
  const timeText = formatDuration(seconds);
  const driftText = s.driftSpeed > 0 ? formatTotal(Math.min(s.driftSpeed * seconds, pathLength(v.line?.points) ?? Infinity), units) : null;
  const speedUnit = units.speed;
  const loiterRadiusText = `${Math.round(convert("short", planeLoiterRadius(), units))} ${shortUnit}`;

  return (
    <div className="survey-editor">
      <div className="survey-form">
        <label>
          <Trans>Name</Trans>
        </label>
        <NameField value={v.name} latest={() => getSurvey(v.id)?.name ?? v.name} onChange={(name) => updateSurvey(v.id, { name })} />

        <label>
          <Trans context="survey area">Area</Trans>
        </label>
        <span>
          {v.circle
            ? t({ message: "Circle", context: "survey area shape" })
            : v.line
              ? plural(v.line.points.length, { one: "# point", other: "# points" })
              : plural(v.area.length, { one: "# corner", other: "# corners" })}
          {v.area.length >= 3 && <span className="muted"> · {areaText}</span>}{" "}
          {!v.circle && (
            <button
              className={drawing === v.id ? "active" : ""}
              onClick={() => surveyDrawingStore.set(drawing === v.id ? null : v.id)}
              title={
                drawing === v.id
                  ? v.line
                    ? t`Stop adding points (Esc)`
                    : t`Stop adding corners (Esc)`
                  : v.line
                    ? t`Click the map to add points at the end of this line (drag a point to move it; ⊕ on the line inserts one; right-click a point to delete it)`
                    : t`Click the map to add corners at the end of this area (drag a corner to move it; ⊕ on an edge inserts one; right-click a corner to delete it)`
              }
            >
              <span className="size-stack">
                <span>{drawing === v.id ? finishCorners : addCorners}</span>
                <span className="size-hidden" aria-hidden>
                  {finishCorners}
                </span>
                <span className="size-hidden" aria-hidden>
                  {addCorners}
                </span>
              </span>
            </button>
          )}
        </span>

        {v.circle && (
          <>
            <label>
              <Trans context="survey area">Center</Trans>
            </label>
            <span>
              <PositionInput
                name={v.name}
                at={v.circle}
                title={t`The center, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
                onSet={(lat, lon) => updateSurvey(v.id, { circle: { lat, lon } })}
              />{" "}
              <button
                className={picking ? "active" : undefined}
                aria-pressed={picking}
                onClick={() => togglePick(v.id)}
                title={
                  picking
                    ? t`Click the MISSION map or a 3D map's terrain to place its center (Esc cancels)`
                    : t`Place the center with a click on the MISSION map or a 3D map's terrain`
                }
              >
                <Trans context="button: pick a position on the map">Pick</Trans>
              </button>
            </span>

            <label>
              <Trans>Radius ({shortUnit})</Trans>
            </label>
            <LengthField
              value={v.circle.radius}
              units={units}
              min={convert("short", MIN_RADIUS, units)}
              max={convert("short", MAX_RADIUS, units)}
              onCommit={(si, c) => updateSurvey(v.id, { circle: { radius: si } }, { record: !c })}
              title={t`Distance from the center to the edge (or drag the handle on the circle's east edge). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`}
            />
          </>
        )}

        {v.line && racetrack && (
          <>
            <label>
              <Trans>Turn radius ({shortUnit})</Trans>
            </label>
            <LengthField
              value={v.line.width / 2}
              units={units}
              min={convert("short", MIN_TURN_RADIUS, units)}
              max={convert("short", MAX_TURN_RADIUS, units)}
              onCommit={(si, c) => updateSurvey(v.id, { line: { width: 2 * si } }, { record: !c })}
              title={t`Radius of the loiter at each end of the line (the strip's half width); ArduPlane rounds one over 255 m down to a multiple of 10 m, 2550 m at most. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`}
            />
          </>
        )}

        {v.line && !racetrack && (
          <>
            <label>
              <Trans>Width ({shortUnit})</Trans>
            </label>
            <LengthField
              value={v.line.width}
              units={units}
              min={convert("short", MIN_WIDTH, units)}
              max={convert("short", MAX_WIDTH, units)}
              onCommit={(si, c) => updateSurvey(v.id, { line: { width: si } }, { record: !c })}
              title={t`Width of the strip along the line, half on each side; loops and searches are as wide as it. Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`}
            />
          </>
        )}

        <label>
          <Trans context="survey pattern">Pattern</Trans>
        </label>
        <div className="mode-switch survey-pattern" role="radiogroup" aria-label={t({ message: "Pattern", context: "survey pattern" })}>
          {PATTERNS.filter((p) => fliesPattern(v, p.id)).map((p) => (
            <button
              key={p.id}
              role="radio"
              aria-checked={s.pattern === p.id}
              className={s.pattern === p.id ? "active" : ""}
              title={p.title}
              onClick={() => pickPattern(p.id)}
            >
              {p.label}
            </button>
          ))}
        </div>

        {racetrack && (
          <>
            <label>
              <Trans context="racetrack: times round">Laps</Trans>
            </label>
            <NumCell
              className="survey-num"
              value={s.laps}
              decimals={0}
              wheelStep={1}
              validate={(n) => n >= -1 && n <= MAX_LAPS}
              onCommit={(n, c) => set({ laps: Math.round(n) }, c)}
              title={t`Times round before the mission goes on. As for a DO_JUMP's repeat: -1 = forever, 0 = no DO_JUMP (once round)`}
            />
          </>
        )}

        {canLoiter && (
          <>
            <label>
              <Trans context="survey: a plane's turns flown as loiters">Loiter turns</Trans>
            </label>
            <span>
              <input
                type="checkbox"
                checked={s.loiterTurns}
                onChange={(e) => set({ loiterTurns: e.target.checked })}
                aria-label={t({ message: "Loiter turns", context: "survey: a plane's turns flown as loiters" })}
                title={
                  betweenLines
                    ? t`Turn from one line to the next with a LOITER_TURNS outside the area, back on the next line before it begins. Off: a waypoint at each end of a line`
                    : t`Fly the circles as LOITER_TURNS. Off: rings of waypoints`
                }
              />
            </span>
          </>
        )}

        {loiters && !loops && (
          <>
            <label>
              <Trans>Min turn radius ({shortUnit})</Trans>
            </label>
            <span>
              <LengthField
                value={s.turnRadius}
                units={units}
                max={convert("short", MAX_TURN_RADIUS, units)}
                onCommit={(si, c) => set({ turnRadius: si }, c)}
                title={
                  betweenLines
                    ? t`The tightest turn between lines (0 = the plane's WP_LOITER_RAD): closer lines get a teardrop turn this tight. Don't go under what the plane can turn: it may circle for good`
                    : t`The tightest circle flown as a loiter (0 = the plane's WP_LOITER_RAD); tighter ones are waypoints. Don't go under what the plane can turn: it may circle for good`
                }
              />{" "}
              {s.turnRadius === 0 && <span className="muted">WP_LOITER_RAD ({loiterRadiusText})</span>}
            </span>
          </>
        )}

        {(racetrack || (loiters && !betweenLines)) && (
          <>
            <label>
              <Trans context="mission table column">Entry tangent</Trans>
            </label>
            <span>
              <input
                type="checkbox"
                checked={s.tangentEntry}
                onChange={(e) => set({ tangentEntry: e.target.checked })}
                aria-label={t({ message: "Entry tangent", context: "mission table column" })}
                title={
                  racetrack
                    ? t`Fly in along the first loiter's circle: its first waypoint goes where the leg from the waypoint before touches the circle, going the turn's way, and that loiter turns only as far as where it is left`
                    : t`Fly into the first loiter along its circle: its first waypoint goes where the leg from the waypoint before touches the circle, going the turn's way`
                }
              />
            </span>
          </>
        )}

        {!sector && !racetrack && (
          <>
            <label>
              <Trans>Spacing ({shortUnit})</Trans>
            </label>
            <LengthField
              value={s.spacing}
              units={units}
              min={convert("short", MIN_SPACING, units)}
              onCommit={(si, c) => set({ spacing: si }, c)}
              title={
                zigzag
                  ? t`Distance between turns on the same side (at least ${MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`
                  : lines
                    ? t`Distance between lines (at least ${MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`
                    : loops
                      ? t`Distance along the line from one loop to the next (at least ${MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`
                      : square
                        ? t`Length of the first leg and distance between legs side by side (at least ${MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`
                        : t`Distance between rings (at least ${MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`
              }
            />
          </>
        )}

        {(s.pattern === "lines" || s.pattern === "crosshatch") && (
          <>
            <label>
              <Trans context="survey lines skipped between passes">Skip lines</Trans>
            </label>
            <NumCell
              className="survey-num"
              value={s.skip}
              decimals={0}
              wheelStep={1}
              validate={(n) => n >= 0 && n <= MAX_SKIP}
              onCommit={(n, c) => set({ skip: Math.round(n) }, c)}
              title={t`Lines skipped between one pass and the next, for wider turns; they are flown later (0 = in order, up to ${MAX_SKIP}). An area with few lines skips as many as it can`}
            />
          </>
        )}

        {sector && (
          <>
            <label>
              <Trans context="survey sector search">Passes</Trans>
            </label>
            <select
              value={s.sectors}
              onChange={(e) => set({ sectors: Number(e.target.value) })}
              title={t`Passes through the center (3 = the standard sector search: nine legs with 120° turns over a round area)`}
            >
              {SECTOR_PASSES.map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </select>
          </>
        )}

        {!rings && !ends && !along && (
          <>
            <label>
              <Trans context="direction of the survey lines">Angle (°)</Trans>
            </label>
            <span>
              <NumCell
                className="survey-num"
                value={s.angle}
                decimals={1}
                wheelStep={1}
                wrap={360}
                onCommit={(a, c) => set({ angle: ((a % 360) + 360) % 360 }, c)}
                title={
                  sector
                    ? t`Direction of the first leg out from the center, degrees true; for a second search over the same area, turn it by 30°. Mouse wheel while focused: steps it`
                    : square
                      ? t`Direction of the first leg out from the center, degrees true. Mouse wheel while focused: steps it`
                      : zigzag
                        ? t`Direction the legs cross the area, degrees true (0 = north / south, 90 = east / west); each leg slants from it to reach the next turn. Mouse wheel while focused: steps it`
                        : t`Direction of the lines, degrees true (0 = flown north / south, 90 = east / west). Mouse wheel while focused: steps it`
                }
              />{" "}
              {lines && !v.circle && (
                <button
                  disabled={longest === null}
                  onClick={() => longest !== null && set({ angle: longest })}
                  title={t`Lines along the area's longest edge: usually the fewest turns`}
                >
                  <Trans>Along longest edge</Trans>
                </button>
              )}
            </span>
          </>
        )}

        {search && (
          <>
            <label>
              <Trans>Search speed ({speedUnit})</Trans>
            </label>
            <SpeedField
              value={s.speed}
              units={units}
              onCommit={(si, c) => set({ speed: si }, c)}
              title={t`Speed the search is flown at, set on the vehicle (DO_CHANGE_SPEED) at its first waypoint and kept after the search (0 = left as it is). A plane's is its airspeed: in wind, the drift is matched less closely`}
            />

            <label>
              <Trans>Drift ({speedUnit})</Trans>
            </label>
            <span>
              <SpeedField
                value={s.driftSpeed}
                units={units}
                onCommit={(si, c) => set({ driftSpeed: si }, c)}
                title={
                  v.line
                    ? t`How fast what is searched for drifts along the line, from its first point (0 = it doesn't): each waypoint is moved to where its place in the pattern will be by then, and the search is repeated to the end of the line. Needs the search speed`
                    : t`How fast what is searched for drifts (0 = it doesn't): each waypoint is moved to where its place in the pattern will be by then, from when the search starts. Needs the search speed`
                }
              />{" "}
              {v.line ? (
                <span className="muted">
                  <Trans>along the line</Trans>
                </span>
              ) : (
                <>
                  <Trans context="drift: toward this direction">toward</Trans>{" "}
                  <NumCell
                    className="survey-num"
                    value={s.driftDir}
                    decimals={0}
                    wheelStep={5}
                    wrap={360}
                    onCommit={(a, c) => set({ driftDir: ((a % 360) + 360) % 360 }, c)}
                    title={t`Direction it drifts toward, degrees true (90 = to the east). Mouse wheel while focused: steps it`}
                  />
                  °
                </>
              )}
            </span>
          </>
        )}

        {lines && !(along && zigzag) && (
          <>
            <label>
              <Trans>Overshoot ({shortUnit})</Trans>
            </label>
            <LengthField
              value={s.overshoot}
              units={units}
              onCommit={(si, c) => set({ overshoot: si }, c)}
              title={t`Each line goes on past the area's edge by this much, so the turn is made outside the area`}
            />
          </>
        )}

        {!racetrack && (
          <>
            <label>
              <Trans>Edge margin ({shortUnit})</Trans>
            </label>
            <LengthField
              value={s.margin}
              units={units}
              onCommit={(si, c) => set({ margin: si }, c)}
              title={
                sector
                  ? t`Each leg ends this far inside the boundary (0 = on it)`
                  : square
                    ? t`Every leg stays at least this far inside the boundary (0 = up to it)`
                    : lines
                      ? t`The first line is this far inside the boundary (0 = on it)`
                      : t`The first ring is this far inside the boundary (0 = on it)`
              }
            />
          </>
        )}

        {v.line && !search && (
          <>
            <label>
              <Trans context="where a survey starts">Start</Trans>
            </label>
            <select
              value={String(ends && s.start !== "auto" ? s.start & 2 : s.start)}
              onChange={(e) => set({ start: e.target.value === "auto" ? "auto" : (Number(e.target.value) as 0 | 1 | 2 | 3) })}
              title={t`Which end of the line is flown first, and on which side of it (as seen from its first point)`}
            >
              <option value="auto">{t`Nearest the waypoint before it (or home)`}</option>
              {ends ? (
                <>
                  <option value="0">{t`First point`}</option>
                  <option value="2">{t`Last point`}</option>
                </>
              ) : (
                <>
                  <option value="0">{t`First point, left side`}</option>
                  <option value="1">{t`First point, right side`}</option>
                  <option value="2">{t`Last point, left side`}</option>
                  <option value="3">{t`Last point, right side`}</option>
                </>
              )}
            </select>
          </>
        )}
        {along ? null : lines ? (
          <>
            <label>
              <Trans context="where a survey starts">Start</Trans>
            </label>
            <select
              value={String(s.start)}
              onChange={(e) => set({ start: e.target.value === "auto" ? "auto" : (Number(e.target.value) as 0 | 1 | 2 | 3) })}
              title={t`Where the first line starts`}
            >
              <option value="auto">{t`Nearest the waypoint before it (or home)`}</option>
              {corners.map((name, i) => (
                <option key={i} value={i}>
                  {i % 2 ? t`${name} corner, along the other way` : t`${name} corner`}
                </option>
              ))}
            </select>
          </>
        ) : (
          <>
            <label>{rings ? <Trans context="survey rings">Rings</Trans> : <Trans context="survey sector search: which way round">Turns</Trans>}</label>
            <span>
              {rings && (
                <>
                  <select
                    value={s.rings}
                    onChange={(e) => set({ rings: e.target.value as SurveySettings["rings"] })}
                    title={t`Fly the rings from the boundary in, or from the middle out`}
                  >
                    <option value="inward">{t`Outside to inside`}</option>
                    <option value="outward">{t`Inside to outside`}</option>
                  </select>{" "}
                </>
              )}
              <select
                value={s.turn}
                onChange={(e) => set({ turn: e.target.value as SurveySettings["turn"] })}
                title={
                  s.pattern === "figure8"
                    ? t`Direction around the first loiter, as seen on the map; the second turns the other way`
                    : racetrack
                      ? t`Direction around both loiters, as seen on the map: it sets which side of the line each straight leg is on`
                      : rings || loops
                        ? t`Direction around each ring, as seen on the map`
                        : t`Direction around the center, as seen on the map (clockwise = right turns, the standard)`
                }
              >
                <option value="cw">{t`Clockwise`}</option>
                <option value="ccw">{t`Counterclockwise`}</option>
              </select>
            </span>
          </>
        )}

        <label>
          <Trans>Altitude ({altUnit})</Trans>
        </label>
        <span>
          <NumCell
            className="survey-num"
            value={convert("alt", s.alt, units)}
            decimals={1}
            wheelStep={1}
            wheelScaled
            onCommit={(a, c) => set({ alt: toSI("alt", a, units) }, c)}
            title={t`Altitude of every survey waypoint, in the frame next to it`}
          />{" "}
          <select value={s.frame} onChange={(e) => set({ frame: Number(e.target.value) })} title={t`Altitude frame of the survey's waypoints`}>
            {ALT_FRAMES.map((f) => (
              <option key={f.id} value={f.id}>
                {f.label}
              </option>
            ))}
          </select>
        </span>

        <label>
          <Trans>Camera every ({shortUnit})</Trans>
        </label>
        <LengthField
          value={s.camDist}
          units={units}
          onCommit={(si, c) => set({ camDist: si }, c)}
          title={t`DO_SET_CAM_TRIGG_DIST: the camera is triggered every this far, from the first waypoint to the last (then set back to 0). 0 = no camera commands`}
        />
      </div>

      <div className="wp-summary survey-summary">
        {path.problem ? (
          <span className="warn-text">{path.problem}</span>
        ) : racetrack ? (
          <>
            <span>
              {lapsForever(s.laps) ? (
                <Trans>
                  Laps <b>forever</b>
                </Trans>
              ) : (
                <Plural
                  // Laps flown: 0 (no DO_JUMP) is once round, as 1.
                  value={Math.max(1, s.laps)}
                  one={
                    <Trans>
                      <b>#</b> lap
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> laps
                    </Trans>
                  }
                />
              )}
            </span>
            <span>
              <Trans>
                Lap length <b>{lengthText}</b>
              </Trans>
            </span>
          </>
        ) : (
          <>
            <span>
              {cam ? (
                <Plural
                  value={waypoints}
                  one={
                    <Trans>
                      <b>#</b> waypoint + {cam} camera commands
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> waypoints + {cam} camera commands
                    </Trans>
                  }
                />
              ) : (
                <Plural
                  value={waypoints}
                  one={
                    <Trans>
                      <b>#</b> waypoint
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> waypoints
                    </Trans>
                  }
                />
              )}
            </span>
            <span>
              {sector ? (
                <Plural
                  value={passes}
                  one={
                    <Trans>
                      <b>#</b> pass
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> passes
                    </Trans>
                  }
                />
              ) : loops ? (
                <Plural
                  value={passes}
                  one={
                    <Trans>
                      <b>#</b> loop
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> loops
                    </Trans>
                  }
                />
              ) : square ? (
                <Plural
                  value={passes}
                  one={
                    <Trans>
                      <b>#</b> leg
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> legs
                    </Trans>
                  }
                />
              ) : !rings ? (
                <Plural
                  value={passes}
                  one={
                    <Trans>
                      <b>#</b> line
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> lines
                    </Trans>
                  }
                />
              ) : (
                <Plural
                  value={passes}
                  one={
                    <Trans>
                      <b>#</b> ring
                    </Trans>
                  }
                  other={
                    <Trans>
                      <b>#</b> rings
                    </Trans>
                  }
                />
              )}
            </span>
            <span>
              <Trans>
                Length <b>{lengthText}</b>
              </Trans>
            </span>
            {seconds > 0 && (
              <span>
                <Trans>
                  Time <b>{timeText}</b>
                </Trans>
              </span>
            )}
            {seconds > 0 && driftText && (
              <span>
                <Trans>
                  Drifts <b>{driftText}</b>
                </Trans>
              </span>
            )}
          </>
        )}
        {rows.length > 0 && (
          <span>
            <Trans>
              In the mission: one row, items{" "}
              <b>
                {firstRow}–{lastRow}
              </b>
            </Trans>
          </span>
        )}
      </div>
    </div>
  );
}

/** The survey's name: typed into a field of its own, so a keystroke isn't undone by the
 *  throttled snapshot the editor reads (a name changed elsewhere, or by Undo, shows when the
 *  field isn't being typed in; on blur it takes the stored name, not the snapshot's). */
function NameField({ value, latest, onChange }: { value: string; latest: () => string; onChange: (name: string) => void }) {
  const [text, setText] = useState(value);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current?.ownerDocument.activeElement !== ref.current) setText(value);
  }, [value]);
  return (
    <input
      ref={ref}
      type="text"
      className="survey-name"
      value={text}
      onBlur={() => setText(latest())}
      onChange={(e) => {
        setText(e.target.value);
        onChange(e.target.value);
      }}
    />
  );
}
