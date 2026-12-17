// Survey mode of the Mission panel (PLAN and the DATA screen): the survey areas, and the one editor
// for a survey's settings. Each survey covers its area with lines, a crosshatch or concentric
// rings of waypoints (mission/survey.ts). In the mission it is one block of rows, one row in the
// Mission table: every change here makes its rows again where the block is, and Decompose on that
// row leaves them as plain rows (mission/surveyStore.ts). The area is drawn and edited on
// the PLAN map.
import { useEffect, useMemo, useRef, useState } from "react";
import { distanceM } from "../../core/fields";
import { useStore, useThrottledStore } from "../../core/store";
import { type Units, convert, toSI, useUnits } from "../../core/units";
import { ALT_FRAMES, catalogStore } from "../../mission/catalog";
import { overlayStore } from "../../mission/overlays";
import { fenceStore, planStore, redo, requestPlanFit, undo, historyStore } from "../../mission/planStore";
import { type SurveyPattern, type SurveySettings, type Survey, MIN_SPACING, areaM2, longestEdgeAngle, startCornerNames } from "../../mission/survey";
import {
  addSurveyToMission,
  fenceAreas,
  getSurvey,
  inMission,
  newSurvey,
  overlayAreas,
  pathOf,
  removeSurvey,
  selectSurvey,
  surveyDrawingStore,
  surveyRows,
  surveySelStore,
  updateSurvey,
} from "../../mission/surveyStore";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { formatTotal } from "./MissionStatus";
import { PlanModeSwitch } from "./PlanModeSwitch";
import { NumCell } from "./WaypointTablePanel";

const PATTERNS: { id: SurveyPattern; label: string; title: string }[] = [
  { id: "lines", label: "Lines", title: "Parallel lines across the area, flown back and forth (lawnmower)" },
  { id: "crosshatch", label: "Crosshatch", title: "The lines, then a second set at 90° to them" },
  { id: "concentric", label: "Concentric", title: "Rings inside the boundary, each `spacing` inside the last" },
];

export function SurveyPanel() {
  const plan = useThrottledStore(planStore, 50);
  const surveys = plan.surveys ?? [];
  const selId = useStore(surveySelStore);
  const sel = surveys.find((v) => v.id === selId) ?? null;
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
        <button onClick={startDrawing} title="Start a survey area: click the map for each corner, then Finish (or Esc)">
          + New survey
        </button>
        <select
          value=""
          onChange={(e) => startFrom(e.target.value)}
          disabled={!sources.length}
          title={
            sources.length
              ? "Start a survey from a fence polygon or a KML overlay's polygon (the area is copied: changing one doesn't change the other)"
              : "No fence or KML overlay polygons to start from"
          }
        >
          <option value="">New from a polygon…</option>
          {sources.map((s) => (
            <option key={s.key} value={s.key}>
              {s.label}
            </option>
          ))}
        </select>
        <span className="toolbar-sep" />
        <button onClick={() => undo()} disabled={!history.canUndo} title="Undo (Ctrl+Z): survey edits and their waypoints go back together">
          ↶ Undo
        </button>
        <button onClick={() => redo()} disabled={!history.canRedo} title="Redo (Ctrl+Y)">
          ↷ Redo
        </button>
      </div>
      <div className="survey-body">
        {surveys.length > 0 && (
          <div className="survey-list" role="listbox" aria-label="Surveys">
            {surveys.map((v) => {
              const added = inMission(v.id, plan.items);
              return (
                <button
                  key={v.id}
                  role="option"
                  aria-selected={v.id === selId}
                  className={v.id === selId ? "active" : ""}
                  onClick={() => selectSurvey(v.id)}
                  title={added ? "In the mission" : "Not in the mission yet (shown dashed on the map)"}
                >
                  <span className={`survey-dot ${added ? "in" : ""}`} />
                  {v.name}
                </button>
              );
            })}
          </div>
        )}
        {/* Keyed: a Delete asked for one survey isn't confirmed on the next. */}
        {sel ? (
          <SurveyEditor key={sel.id} survey={sel} />
        ) : (
          <div className="panel-empty">
            No surveys. <b>+ New survey</b> and click the map for each corner of the area, or start from a fence or KML polygon. Then pick a pattern (lines,
            crosshatch or rings), spacing and altitude, and <b>Add to mission</b>.
          </div>
        )}
      </div>
    </div>
  );
}

