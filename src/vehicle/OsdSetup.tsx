// VEHICLE > OSD (ArduPilot): the text the autopilot overlays on the FPV video. Each of its four
// screens is shown as a grid of characters to drag the items on (SETTINGS > AHRS / HUD does the
// same for MCS's own HUD), with the list of every item the vehicle has beside it, then the settings all
// screens share. After https://ardupilot.org/plane/docs/common-osd-overview.html. The samples in
// the preview are MCS's own, not the OSD's font: right place, rough look.
import { Trans } from "@lingui/react/macro";
import { t } from "@lingui/core/macro";
import { useRef, useState } from "react";
import { createStore, useStore } from "../core/store";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { type ParamTarget, currentTarget, isCurrentTarget } from "./paramStore";
import {
  type Grid,
  NTSC_ROWS,
  type OsdItem,
  type OsdWrite,
  SCREENS,
  type Screen,
  clampTo,
  copyWrites,
  drawable,
  gridOf,
  itemParam,
  offGrid,
  osdItems,
  overlaps,
  resetWrites,
  sampleOf,
  sampleSize,
  sharedFields,
} from "./osd";
import { ParamField, type ParamWriter, Px4Note, RebootBanner, type SetupState, SetupSection, SetupToolbar, useParamWriter, useSetupState } from "./setupKit";
import "./osd.css";

/** Preview width, px; an OSD character is 12 × 18. */
const STAGE_W = 660;
const CHAR_RATIO = 1.5;
const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

export function OsdSetup() {
  const st = useSetupState(250);
  const w = useParamWriter("OSD");
  const [screen, setScreen] = useState<Screen>(1);
  if (st.firmware === "Px4") return <Px4Note what={t`OSD setup`} />;

  const has = (name: string) => st.s.byName.has(name);
  const get = (name: string) => w.value(st.s.byName.get(name));
  const type = get("OSD_TYPE");
  const screens = SCREENS.filter((n) => has(`OSD${n}_ENABLE`));
  const shown = screens.includes(screen) ? screen : screens[0];

  return (
    <div className="param-page setup-page">
      <SetupToolbar st={st} what={t`OSD settings`} />
      <div className="setup-scroll">
        <RebootBanner st={st} />
        {type === undefined ? (
          <div className="panel-empty">
            {st.s.params.length
              ? t`No OSD parameters (OSD_TYPE) in this vehicle's list: its firmware was built without OSD support.`
              : t`Read the parameters to see the OSD settings.`}
          </div>
        ) : (
          <>
            <SetupSection title={t`OSD type`}>
              <div className="osd-fields">
                <ParamField name="OSD_TYPE" label={t({ message: "Type", context: "OSD type field" })} st={st} w={w} />
                {has("OSD_TYPE2") && <ParamField name="OSD_TYPE2" label={t`Second OSD`} st={st} w={w} />}
              </div>
              {type === 0 ? (
                <p className="setup-help warn-text">
                  <Trans>
                    The OSD is off, and the autopilot hides its other settings. To set it up: pick the type, reboot the autopilot, then Refresh Params. An OSD
                    on a serial port (MSP, DisplayPort) also needs that port's SERIALn_PROTOCOL set.
                  </Trans>
                </p>
              ) : (
                screens.length === 0 && (
                  <p className="setup-help warn-text">
                    <Trans>The OSD's settings aren't in the parameter list yet: reboot the autopilot, then Refresh Params.</Trans>
                  </p>
                )
              )}
            </SetupSection>
            {type !== 0 && shown !== undefined && <ScreenEditor key={shown} screen={shown} screens={screens} onScreen={setScreen} st={st} w={w} get={get} />}
            {type !== 0 &&
              sharedFields().map((section) => {
                const fields = section.fields.filter((f) => has(f.name));
                return (
                  fields.length > 0 && (
                    <SetupSection key={section.title} title={section.title}>
                      <div className="osd-fields">
                        {fields.map((f) => (
                          <ParamField key={f.name} name={f.name} label={f.label} bits={f.bits} st={st} w={w} />
                        ))}
                      </div>
                    </SetupSection>
                  )
                );
              })}
          </>
        )}
      </div>
    </div>
  );
}

