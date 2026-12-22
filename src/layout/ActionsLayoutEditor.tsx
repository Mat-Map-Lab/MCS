// LAYOUT > Actions tab: the tab's button grids (the only place they can be arranged). Presets:
// Main and more, each used automatically for the vehicle types ticked on it (actionsGrid.ts);
// the editor changes the chosen preset directly (nothing to load or save). Columns × rows; drag
// a tile to move it, drag its corner to resize it (it must stay on free cells); drag buttons in
// from the button bank beside it, drag a tile back onto the bank to remove it; "Lock grid"
// freezes it all. Below: how the tab's risky buttons confirm.
import { type RefObject, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import type { Firmware, VehicleClass } from "../core/types";
import { DEMO_VEHICLE } from "../panels/hud/hudDemo";
import { controlsStore, saveControls } from "../logic/engine";
import { ActionsGridView } from "../panels/actions/ActionsPanel";
import {
  type ActionsGrid,
  type ActionsPresets,
  DEFAULT_GRID,
  type GridTile,
  MAIN,
  MAX_COLS,
  MAX_PRESETS,
  MAX_ROWS,
  PRESET_VEHICLES,
  addPreset,
  deletePreset,
  dropSpot,
  fits,
  freeSpot,
  getPresetGrid,
  newTileKey,
  presetFor,
  presetName,
  renamePreset,
  setPresetGrid,
  setPresetVehicle,
  usePresets,
  vehiclesOf,
} from "../panels/actions/actionsGrid";
import { QUICK_MODES, QUICK_SLOTS, TILE_BY_TYPE, tileGroupLabel, tileName, useModes } from "../panels/actions/actionTiles";
import { ButtonColorField } from "../shell/ColorPicker";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { BANK_GROUPS, type BankItem, bankItems, tileFor, tilesOf } from "./actionsBank";
import { loadModes } from "../system/LogicFunctions";
import { ConfirmTable } from "./ConfirmationsEditor";
import "./layout.css";
import "./layoutPage.css";
import "../system/logic.css";

const STAGE_W = 620;
/** Same as a full-size row on the tab (ActionsPanel ROW), so the preview looks like it. */
const ROW_H = 30;
const GAP = 4;
const PAD = 6;
/** Pixels the pointer moves before a press on a bank button becomes a drag. */
const DRAG_START = 4;

/** Every mode name any firmware's quick list uses (for a fixed-mode button), sorted. */
/** Every firmware's modes, for "Always this mode" (a mode one firmware lacks shows as not available). */
function useAllModes() {
  const [tables, setTables] = useState<Awaited<ReturnType<typeof loadModes>>>([]);
  useEffect(() => {
    loadModes()
      .then(setTables)
      .catch(() => {});
  }, []);
  return tables;
}

type Box = { x: number; y: number; w: number; h: number };

/** The stage's size and where its cells are (px from its top-left). */
function stageGeom(grid: ActionsGrid) {
  const H = PAD * 2 + grid.rows * ROW_H + GAP * (grid.rows - 1);
  const cellW = (STAGE_W - 2 * PAD - GAP * (grid.cols - 1)) / grid.cols;
  const box = (tile: Box) => ({
    left: PAD + tile.x * (cellW + GAP),
    top: PAD + tile.y * (ROW_H + GAP),
    width: tile.w * cellW + (tile.w - 1) * GAP,
    height: tile.h * ROW_H + (tile.h - 1) * GAP,
  });
  /** The cell under a point on the stage, clamped into the grid. */
  const cellAt = (px: number, py: number) => ({
    x: Math.max(0, Math.min(grid.cols - 1, Math.floor((px - PAD + GAP / 2) / (cellW + GAP)))),
    y: Math.max(0, Math.min(grid.rows - 1, Math.floor((py - PAD + GAP / 2) / (ROW_H + GAP)))),
  });
  return { H, cellW, box, cellAt };
}

const inside = (el: HTMLElement | null, x: number, y: number) => {
  const r = el?.getBoundingClientRect();
  return !!r && x >= r.left && x < r.right && y >= r.top && y < r.bottom;
};

/** A bank button being dragged: where the pointer is, and where on the grid it would go. */
interface BankDrag {
  item: BankItem;
  cx: number;
  cy: number;
  target: (Box & { ok: boolean }) | null;
}

/** The firmware a vehicle type's sample preview runs (for its quick modes). */
const FIRMWARE_OF: Record<VehicleClass, Firmware> = {
  plane: "ArduPlane",
  vtol: "ArduPlane",
  copter: "ArduCopter",
  heli: "ArduCopter",
  rover: "ArduRover",
  boat: "ArduRover",
  sub: "ArduSub",
  other: "ArduPlane",
};

/** "2 × 1 cells, column 3, row 5": a tile's size and place. */
function cellsText(tile: GridTile): string {
  const { w, h } = tile;
  const column = tile.x + 1;
  const row = tile.y + 1;
  return plural(w * h, {
    one: `${w} × ${h} cell, column ${column}, row ${row}`,
    other: `${w} × ${h} cells, column ${column}, row ${row}`,
  });
}

const typeNames = (ids: VehicleClass[]) => ids.map((c) => PRESET_VEHICLES.find((p) => p.id === c)?.label ?? c).join(", ");

/** A firmware's group of fixed modes in the slot menu. */
const modeGroupLabel = (firmware: string) => t`Always this mode: ${firmware}`;

export function ActionsLayoutEditor() {
  const presets = usePresets();
  const live = useThrottledStore(vehicleStore, 500);
  /** The preset the Actions tab shows now (null: no vehicle). */
  const liveId = live ? presetFor(live.vehicleClass, presets) : null;
  // The preset being edited: the one the tab shows now, at first.
  const [chosen, setChosen] = useState<string>(() => liveId ?? MAIN);
  const editing = presets.presets.some((p) => p.id === chosen) ? chosen : MAIN;
  const grid = getPresetGrid(editing, presets);
  // The preview shows the connected vehicle when this is its preset, else sample data of a type
  // the preset is for (sysid 0: modes by firmware).
  const cls = vehiclesOf(editing, presets)[0] ?? "plane";
  const v = live && liveId === editing ? live : { ...DEMO_VEHICLE, sysid: 0, outputsActive: false, firmware: FIRMWARE_OF[cls], vehicleClass: cls };
  const modes = useModes(v);
  const allModes = useAllModes();
  const [selected, setSelected] = useState<string | null>(null);
  const [incoming, setIncoming] = useState<BankDrag | null>(null);
  const [toBank, setToBank] = useState(false);
  const stageRef = useRef<HTMLDivElement>(null);
  const bankRef = useRef<HTMLElement>(null);
  const sel = grid.tiles.find((x) => x.key === selected) ?? null;
  const mainName = presetName(MAIN, presets);
  const controls = useStore(controlsStore);
  /** The user's button / switch on the selected tile. */
  const selControl = sel?.type === "control" ? controls.find((c) => c.id === sel.control) : undefined;
  const locked = grid.locked;

  const save = (g: ActionsGrid) => {
    setPresetGrid(editing, g);
  };
  const choose = (id: string) => {
    setChosen(id);
    setSelected(null);
  };
  const changed = JSON.stringify({ ...grid, locked: false }) !== JSON.stringify({ ...DEFAULT_GRID, locked: false });

  const resize = (cols: number, rows: number) => {
    const out = grid.tiles.find((x) => x.x + x.w > cols || x.y + x.h > rows);
    if (out) {
      const name = tileName(out);
      toast(t`"${name}" is in the way: move or remove it first.`, { severity: "warn" });
      return;
    }
    save({ ...grid, cols, rows });
  };

  const place = (item: BankItem, at: Box) => {
    const tile = tileFor(item, newTileKey(), at);
    save({ ...grid, tiles: [...grid.tiles, tile] });
    setSelected(tile.key);
  };

  /** Bank button double-clicked / Enter: its usual size at the first free place, else 1 × 1. */
  const add = (item: BankItem) => {
    const w = Math.min(item.w, grid.cols);
    const h = Math.min(item.h, grid.rows);
    const spot = freeSpot(grid, w, h);
    const one = spot ? null : freeSpot(grid, 1, 1);
    if (spot) place(item, { ...spot, w, h });
    else if (one) place(item, { ...one, w: 1, h: 1 });
    else toast(t`No free cell: add a row or a column, or remove a tile.`, { severity: "warn" });
  };

  /** Where a bank button held at this point would go (null = not over the grid). */
  const targetAt = (item: BankItem, cx: number, cy: number): BankDrag["target"] => {
    const stage = stageRef.current;
    if (!stage || !inside(stage, cx, cy)) return null;
    const r = stage.getBoundingClientRect();
    const cell = stageGeom(grid).cellAt(cx - r.left, cy - r.top);
    return dropSpot(grid, item.w, item.h, cell.x, cell.y);
  };
  const bankDrag = {
    move: (item: BankItem, cx: number, cy: number) => setIncoming({ item, cx, cy, target: targetAt(item, cx, cy) }),
    drop: (item: BankItem, cx: number, cy: number) => {
      setIncoming(null);
      const target = targetAt(item, cx, cy);
      if (!target) return;
      if (target.ok) place(item, { x: target.x, y: target.y, w: target.w, h: target.h });
      else toast(t`Those cells are taken: a tile can only go on free cells.`, { severity: "warn" });
    },
    cancel: () => setIncoming(null),
  };

  const update = (tile: GridTile) => save({ ...grid, tiles: grid.tiles.map((x) => (x.key === tile.key ? tile : x)) });
  const remove = (tile: GridTile) => {
    save({ ...grid, tiles: grid.tiles.filter((x) => x.key !== tile.key) });
    setSelected(null);
  };

  return (
    <div className="layout-page">
      <div className="layout-page-head">
        <h2>
          <Trans>Actions tab</Trans>
        </h2>
        <ConfirmButton
          label={t`Default grid`}
          confirmLabel={t`Replace with the default?`}
          title={t`Replace this preset's grid with the built-in one`}
          disabled={locked || !changed}
          onConfirm={() => {
            save({ ...structuredClone(DEFAULT_GRID), locked });
            setSelected(null);
          }}
        />
      </div>
      <p className="muted small layout-page-intro">
        <Trans>
          The Actions tab is a grid of tiles, arranged only here. Each preset is a grid of its own, used automatically for the vehicle types ticked on it;{" "}
          {mainName} is used for every other type. Changes go straight into the preset shown. Drag a button from the bank onto a free cell to add it, drag a
          tile to move it and drag its corner to make it span more cells; it can only go on free cells. Drag a tile back onto the bank to remove it. On the tab
          the grid always fits the panel: the tiles and their text get smaller or larger with it, so there is never a scroll bar.
        </Trans>
      </p>

      <PresetBar presets={presets} editing={editing} liveId={liveId} locked={locked} grid={grid} onChoose={choose} />

      <div className="act-editor-bar">
        <label>
          <Trans>Columns</Trans>{" "}
          <select value={grid.cols} disabled={locked} onChange={(e) => resize(Number(e.target.value), grid.rows)}>
            {Array.from({ length: MAX_COLS }, (_, i) => i + 1).map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        </label>
        <label>
          <Trans>Rows</Trans>{" "}
          <select value={grid.rows} disabled={locked} onChange={(e) => resize(grid.cols, Number(e.target.value))}>
            {Array.from({ length: MAX_ROWS }, (_, i) => i + 1).map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        </label>
        <span className="logic-spacer" />
        <label
          className={`act-lock ${locked ? "on" : ""}`}
          title={t`Freeze every preset: no moving, resizing, adding or removing tiles, and no preset changes, until unlocked`}
        >
          <input
            type="checkbox"
            checked={locked}
            onChange={(e) => {
              save({ ...grid, locked: e.target.checked });
              setSelected(null);
            }}
          />
          {locked ? `🔒 ${t`Grid locked`}` : t`Lock grid`}
        </label>
      </div>

      <div className="act-editor">
        <ButtonBank
          bankRef={bankRef}
          grid={grid}
          firmwareModes={QUICK_MODES[v.firmware] ?? []}
          locked={locked}
          dropHere={toBank}
          onAdd={add}
          onShow={setSelected}
          drag={bankDrag}
        />
        {/* Grid and tile options together: on a narrow page the options wrap under the grid. */}
        <div className="act-editor-main">
          <GridStage
            stageRef={stageRef}
            bankRef={bankRef}
            grid={grid}
            v={v}
            modes={modes}
            locked={locked}
            selected={selected}
            incoming={incoming?.target ?? null}
            onSelect={setSelected}
            onChange={save}
            onRemove={remove}
            onOverBank={setToBank}
            onRefused={(text) => toast(text, { severity: "warn" })}
          />
          <aside className="act-detail">
            {sel ? (
              <>
                <div className="detail-title">{tileName(sel)}</div>
                <div className="muted small">{TILE_BY_TYPE.get(sel.type)?.hint}</div>
                {TILE_BY_TYPE.get(sel.type)?.hasMode && (
                  <label className="act-detail-row">
                    <Trans context="flight mode">Mode</Trans>{" "}
                    <select value={sel.mode ?? "quick:0"} disabled={locked} onChange={(e) => update({ ...sel, mode: e.target.value })}>
                      <optgroup label={t`Quick mode (follows the vehicle type)`}>
                        {Array.from({ length: QUICK_SLOTS }, (_, i) => {
                          const n = i + 1;
                          const plane = QUICK_MODES.ArduPlane[i] ?? "–";
                          const copter = QUICK_MODES.ArduCopter[i] ?? "–";
                          return (
                            <option key={i} value={`quick:${i}`}>
                              {t`Quick ${n} (${plane} / ${copter})`}
                            </option>
                          );
                        })}
                      </optgroup>
                      {allModes.map((table) => (
                        <optgroup key={table.fw} label={modeGroupLabel(table.label)}>
                          {table.names.map((m) => (
                            <option key={m} value={m}>
                              {m}
                            </option>
                          ))}
                        </optgroup>
                      ))}
                      {sel.mode && !sel.mode.startsWith("quick:") && !allModes.some((table) => table.names.includes(sel.mode!)) && (
                        <option value={sel.mode}>{sel.mode}</option>
                      )}
                    </select>
                  </label>
                )}
                {sel.type === "heading" && (
                  <>
                    <label className="act-detail-row">
                      <Trans context="a heading's text">Text</Trans>{" "}
                      <input value={sel.text ?? ""} maxLength={60} disabled={locked} onChange={(e) => update({ ...sel, text: e.target.value })} />
                    </label>
                    <label className="act-detail-row">
                      <Trans>Also show</Trans>{" "}
                      <select
                        value={sel.info ?? ""}
                        disabled={locked}
                        onChange={(e) => update({ ...sel, info: (e.target.value || undefined) as GridTile["info"] })}
                      >
                        <option value="">{t({ message: "Nothing", context: "a heading shows nothing more" })}</option>
                        <option value="mode">{t`The current flight mode`}</option>
                        <option value="mission">{t`The current mission item`}</option>
                      </select>
                    </label>
                  </>
                )}
                {TILE_BY_TYPE.get(sel.type)?.color && (
                  <ButtonColorField
                    value={sel.color}
                    defaultColor={TILE_BY_TYPE.get(sel.type)?.defaultColor}
                    disabled={locked}
                    onChange={(c) => update({ ...sel, color: c ?? undefined })}
                  />
                )}
                {/* The button's own color, the same wherever it is pressed (SYSTEM > Buttons & Switches). */}
                {selControl && (
                  <ButtonColorField
                    value={selControl.color}
                    disabled={locked}
                    onChange={(color) => saveControls(controlsStore.get().map((c) => (c.id === selControl.id ? { ...c, color } : c)))}
                  />
                )}
                {(sel.type === "arm" || sel.type === "safety") && (
                  <div className="muted small">
                    <Trans>Its color shows the vehicle's state, so it can't be changed.</Trans>
                  </div>
                )}
                <div className="muted small act-detail-row">{cellsText(sel)}</div>
                <ConfirmButton label={t`Remove tile`} confirmId="delete" confirmLabel={t`Remove it?`} disabled={locked} onConfirm={() => remove(sel)} />
              </>
            ) : (
              <div className="muted small">
                {locked
                  ? t`The grid is locked. Untick Lock grid to change it.`
                  : t`Click a tile to choose its options or remove it. Drag a button from the bank to add it (or double-click it: it goes in the first free place).`}
                <br />
                <br />
                <Trans>
                  Quick mode buttons show the vehicle type's usual modes (Plane: Auto, Loiter, RTL…; Copter: Auto, Loiter, RTL, AltHold…). A cell stays empty
                  when the vehicle has no such mode. For a button that is always one mode, add a quick mode button and pick the mode in its options.
                </Trans>
              </div>
            )}
          </aside>
        </div>
      </div>
      {incoming &&
        createPortal(
          <div className={`act-bank-ghost ${incoming.target && !incoming.target.ok ? "bad" : ""}`} style={{ left: incoming.cx + 12, top: incoming.cy + 12 }}>
            {incoming.item.label}
          </div>,
          document.body,
        )}

      <h3 className="layout-page-sub">
        <Trans>Confirmations</Trans>
      </h3>
      <p className="muted small layout-page-intro">
        <Trans>How the tab's risky buttons ask before acting. Every button in MCS that asks is on SETTINGS › Confirmations.</Trans>
      </p>
      <ConfirmTable where="Actions tab" />
    </div>
  );
}

/** Which preset is shown (and changed), its name, new / delete, and the vehicle types it is used
 *  for. A type is on one preset only: ticking it takes it off the other. */
function PresetBar(props: {
  presets: ActionsPresets;
  editing: string;
  liveId: string | null;
  locked: boolean;
  grid: ActionsGrid;
  onChoose: (id: string) => void;
}) {
  const { presets, editing, locked } = props;
  const name = presetName(editing, presets);
  /** The name as typed: an empty name isn't saved (it reads back as the default). */
  const [draft, setDraft] = useState<string | null>(null);
  const full = presets.presets.length >= MAX_PRESETS;
  const mainTypes = vehiclesOf(MAIN, presets);
  const mainName = presetName(MAIN, presets);
  const most = MAX_PRESETS + 1;
  return (
    <div className="act-presets">
      <div className="act-presets-row">
        <label>
          <Trans context="an Actions tab preset">Preset</Trans>{" "}
          <select
            value={editing}
            onChange={(e) => {
              setDraft(null);
              props.onChoose(e.target.value);
            }}
            title={t`The preset shown below (and changed)`}
          >
            {[MAIN, ...presets.presets.map((p) => p.id)].map((id) => {
              const types = vehiclesOf(id, presets);
              return (
                <option key={id} value={id}>
                  {presetName(id, presets)} · {types.length ? typeNames(types) : t`no vehicle type`}
                </option>
              );
            })}
          </select>
        </label>
        <input
          className="act-preset-name"
          aria-label={t`Preset name`}
          title={t`The preset's name`}
          maxLength={40}
          disabled={locked}
          value={draft ?? name}
          onChange={(e) => {
            setDraft(e.target.value);
            if (e.target.value.trim()) renamePreset(editing, e.target.value);
          }}
          onBlur={() => setDraft(null)}
        />
        <button
          disabled={locked || full}
          title={full ? t`There can be ${most} presets at most` : t`A new preset, starting as a copy of this one`}
          onClick={() => {
            const id = addPreset(props.grid);
            if (id) {
              setDraft(null);
              props.onChoose(id);
            }
          }}
        >
          ＋ <Trans>New preset</Trans>
        </button>
        <ConfirmButton
          label={t`Delete preset`}
          confirmId="delete"
          confirmLabel={t`Delete it?`}
          title={
            editing === MAIN
              ? t`${mainName} can't be deleted: it is used for every vehicle type no other preset has`
              : t`Delete ${name}; its vehicle types go back to ${mainName}`
          }
          disabled={locked || editing === MAIN}
          onConfirm={() => {
            deletePreset(editing);
            setDraft(null);
            props.onChoose(MAIN);
          }}
        />
        {props.liveId === editing && (
          <span className="act-preset-live">
            ● <Trans>On the Actions tab now</Trans>
          </span>
        )}
      </div>
      <div className="act-presets-row">
        <span className="muted">
          <Trans>Used for</Trans>
        </span>
        {editing === MAIN ? (
          <span>
            {mainTypes.length ? typeNames(mainTypes) : t`no vehicle type`}{" "}
            <span className="muted small">
              <Trans>(every vehicle type not ticked on another preset)</Trans>
            </span>
          </span>
        ) : (
          PRESET_VEHICLES.map((type) => {
            const owner = presetFor(type.id, presets);
            const elsewhere = owner !== editing && owner !== MAIN;
            const label = type.label;
            const ownerName = presetName(owner, presets);
            return (
              <label
                key={type.id}
                className="act-preset-type"
                title={
                  owner === editing
                    ? t`Untick: ${label} goes back to ${mainName}`
                    : elsewhere
                      ? t`Now on ${ownerName}: ticking moves it here`
                      : t`Now on ${mainName}`
                }
              >
                <input type="checkbox" checked={owner === editing} disabled={locked} onChange={(e) => setPresetVehicle(editing, type.id, e.target.checked)} />
                {label}
                {elsewhere && <span className="muted small">({ownerName})</span>}
              </label>
            );
          })
        )}
      </div>
    </div>
  );
}

/** Every button the grid can hold, by group; drag one onto the grid to add it. "Hide used" (a
 *  setting) leaves out the ones already on the grid; a heading is never used up. */
function ButtonBank(props: {
  bankRef: RefObject<HTMLElement | null>;
  grid: ActionsGrid;
  /** The previewed vehicle type's quick modes, to name the quick mode buttons. */
  firmwareModes: string[];
  locked: boolean;
  /** A grid tile is being dragged over the bank: dropping removes it. */
  dropHere: boolean;
  onAdd: (item: BankItem) => void;
  /** Select this tile on the grid (a used button clicked). */
  onShow: (key: string) => void;
  drag: {
    move: (item: BankItem, cx: number, cy: number) => void;
    drop: (item: BankItem, cx: number, cy: number) => void;
    cancel: () => void;
  };
}) {
  const { grid, locked } = props;
  const [hideUsed, setHideUsed] = useSetting<boolean>("actions.bank.hideUsed", false);
  const press = useRef<{ item: BankItem; x: number; y: number; dragging: boolean } | null>(null);
  /** The click that follows a drag's pointer-up is not a click. */
  const dragged = useRef(false);

  const down = (e: React.PointerEvent, item: BankItem) => {
    if (locked || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    press.current = { item, x: e.clientX, y: e.clientY, dragging: false };
  };
  const move = (e: React.PointerEvent) => {
    const p = press.current;
    if (!p) return;
    if (!p.dragging && Math.hypot(e.clientX - p.x, e.clientY - p.y) < DRAG_START) return;
    p.dragging = true;
    props.drag.move(p.item, e.clientX, e.clientY);
  };
  const up = (e: React.PointerEvent) => {
    const p = press.current;
    press.current = null;
    dragged.current = !!p?.dragging;
    if (p?.dragging) props.drag.drop(p.item, e.clientX, e.clientY);
  };
  const cancel = () => {
    press.current = null;
    props.drag.cancel();
  };

  const controls = useStore(controlsStore);
  const bank = useMemo(() => bankItems(controls), [controls]);
  const shown = (item: BankItem) => !(hideUsed && tilesOf(grid, item).length > 0);
  const anyShown = bank.some(shown);
  return (
    <aside ref={props.bankRef} className={`act-bank ${locked ? "locked" : ""} ${props.dropHere ? "drop" : ""}`}>
      <div className="act-bank-head">
        <span className="detail-title">
          <Trans>Button bank</Trans>
        </span>
        <span className="logic-spacer" />
        <label className="act-bank-hide" title={t`Leave out the buttons already on the grid`}>
          <input type="checkbox" checked={hideUsed} onChange={(e) => setHideUsed(e.target.checked)} />
          <Trans>Hide used</Trans>
        </label>
      </div>
      <div className="act-bank-list">
        {BANK_GROUPS.map((g) => {
          const items = bank.filter((b) => b.group === g && shown(b));
          if (items.length === 0) return null;
          return (
            <div key={g} className="act-bank-group">
              <div className="act-bank-group-name">{tileGroupLabel(g)}</div>
              {items.map((item) => {
                const on = tilesOf(grid, item);
                const quick = item.mode ? props.firmwareModes[Number(item.mode.slice(6))] : undefined;
                return (
                  <div
                    key={item.id}
                    className={`act-bank-item ${on.length ? "used" : ""}`}
                    role="button"
                    tabIndex={0}
                    title={`${item.hint}${on.length ? ` ${t`(on the grid: click to select it)`}` : ""}${locked ? ` ${t`(grid locked)`}` : `\n${t`Drag onto the grid, or double-click to add it`}`}`}
                    onPointerDown={(e) => down(e, item)}
                    onPointerMove={move}
                    onPointerUp={up}
                    onPointerCancel={cancel}
                    onClick={() => {
                      if (dragged.current) dragged.current = false;
                      else if (on[0]) props.onShow(on[0].key);
                    }}
                    onDoubleClick={() => !locked && props.onAdd(item)}
                    onKeyDown={(e) => e.key === "Enter" && !locked && props.onAdd(item)}
                  >
                    <span className="act-bank-label">{item.label}</span>
                    {item.mode && <span className="muted act-bank-sub">{quick ?? "–"}</span>}
                    <span className="act-bank-used">{on.length ? "✓" : ""}</span>
                  </div>
                );
              })}
            </div>
          );
        })}
        {!anyShown && (
          <div className="muted small">
            <Trans>Every button is on the grid.</Trans>
          </div>
        )}
      </div>
      {props.dropHere && (
        <div className="act-bank-drop">
          <Trans>Drop to remove it from the grid</Trans>
        </div>
      )}
    </aside>
  );
}

interface Drag {
  key: string;
  kind: "move" | "size";
  px: number;
  py: number;
  /** Where it would go now. */
  target: GridTile;
  /** Over the button bank: dropping removes the tile. */
  toBank: boolean;
}

/** The preview (real tiles, not clickable) with a layer on top for selecting, moving and
 *  resizing tiles cell by cell. */
function GridStage(props: {
  stageRef: RefObject<HTMLDivElement | null>;
  bankRef: RefObject<HTMLElement | null>;
  grid: ActionsGrid;
  v: Parameters<typeof ActionsGridView>[0]["v"];
  modes: Parameters<typeof ActionsGridView>[0]["modes"];
  locked: boolean;
  selected: string | null;
  /** Where a button dragged from the bank would go. */
  incoming: (Box & { ok: boolean }) | null;
  onSelect: (k: string | null) => void;
  onChange: (g: ActionsGrid) => void;
  onRemove: (t: GridTile) => void;
  onOverBank: (over: boolean) => void;
  onRefused: (msg: string) => void;
}) {
  const { grid, locked } = props;
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const { H, cellW, box } = stageGeom(grid);

  const start = (e: React.PointerEvent, tile: GridTile, kind: Drag["kind"]) => {
    e.stopPropagation();
    props.onSelect(tile.key);
    if (locked || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const d = { key: tile.key, kind, px: e.clientX, py: e.clientY, target: tile, toBank: false };
    dragRef.current = d;
    setDrag(d);
  };
  const move = (e: React.PointerEvent) => {
    const d = dragRef.current;
    if (!d) return;
    const tile = grid.tiles.find((x) => x.key === d.key)!;
    const dc = Math.round((e.clientX - d.px) / (cellW + GAP));
    const dr = Math.round((e.clientY - d.py) / (ROW_H + GAP));
    const target =
      d.kind === "move"
        ? { ...tile, x: Math.max(0, Math.min(grid.cols - tile.w, tile.x + dc)), y: Math.max(0, Math.min(grid.rows - tile.h, tile.y + dr)) }
        : { ...tile, w: Math.max(1, Math.min(grid.cols - tile.x, tile.w + dc)), h: Math.max(1, Math.min(grid.rows - tile.y, tile.h + dr)) };
    const toBank = d.kind === "move" && inside(props.bankRef.current, e.clientX, e.clientY);
    if (toBank !== d.toBank) props.onOverBank(toBank);
    const next = { ...d, target, toBank };
    dragRef.current = next;
    setDrag(next);
  };
  const end = () => {
    const d = dragRef.current;
    dragRef.current = null;
    setDrag(null);
    if (!d) return;
    const tile = grid.tiles.find((x) => x.key === d.key)!;
    if (d.toBank) {
      props.onOverBank(false);
      props.onRemove(tile);
      return;
    }
    if (d.target.x === tile.x && d.target.y === tile.y && d.target.w === tile.w && d.target.h === tile.h) return;
    if (fits(grid, d.target)) props.onChange({ ...grid, tiles: grid.tiles.map((x) => (x.key === d.key ? d.target : x)) });
    else props.onRefused(t`Those cells are taken: a tile can only go on free cells.`);
  };

  const targetFits = drag ? fits(grid, drag.target) : true;
  return (
    <div
      ref={props.stageRef}
      className={`act-stage ${locked ? "locked" : ""}`}
      style={{ width: STAGE_W, height: H }}
      onPointerDown={() => props.onSelect(null)}
    >
      {/* Cell guides under the preview, so they show only in empty cells. */}
      <div className="act-stage-layer act-stage-cells">
        {Array.from({ length: grid.rows * grid.cols }, (_, i) => (
          <div key={i} className="act-cell" style={box({ x: i % grid.cols, y: Math.floor(i / grid.cols), w: 1, h: 1 })} />
        ))}
      </div>
      <div className="act-stage-preview">
        <ActionsGridView grid={grid} v={props.v} modes={props.modes} preview />
      </div>
      <div className="act-stage-layer" onPointerMove={move} onPointerUp={end} onPointerCancel={end}>
        {grid.tiles.map((tile) => {
          const name = tileName(tile);
          return (
            <div
              key={tile.key}
              className={`act-box ${props.selected === tile.key ? "selected" : ""} ${drag?.key === tile.key ? "dragging" : ""}`}
              style={box(tile)}
              title={locked ? t`${name} (grid locked)` : t`${name}: drag to move, or onto the button bank to remove`}
              onPointerDown={(e) => start(e, tile, "move")}
            >
              {props.selected === tile.key && <span className="act-box-label">{name}</span>}
              {!locked && <span className="act-box-size" title={t`Drag to change the size`} onPointerDown={(e) => start(e, tile, "size")} />}
            </div>
          );
        })}
        {drag && !drag.toBank && <div className={`act-ghost ${targetFits ? "ok" : "bad"}`} style={box(drag.target)} />}
        {props.incoming && <div className={`act-ghost ${props.incoming.ok ? "ok" : "bad"}`} style={box(props.incoming)} />}
      </div>
    </div>
  );
}