/** A length field in the units chosen on SYSTEM > Settings (SI stored); the wheel steps it while focused. */
function LengthField(props: { value: number; units: Units; onCommit: (si: number, continuing?: boolean) => void; title: string; min?: number }) {
  const { units } = props;
  return (
    <NumCell
      className="survey-num"
      value={convert("short", props.value, units)}
      decimals={1}
      wheelStep={1}
      wheelScaled
      title={props.title}
      validate={(v) => v >= (props.min ?? 0)}
      onCommit={(v, c) => props.onCommit(toSI("short", v, units), c)}
    />
  );
}

/** Every setting of one survey (the only editor for them). */
export function SurveyEditor({ survey: v }: { survey: Survey }) {
  const units = useUnits();
  const plan = useThrottledStore(planStore, 50);
  const drawing = useStore(surveyDrawingStore);
  /** The command list is in (the camera commands' distance goes through it). */
  const catalogReady = useStore(catalogStore) !== null;
  const s = v.settings;
  const set = (patch: Partial<SurveySettings>, continuing?: boolean) => updateSurvey(v.id, { settings: patch }, { record: !continuing });
  const lines = s.pattern !== "concentric";
  const path = useMemo(() => pathOf(v, plan), [v, plan]);
  const corners = useMemo(() => startCornerNames(v.area, s), [v.area, s]);
  const { at, rows } = surveyRows(v.id, plan.items);
  const firstRow = at + 1;
  const length = path.points.reduce((a, p, i) => (i ? a + distanceM(path.points[i - 1][0], path.points[i - 1][1], p[0], p[1]) : 0), 0);
  const area = areaM2(v.area);
  const shortUnit = units.short === "ft" ? "ft" : "m";
  const areaText = shortUnit === "ft" ? `${(area / 4046.8564224).toFixed(2)} acres` : `${(area / 10000).toFixed(2)} ha`;
  const cam = s.camDist > 0 ? 2 : 0;
  const longest = longestEdgeAngle(v.area);

  return (
    <div className="survey-editor">
      <div className="survey-form">
        <label>Name</label>
        <NameField value={v.name} latest={() => getSurvey(v.id)?.name ?? v.name} onChange={(name) => updateSurvey(v.id, { name })} />

        <label>Area</label>
        <span>
          {v.area.length} corner{v.area.length === 1 ? "" : "s"}
          {v.area.length >= 3 && <span className="muted"> · {areaText}</span>}{" "}
          <button
            className={drawing === v.id ? "active" : ""}
            onClick={() => surveyDrawingStore.set(drawing === v.id ? null : v.id)}
            title={
              drawing === v.id
                ? "Stop adding corners (Esc)"
                : "Click the map to add corners at the end of this area (drag a corner to move it; ⊕ on an edge inserts one; right-click a corner to delete it)"
            }
          >
            <span className="size-stack">
              <span>{drawing === v.id ? "Finish corners" : "Add corners"}</span>
              <span className="size-hidden" aria-hidden>
                Finish corners
              </span>
            </span>
          </button>
        </span>

        <label>Pattern</label>
        <div className="mode-switch survey-pattern" role="radiogroup" aria-label="Pattern">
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

        <label>Spacing ({shortUnit})</label>
        <LengthField
          value={s.spacing}
          units={units}
          min={convert("short", MIN_SPACING, units)}
          onCommit={(si, c) => set({ spacing: si }, c)}
          title={`Distance between ${lines ? "lines" : "rings"} (at least ${MIN_SPACING} m). Mouse wheel while focused: steps it (Shift ×10, Ctrl ×0.1)`}
        />

        {lines && (
          <>
            <label>Angle (°)</label>
            <span>
              <NumCell
                className="survey-num"
                value={s.angle}
                decimals={1}
                wheelStep={1}
                wrap={360}
                onCommit={(a, c) => set({ angle: ((a % 360) + 360) % 360 }, c)}
                title="Direction of the lines, degrees true (0 = flown north / south, 90 = east / west). Mouse wheel while focused: steps it"
              />{" "}
              <button
                disabled={longest === null}
                onClick={() => longest !== null && set({ angle: longest })}
                title="Lines along the area's longest edge: usually the fewest turns"
              >
                Along longest edge
              </button>
            </span>

            <label>Overshoot ({shortUnit})</label>
            <LengthField
              value={s.overshoot}
              units={units}
              onCommit={(si, c) => set({ overshoot: si }, c)}
              title="Each line goes on past the area's edge by this much, so the turn is made outside the area"
            />
          </>
        )}

        <label>Edge margin ({shortUnit})</label>
        <LengthField
          value={s.margin}
          units={units}
          onCommit={(si, c) => set({ margin: si }, c)}
          title={`The first ${lines ? "line" : "ring"} is this far inside the boundary (0 = on it)`}
        />

        {lines ? (
          <>
            <label>Start</label>
            <select
              value={String(s.start)}
              onChange={(e) => set({ start: e.target.value === "auto" ? "auto" : (Number(e.target.value) as 0 | 1 | 2 | 3) })}
              title="Where the first line starts"
            >
              <option value="auto">Nearest the waypoint before it (or home)</option>
              {corners.map((name, i) => (
                <option key={i} value={i}>
                  {name} corner{i % 2 ? ", along the other way" : ""}
                </option>
              ))}
            </select>
          </>
        ) : (
          <>
            <label>Rings</label>
            <span>
              <select
                value={s.rings}
                onChange={(e) => set({ rings: e.target.value as SurveySettings["rings"] })}
                title="Fly the rings from the boundary in, or from the middle out"
              >
                <option value="inward">Outside to inside</option>
                <option value="outward">Inside to outside</option>
              </select>{" "}
              <select
                value={s.turn}
                onChange={(e) => set({ turn: e.target.value as SurveySettings["turn"] })}
                title="Direction around each ring, as seen on the map"
              >
                <option value="cw">Clockwise</option>
                <option value="ccw">Counterclockwise</option>
              </select>
            </span>
          </>
        )}

        <label>Altitude ({units.alt})</label>
        <span>
          <NumCell
            className="survey-num"
            value={convert("alt", s.alt, units)}
            decimals={1}
            wheelStep={1}
            wheelScaled
            onCommit={(a, c) => set({ alt: toSI("alt", a, units) }, c)}
            title="Altitude of every survey waypoint, in the frame next to it"
          />{" "}
          <select value={s.frame} onChange={(e) => set({ frame: Number(e.target.value) })} title="Altitude frame of the survey's waypoints">
            {ALT_FRAMES.map((f) => (
              <option key={f.id} value={f.id}>
                {f.label}
              </option>
            ))}
          </select>
        </span>

        <label>Camera every ({shortUnit})</label>
        <LengthField
          value={s.camDist}
          units={units}
          onCommit={(si, c) => set({ camDist: si }, c)}
          title="DO_SET_CAM_TRIGG_DIST: the camera is triggered every this far, from the first waypoint to the last (then set back to 0). 0 = no camera commands"
        />
      </div>

      <div className="wp-summary survey-summary">
        {path.problem ? (
          <span className="warn-text">{path.problem}</span>
        ) : (
          <>
            <span>
              <b>{path.points.length}</b> waypoints{cam ? ` + ${cam} camera commands` : ""}
            </span>
            <span>
              <b>{path.passes}</b> {lines ? "lines" : "rings"}
            </span>
            <span>
              Length <b>{formatTotal(length, units)}</b>
            </span>
          </>
        )}
        {rows.length > 0 && (
          <span>
            In the mission: one row, items{" "}
            <b>
              {firstRow}–{firstRow + rows.length - 1}
            </b>
          </span>
        )}
      </div>

      <div className="survey-actions">
        {rows.length === 0 && (
          <button
            className="primary"
            disabled={!!path.problem || !catalogReady}
            onClick={() => addSurveyToMission(v.id)}
            title="Put the survey in the mission after the selected row (or at the end), as one row. Waypoints and commands can go before and after it; changing the survey afterwards makes its waypoints again where it is"
          >
            Add to mission
          </button>
        )}
        <ConfirmButton
          confirmId="delete"
          label="Delete survey"
          confirmLabel="Delete it?"
          title={
            rows.length ? `Delete this survey and its ${rows.length} rows in the mission (Undo brings them back)` : "Delete this survey (Undo brings it back)"
          }
          onConfirm={() => removeSurvey(v.id)}
        />
        {rows.length > 0 && <span className="muted">To edit its waypoints one by one, Decompose it on its row in the Mission table.</span>}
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