/** An item being moved (not written yet), or being written. */
interface Move {
  id: string;
  x: number;
  y: number;
  /** The parameter list it was started on: never written to another vehicle's. */
  target: ParamTarget | null;
}

function ScreenEditor(props: {
  screen: Screen;
  screens: Screen[];
  onScreen: (n: Screen) => void;
  st: SetupState;
  w: ParamWriter;
  get: (name: string) => number | undefined;
}) {
  const { screen, screens, st, w, get } = props;
  const names = [...st.s.byName.keys()];
  const has = (name: string) => st.s.byName.has(name);
  const grid = gridOf(screen, get);
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [move, setMoveState] = useState<Move | null>(null);
  // The handlers of one drag run between renders: they need the newest value.
  const moveRef = useRef<Move | null>(null);
  const setMove = (m: Move | null) => {
    moveRef.current = m;
    setMoveState(m);
  };
  const items = osdItems(screen, names, get).map((i) => (move?.id === i.id ? { ...i, x: move.x, y: move.y } : i));
  const overlapping = overlaps(items, get);
  /** Why a shown item isn't (properly) seen on the OSD. */
  const problemOf = (i: OsdItem): string | null => {
    if (!i.on) return null;
    if (!drawable(i.id, get)) return t`Not drawn: needs OSD type MSP (not MSP_DISPLAYPORT)`;
    if (offGrid(i, grid)) return t`Outside the screen: not drawn`;
    const others = overlapping.get(i.id)?.join(", ");
    return others ? t`Overlaps ${others}` : null;
  };
  const enabled = !!get(`OSD${screen}_ENABLE`);
  const sel = items.find((i) => i.id === selected);

  /** Write where the item was dropped, once; it stays there on the preview meanwhile. */
  const drop = async () => {
    const m = moveRef.current;
    if (!m) return;
    const now = osdItems(screen, names, get).find((i) => i.id === m.id);
    try {
      if (!now) return;
      if (!m.target || !isCurrentTarget(m.target)) {
        toast(t`Another vehicle or parameter list is shown now: not written`);
        return;
      }
      if (now.x !== m.x && !(await w.write(itemParam(screen, m.id, "X"), m.x))) return;
      // Not if it was moved again meanwhile: that drop writes both.
      if (now.y !== m.y && moveRef.current === m && isCurrentTarget(m.target)) await w.write(itemParam(screen, m.id, "Y"), m.y);
    } finally {
      if (moveRef.current === m) setMove(null);
    }
  };

  const q = filter.trim().toLowerCase();
  const describe = (id: string) => st.meta?.[itemParam(screen, id, "EN")]?.description ?? "";
  const listed = q ? items.filter((i) => i.id.toLowerCase().includes(q) || describe(i.id).toLowerCase().includes(q)) : items;
  const column = sel?.x ?? 0;
  const row = sel?.y ?? 0;
  const selName = sel?.id ?? "";

  return (
    <SetupSection
      title={
        <span className="group-tabs" role="tablist" aria-label={t`OSD screens`}>
          {screens.map((n) => (
            <button key={n} role="tab" aria-selected={n === screen} className={`group-tab ${n === screen ? "active" : ""}`} onClick={() => props.onScreen(n)}>
              {t`Screen ${n}`}
              {!get(`OSD${n}_ENABLE`) && (
                <span className="muted">
                  <Trans context="OSD screen tab: this screen is off">(off)</Trans>
                </span>
              )}
            </button>
          ))}
        </span>
      }
      aside={enabled && items.length > 0 && <LayoutTools screen={screen} screens={screens} names={names} get={get} st={st} w={w} />}
    >
      <div className="osd-fields">
        <ParamField name={`OSD${screen}_ENABLE`} label={t`Use this screen`} st={st} w={w} />
        {has(`OSD${screen}_CHAN_MIN`) && <ParamField name={`OSD${screen}_CHAN_MIN`} label={t`Shown from (switch PWM)`} st={st} w={w} />}
        {has(`OSD${screen}_CHAN_MAX`) && <ParamField name={`OSD${screen}_CHAN_MAX`} label={t`Shown up to (switch PWM)`} st={st} w={w} />}
        {has(`OSD${screen}_TXT_RES`) && <ParamField name={`OSD${screen}_TXT_RES`} label={t`Text resolution (DisplayPort)`} st={st} w={w} />}
        {has(`OSD${screen}_FONT`) && <ParamField name={`OSD${screen}_FONT`} label={t`Font (DisplayPort)`} st={st} w={w} />}
        {has(`OSD${screen}_ESC_IDX`) && <ParamField name={`OSD${screen}_ESC_IDX`} label={t`ESC shown`} st={st} w={w} />}
      </div>
      {items.length === 0 ? (
        <p className={`setup-help ${enabled ? "warn-text" : "muted"}`}>
          {enabled
            ? t`This screen's items aren't in the parameter list yet: Refresh Params.`
            : t`This screen is off, and the autopilot hides its items. Enable it, then Refresh Params.`}
        </p>
      ) : (
        <div className="osd-editor">
          <div>
            <Preview
              grid={grid}
              items={items.filter((i) => drawable(i.id, get))}
              overlapping={overlapping}
              selected={selected}
              get={get}
              editable={st.editable}
              onSelect={setSelected}
              onMove={(id, x, y) => {
                const m = moveRef.current;
                // Each move belongs to the list it began on.
                setMove({ id, x, y, target: m?.id === id ? m.target : currentTarget() });
              }}
              onDrop={() => void drop()}
              onCancel={() => setMove(null)}
            />
            <div className="osd-caption">
              {sel ? (
                <Trans>
                  <b>{selName}</b>: column {column}, row {row}
                </Trans>
              ) : (
                <Trans>Drag an item, or click it and use the arrow keys (Shift: 5 at a time).</Trans>
              )}
            </div>
            <p className="setup-help muted">
              <Trans>
                An approximate preview: positions are the OSD's own, but the text is a sample and the OSD's symbols and font look different. Dimmed items reach
                past the screen's edge.
              </Trans>{" "}
              {grid.cols === 30 && <Trans>An analog NTSC picture shows only the rows above the dashed line; PAL shows all 16.</Trans>}
            </p>
          </div>
          <div className="osd-list">
            <input type="search" value={filter} placeholder={t`Find an item…`} aria-label={t`Find an item…`} onChange={(e) => setFilter(e.target.value)} />
            <div className="osd-rows">
              <table>
                <thead>
                  <tr>
                    <th>
                      <Trans context="OSD item column: shown or not">Show</Trans>
                    </th>
                    <th>
                      <Trans context="OSD item column: the item's name">Item</Trans>
                    </th>
                    <th>X</th>
                    <th>Y</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {listed.map((i) => (
                    <ItemRow
                      key={i.id}
                      item={i}
                      screen={screen}
                      problem={problemOf(i)}
                      description={describe(i.id)}
                      selected={i.id === selected}
                      onSelect={() => setSelected(i.id)}
                      st={st}
                      w={w}
                    />
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}
    </SetupSection>
  );
}

function ItemRow(props: {
  item: OsdItem;
  screen: Screen;
  problem: string | null;
  description: string;
  selected: boolean;
  onSelect: () => void;
  st: SetupState;
  w: ParamWriter;
}) {
  const { item, screen, st, w } = props;
  const en = itemParam(screen, item.id, "EN");
  return (
    <tr className={props.selected ? "selected" : ""} onClick={props.onSelect}>
      <td>
        <input
          type="checkbox"
          aria-label={en}
          className={w.writing.has(en) ? "pending" : ""}
          checked={item.on}
          disabled={!st.editable}
          onChange={(e) => void w.write(en, e.target.checked ? 1 : 0)}
        />
      </td>
      <td className="osd-name" title={props.description}>
        {item.id}
      </td>
      <td>
        <ParamField name={itemParam(screen, item.id, "X")} number unit="" st={st} w={w} />
      </td>
      <td>
        <ParamField name={itemParam(screen, item.id, "Y")} number unit="" st={st} w={w} />
      </td>
      <td className="osd-desc small muted">
        {props.problem ? (
          <span className="warn-text" title={props.description}>
            {props.problem}
          </span>
        ) : (
          props.description
        )}
      </td>
    </tr>
  );
}

function Preview(props: {
  grid: Grid;
  items: OsdItem[];
  overlapping: Map<string, string[]>;
  selected: string | null;
  get: (name: string) => number | undefined;
  editable: boolean;
  onSelect: (id: string | null) => void;
  onMove: (id: string, x: number, y: number) => void;
  onDrop: () => void;
  onCancel: () => void;
}) {
  const { grid, items, selected } = props;
  const cw = STAGE_W / grid.cols;
  const ch = cw * CHAR_RATIO;
  const stage = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: string; px: number; py: number; x0: number; y0: number } | null>(null);
  /** Arrow keys moved the item since the last write. */
  const nudged = useRef(false);

  // Large items (horizon, sidebars) under the small ones, so those can still be grabbed.
  const drawn = items
    .filter((i) => i.on)
    .map((item) => {
      const sample = sampleOf(item.id, props.get);
      return { item, sample, ...sampleSize(sample) };
    })
    .sort((a, b) => b.w * b.h - a.w * a.h);

  const endNudge = () => {
    if (!nudged.current) return;
    nudged.current = false;
    props.onDrop();
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      if (drag.current || nudged.current) props.onCancel();
      else props.onSelect(null);
      drag.current = null;
      nudged.current = false;
      return;
    }
    const by = ARROWS[e.key];
    const item = items.find((i) => i.id === selected && i.on);
    if (!by || !item || !props.editable || drag.current) return;
    e.preventDefault();
    const step = e.shiftKey ? 5 : 1;
    nudged.current = true;
    props.onMove(item.id, clampTo(item.x + by[0] * step, grid.cols), clampTo(item.y + by[1] * step, grid.rows));
  };

  return (
    <div
      ref={stage}
      className="osd-stage"
      dir="ltr"
      tabIndex={0}
      role="group"
      aria-label={t`OSD screen preview`}
      style={{ width: STAGE_W, height: grid.rows * ch, fontSize: cw * 1.5, lineHeight: `${ch}px`, backgroundSize: `${cw}px ${ch}px` }}
      onKeyDown={onKeyDown}
      onKeyUp={(e) => ARROWS[e.key] && endNudge()}
      onBlur={endNudge}
      onPointerDown={() => props.onSelect(null)}
    >
      {grid.cols === 30 && <div className="osd-ntsc" style={{ top: NTSC_ROWS * ch }} />}
      {drawn.map(({ item, sample, w, h }) => {
        const x = item.x + sample.dx;
        const y = item.y + sample.dy;
        const outside = offGrid(item, grid) || x < 0 || y < 0 || x + w > grid.cols || y + h > grid.rows;
        return (
          <div
            key={item.id}
            data-item={item.id}
            className={`osd-item ${item.id === selected ? "selected" : ""} ${outside ? "outside" : ""} ${props.overlapping.has(item.id) ? "overlapping" : ""}`}
            style={{ left: x * cw, top: y * ch, width: w * cw, height: h * ch }}
            title={item.id}
            onPointerDown={(e) => {
              e.stopPropagation();
              e.preventDefault();
              endNudge();
              props.onSelect(item.id);
              stage.current?.focus();
              if (!props.editable || e.button !== 0) return;
              e.currentTarget.setPointerCapture?.(e.pointerId);
              drag.current = { id: item.id, px: e.clientX, py: e.clientY, x0: item.x, y0: item.y };
            }}
            onPointerMove={(e) => {
              const d = drag.current;
              if (!d) return;
              const nx = clampTo(d.x0 + (e.clientX - d.px) / cw, grid.cols);
              const ny = clampTo(d.y0 + (e.clientY - d.py) / ch, grid.rows);
              if (nx !== item.x || ny !== item.y) props.onMove(d.id, nx, ny);
            }}
            onPointerUp={() => {
              if (!drag.current) return;
              drag.current = null;
              props.onDrop();
            }}
            onPointerCancel={() => {
              if (!drag.current) return;
              drag.current = null;
              props.onCancel();
            }}
          >
            {sample.lines.map((line, r) =>
              // Each character in its own cell, whatever the font's widths.
              [...line].map(
                (c, k) =>
                  c !== " " && (
                    <span key={`${r}/${k}`} style={{ left: k * cw, top: r * ch, width: cw }}>
                      {c}
                    </span>
                  ),
              ),
            )}
          </div>
        );
      })}
    </div>
  );
}

/** The copy or reset running (kept when another screen or page is opened: only one at a time). */
const layoutStore = createStore<{ done: number; total: number } | null>(null);

/** Write a layout, one parameter after another; stops at the first one not written. Null: not
 *  started (another one runs, or no vehicle). */
async function writeLayout(writes: OsdWrite[], w: ParamWriter): Promise<{ done: number; total: number } | null> {
  const target = currentTarget();
  if (!target || layoutStore.get()) return null;
  const total = writes.length;
  let done = 0;
  try {
    for (const { name, value } of writes) {
      layoutStore.set({ done, total });
      if (!isCurrentTarget(target) || !(await w.write(name, value))) break;
      done++;
    }
  } finally {
    layoutStore.set(null);
  }
  return { done, total };
}

interface LayoutToolProps {
  screen: Screen;
  names: string[];
  get: (name: string) => number | undefined;
  st: SetupState;
  w: ParamWriter;
}

/** What can be done with a screen's whole layout: copy it to another screen, reset it. */
function LayoutTools(props: LayoutToolProps & { screens: Screen[] }) {
  const busy = useStore(layoutStore);
  const progress = busy ? `${busy.done} / ${busy.total}` : "";
  return (
    <span className="osd-tools">
      <span className="osd-progress muted">{progress}</span>
      <CopyScreen {...props} busy={!!busy} />
      <ResetScreen {...props} busy={!!busy} />
    </span>
  );
}

/** Copy this screen's items (shown or not, position) to another enabled screen. */
function CopyScreen(props: LayoutToolProps & { screens: Screen[]; busy: boolean }) {
  const { screen: from, names, get, st, w, busy } = props;
  const targets = props.screens.filter((n) => n !== from && osdItems(n, names, get).length > 0);
  const [picked, setPicked] = useState<Screen | null>(null);
  const to = picked && targets.includes(picked) ? picked : targets[0];
  if (to === undefined) return null;
  const copy = async () => {
    const r = await writeLayout(copyWrites(from, to, names, get), w);
    if (!r) return;
    const { done, total } = r;
    if (done === total) toast(t`Screen ${from} copied to screen ${to}`, { severity: "info" });
    else toast(t`Copying to screen ${to} stopped: ${done} of ${total} settings written`, { severity: "warn" });
  };
  const armed = st.vehicle?.armed;
  return (
    <>
      <Trans>Copy layout to</Trans>
      <select value={to} aria-label={t`Copy layout to`} disabled={busy} onChange={(e) => setPicked(Number(e.target.value) as Screen)}>
        {targets.map((n) => (
          <option key={n} value={n}>
            {t`Screen ${n}`}
          </option>
        ))}
      </select>
      <ConfirmButton
        label={t({ message: "Copy", context: "button: copy an OSD screen's layout" })}
        confirmLabel={t`Overwrite?`}
        confirmId="osdCopy"
        armed={armed}
        disabled={!st.editable || armed || busy}
        title={armed ? t`Disarm first: this writes many parameters` : t`Give screen ${to} the same items at the same positions`}
        onConfirm={copy}
      />
    </>
  );
}

/** Put this screen's items (shown or not, position) back to the defaults the vehicle reported. */
function ResetScreen(props: LayoutToolProps & { busy: boolean }) {
  const { screen, names, get, st, w, busy } = props;
  const writes = resetWrites(screen, names, get, (name) => st.s.byName.get(name)?.default ?? undefined);
  const reset = async () => {
    const r = await writeLayout(writes, w);
    if (!r) return;
    const { done, total } = r;
    if (done === total) toast(t`Screen ${screen} reset to its default layout`, { severity: "info" });
    else toast(t`Resetting screen ${screen} stopped: ${done} of ${total} settings written`, { severity: "warn" });
  };
  const armed = st.vehicle?.armed;
  let title = t`Show screen ${screen}'s default items at their default positions; its other settings stay`;
  if (!st.s.hasDefaults) title = t`Defaults are only known when read over MAVFTP (ArduPilot)`;
  else if (armed) title = t`Disarm first: this writes many parameters`;
  else if (writes.length === 0) title = t`This screen already has its default layout`;
  return (
    <ConfirmButton
      label={t`Reset to defaults`}
      confirmLabel={t`Overwrite?`}
      confirmId="osdReset"
      armed={armed}
      disabled={!st.editable || !st.s.hasDefaults || armed || busy || writes.length === 0}
      title={title}
      onConfirm={reset}
    />
  );
}
