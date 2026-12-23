// Survey mode of the Mission panel (PLAN and the DATA screen): the survey areas, and the one editor
// for a survey's settings. Each survey covers its area with a pattern of waypoints: lines,
// a crosshatch, a zigzag, rings, a spiral or a sector search (mission/survey.ts). In the mission it is one block of rows, one row in the
// Mission table: every change here makes its rows again where the block is, and Decompose on that
// row leaves them as plain rows (mission/surveyStore.ts). The area is drawn and edited on
// the PLAN map.
import { plural, t } from "@lingui/core/macro";
import { Plural, Trans } from "@lingui/react/macro";
import { useEffect, useMemo, useRef, useState } from "react";
import { distanceM } from "../../core/fields";
import { useStore, useThrottledStore } from "../../core/store";
import { type Units, convert, toSI, useUnits } from "../../core/units";
import { ALT_FRAMES } from "../../mission/catalog";
import { overlayStore } from "../../mission/overlays";
import { fenceStore, planStore, redo, requestPlanFit, undo, historyStore } from "../../mission/planStore";
import {
  type SurveyPattern,
  type SurveySettings,
  type Survey,
  MAX_RADIUS,
  MAX_SKIP,
  MIN_RADIUS,
  MIN_SPACING,
  SECTOR_PASSES,
  areaM2,
  isGrid,
  isRings,
  longestEdgeAngle,
  startCornerNames,
} from "../../mission/survey";
import {
  fenceAreas,
  getSurvey,
  inMission,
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
import { NumCell } from "./WaypointTablePanel";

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
  const startFrom = (key: string) => {
    const src = sources.find((s) => s.key === key);
    if (!src) return;
    newSurvey(src.area);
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
        <select
          value=""
          onChange={(e) => startFrom(e.target.value)}
          disabled={!sources.length}
          title={
            sources.length
              ? t`Start a survey from a fence polygon or a KML overlay's polygon (the area is copied: changing one doesn't change the other)`
              : t`No fence or KML overlay polygons to start from`
          }
        >
          <option value="">{t`New from a polygon…`}</option>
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
                    title={added ? t`In the mission` : t`Not in the mission until it has a path (at least 3 corners)`}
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

/** Every setting of one survey (the only editor for them). */
export function SurveyEditor({ survey: v }: { survey: Survey }) {
  const units = useUnits();
  const plan = useThrottledStore(planStore, 50);
  const drawing = useStore(surveyDrawingStore);
  const picking = useStore(surveyPickStore) === v.id;
  const s = v.settings;
  const set = (patch: Partial<SurveySettings>, continuing?: boolean) => updateSurvey(v.id, { settings: patch }, { record: !continuing });
  const lines = isGrid(s.pattern);
  const rings = isRings(s.pattern);
  const sector = s.pattern === "sector";
  const zigzag = s.pattern === "zigzag";
  const path = useMemo(() => pathOf(v, plan), [v, plan]);
  const corners = useMemo(() => startCornerNames(v.area, s), [v.area, s]);
  const { at, rows } = surveyRows(v.id, plan.items);
  const firstRow = at + 1;
  const length = path.points.reduce((a, p, i) => (i ? a + distanceM(path.points[i - 1][0], path.points[i - 1][1], p[0], p[1]) : 0), 0);
  const area = areaM2(v.area);
  const shortUnit = units.short === "ft" ? "ft" : "m";
  const acres = (area / 4046.8564224).toFixed(2);
  const hectares = (area / 10000).toFixed(2);
  const areaText = shortUnit === "ft" ? t`${acres} acres` : `${hectares} ha`;
  const altUnit = units.alt;
  const lastRow = firstRow + rows.length - 1;
  const waypoints = path.points.length;
  const passes = path.passes;
  const lengthText = formatTotal(length, units);
  const cam = s.camDist > 0 ? 2 : 0;
  const longest = longestEdgeAngle(v.area);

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
          {v.circle ? t({ message: "Circle", context: "survey area shape" }) : plural(v.area.length, { one: "# corner", other: "# corners" })}
          {v.area.length >= 3 && <span className="muted"> · {areaText}</span>}{" "}
          {!v.circle && (
            <button
              className={drawing === v.id ? "active" : ""}
              onClick={() => surveyDrawingStore.set(drawing === v.id ? null : v.id)}
              title={
                drawing === v.id
                  ? t`Stop adding corners (Esc)`
                  : t`Click the map to add corners at the end of this area (drag a corner to move it; ⊕ on an edge inserts one; right-click a corner to delete it)`
              }
            >
              <span className="size-stack">
                <span>{drawing === v.id ? t`Finish corners` : t`Add corners`}</span>
                <span className="size-hidden" aria-hidden>
                  {t`Finish corners`}
                </span>
                <span className="size-hidden" aria-hidden>
                  {t`Add corners`}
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

        <label>
          <Trans context="survey pattern">Pattern</Trans>
        </label>
        <div className="mode-switch survey-pattern" role="radiogroup" aria-label={t({ message: "Pattern", context: "survey pattern" })}>
          {PATTERNS.map((p) => (
            <button
              key={p.id}
              role="radio"
              aria-checked={s.pattern === p.id}
              className={s.pattern === p.id ? "active" : ""}
              title={p.title}
              onClick={() => set({ pattern: p.id })}
            >
              {p.label}
            </button>
          ))}
        </div>

        {!sector && (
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

        {!rings && (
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

        {lines && (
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
              : lines
                ? t`The first line is this far inside the boundary (0 = on it)`
                : t`The first ring is this far inside the boundary (0 = on it)`
          }
        />

        {lines ? (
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
                  rings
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
              {!rings ? (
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
