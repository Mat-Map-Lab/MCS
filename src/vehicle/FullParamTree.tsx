// VEHICLE > Full Parameter Tree, after Mission Planner's: a prefix tree on the left, the
// parameters of the chosen group on the right (Name, Value, Default, Units, Options,
// Description, Fav), edits held as pending (highlighted) until "Write Params". Search, Modified /
// Non-default / Favorites filters, .param load/save, compare with a file, commit to flash.
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ask, message, open, save } from "@tauri-apps/plugin-dialog";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { componentLabel, selectedComponentStore, snapshotStore, vehicleStore } from "../core/telemetry";
import type { Firmware, Param, ParamMeta } from "../core/types";
import {
  type CompareRow,
  commitToFlash,
  compareWithFile,
  describeMeta,
  discardPending,
  docsName,
  fromLink,
  onThisLink,
  isIntegerParam,
  loadFile,
  listMeta,
  loadMeta,
  metaStore,
  paramStore,
  pendingWarnings,
  refreshParams,
  saveFile,
  setPending,
  sourceLabel,
  writePending,
} from "./paramStore";
import { type TreeNode, buildTree } from "./paramTree";
import { FAV_KEY, addToGroup, groupIndexOf, groupKey, groupLabel, removeFromGroup, renameGroup, useParamGroups } from "./paramGroups";
import { ParamWarning, editedParamWarning } from "./paramWarnings";
import { ContextMenu, MenuItem } from "../shell/ContextMenu";

/**
 * Write the pending changes, asking first when it matters (warnings, armed vehicle), and report
 * what wasn't written / needs a reboot. Shared by the parameter tree and the Param Groups panel.
 */
export async function writeParamsInteractive(): Promise<void> {
  const s = paramStore.get();
  const vehicle = vehicleStore.get();
  const warnings = pendingWarnings();
  const n = s.pending.size;
  const paragraphs = [plural(n, { one: "Write # parameter?", other: "Write # parameters?" })];
  if (warnings.length) paragraphs.push(warnings.join("\n"));
  if (vehicle?.armed) paragraphs.push(t`The vehicle is ARMED.`);
  const text = warnings.length || vehicle?.armed ? paragraphs.join("\n\n") : "";
  if (text && !(await ask(text, { title: t`Write Params`, kind: "warning" }))) return;
  const r = await writePending();
  const lines: string[] = [];
  const failed = r.failed.join("\n");
  const reboot = r.rebootNeeded.join(", ");
  if (r.failed.length) lines.push(t`Not written:\n${failed}`);
  if (r.rebootNeeded.length) lines.push(t`Reboot the autopilot for these to take effect:\n${reboot}`);
  if (lines.length) await message(lines.join("\n\n"), { title: t`Write Params`, kind: r.failed.length ? "warning" : "info" });
  // Enabling a feature makes its parameters appear: read them, as Mission Planner does (asking
  // first while armed: reading every parameter over a weak link in flight can take minutes).
  if (r.enabledFeature) {
    const armedNow = vehicleStore.get()?.armed;
    if (
      !armedNow ||
      (await ask(t`New parameters appeared after enabling a feature. The vehicle is ARMED: re-read all parameters now?`, {
        title: t`Refresh Params`,
        kind: "warning",
      }))
    ) {
      const s = paramStore.get();
      await refreshParams(s.sysid !== null && s.compid !== null ? { sysid: s.sysid, compid: s.compid } : undefined);
    }
  }
}

const filters = () => [{ name: t`Parameter file`, extensions: ["param", "parm"] }];
const ROW_H = 28;
// Labels are getters: `t` runs when the list is shown, in the language of the moment.
const FIRMWARES: { id: Firmware; label: string }[] = [
  {
    id: "ArduPlane",
    get label() {
      return t({ message: "Plane", context: "vehicle type" });
    },
  },
  {
    id: "ArduCopter",
    get label() {
      return t({ message: "Copter", context: "vehicle type" });
    },
  },
  {
    id: "ArduRover",
    get label() {
      return t({ message: "Rover", context: "vehicle type" });
    },
  },
  {
    id: "ArduSub",
    get label() {
      return t({ message: "Sub", context: "vehicle type" });
    },
  },
];

/** Compact number text: integers as integers, floats to ~7 significant digits (float32). */
export function fmt(v: number | null | undefined, integer = false): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return "";
  if (integer || Number.isInteger(v)) return String(Math.round(v));
  return String(Number(v.toPrecision(7)));
}

const bitsOf = (v: number) => Math.round(v) >>> 0;

/** The page's view state (search, filters, group, selection, comparison), kept across mounts. */
const kept = new Map<string, unknown>();
function useKept<T>(key: string, initial: T): [T, (v: T) => void] {
  const [v, setV] = useState<T>(() => (kept.has(key) ? (kept.get(key) as T) : initial));
  const set = useCallback(
    (x: T) => {
      kept.set(key, x);
      setV(x);
    },
    [key],
  );
  return [v, set];
}

export function FullParamTree() {
  const s = useThrottledStore(paramStore, 100);
  // A component other than an autopilot has no parameter dictionary (listMeta).
  const meta = listMeta(useStore(metaStore), s);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const snap = useThrottledStore(snapshotStore, 500);
  const picked = useStore(selectedComponentStore);
  const pickedOnLink = picked ? snap.components.find((c) => c.sysid === picked.sysid && c.compid === picked.compid) : undefined;
  /** Refresh reads this component: "1-ADSB", or null for the vehicle's autopilot. */
  const pickedName = pickedOnLink && !pickedOnLink.autopilot ? componentLabel(pickedOnLink) : null;
  const [favs, setFavs] = useSetting<string[]>("params.favourites", []);
  /** Tree column width the user dragged to (px); null = as wide as its widest visible row. */
  const [treeWidth, setTreeWidth] = useSetting<number | null>("params.treeWidth", null);
  const treeRef = useRef<HTMLElement>(null);
  // What the page shows stays while the user is on another screen (the page is unmounted).
  const [search, setSearch] = useKept("search", "");
  const [onlyModified, setOnlyModified] = useKept("onlyModified", false);
  const [onlyNonDefault, setOnlyNonDefault] = useKept("onlyNonDefault", false);
  const [onlyFavs, setOnlyFavs] = useKept("onlyFavs", false);
  const [group, setGroup] = useKept("group", "");
  const [selected, setSelected] = useKept<string | null>("selected", null);
  const [compare, setCompare] = useKept<CompareRow[] | null>("compare", null);
  const [running, setRunning] = useState(false);
  // A write keeps running when the page is left: back on it, nothing starts another meanwhile.
  const busy = running || !!s.writing;
  const favSet = useMemo(() => new Set(favs), [favs]);

  const tree = useMemo(() => buildTree(s.params.map((p) => p.name)), [s.params]);
  const m = meta?.params;
  const docs = describeMeta(meta);
  const docName = docsName(meta);

  const groups = useParamGroups();
  /** The tree's pick: a prefix ("" = All), favorites, or a user group. */
  const groupIdx = groupIndexOf(group);
  const groupList = groupIdx !== null ? (groups[groupIdx]?.params ?? []) : null;
  // The group being shown was deleted: back to All.
  useEffect(() => {
    if (groupIdx !== null && groupIdx >= groups.length) setGroup("");
  }, [groupIdx, groups.length]);
  const rows = useMemo(() => {
    const q = search.trim().toUpperCase();
    const inGroup = groupList ? new Set(groupList) : null;
    const list = s.params.filter((p) => {
      if (inGroup) {
        if (!inGroup.has(p.name)) return false;
      } else if (group === FAV_KEY) {
        if (!favSet.has(p.name)) return false;
      } else if (group && !p.name.startsWith(group)) return false;
      if (onlyModified && !s.pending.has(p.name)) return false;
      if (onlyFavs && !favSet.has(p.name)) return false;
      if (onlyNonDefault && (p.default === null || Math.abs(p.value - p.default) < 1e-6)) return false;
      if (q) {
        const d = m?.[p.name];
        const hay = `${p.name} ${d?.displayName ?? ""} ${d?.description ?? ""}`.toUpperCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
    // A user group keeps the order its parameters were added in.
    if (groupList) {
      const order = new Map(groupList.map((n, i) => [n, i]));
      return list.sort((a, b) => order.get(a.name)! - order.get(b.name)!);
    }
    // Favorites first, like Mission Planner.
    return [...list.filter((p) => favSet.has(p.name)), ...list.filter((p) => !favSet.has(p.name))];
  }, [s.params, s.pending, group, groupList, onlyModified, onlyFavs, onlyNonDefault, search, favSet, m]);

  const connected = fromLink(s, snap);
  const canRead = !!pickedOnLink && (pickedOnLink.autopilot ? !!vehicle?.connected : true);
  const selParam = selected ? s.byName.get(selected) : undefined;

  const toggleFav = (name: string) => setFavs(favSet.has(name) ? favs.filter((f) => f !== name) : [...favs, name]);

  const run = async (fn: () => Promise<void>) => {
    setRunning(true);
    try {
      await fn();
    } catch (e) {
      await message(String(e), { title: t`Parameters`, kind: "error" });
    } finally {
      setRunning(false);
    }
  };

  const onRefresh = () =>
    run(async () => {
      if (vehicle?.armed && !(await ask(t`The vehicle is ARMED. Re-read all parameters anyway?`, { title: t`Refresh Params`, kind: "warning" }))) return;
      await refreshParams();
    });

  const onWrite = () => run(writeParamsInteractive);

  const onLoad = () =>
    run(async () => {
      const path = await open({ filters: filters(), multiple: false, directory: false });
      if (typeof path !== "string") return;
      const r = await loadFile(path);
      if (r.unknown.length || r.changed || r.unchanged) {
        const parts = [
          plural(r.changed, { one: "# value differs and is ready to write (highlighted).", other: "# values differ and are ready to write (highlighted)." }),
        ];
        const count = r.unknown.length;
        const names = r.unknown.slice(0, 20).join(", ") + (r.unknown.length > 20 ? " …" : "");
        if (count) parts.push(t`Not on this vehicle (${count}): ${names}`);
        if (s.sysid !== null) await message(parts.join("\n\n"), { title: t`Load from file`, kind: "info" });
      }
    });

  const onSave = () =>
    run(async () => {
      const path = await save({ filters: filters(), defaultPath: "params.param" });
      if (path) await saveFile(path);
    });

  const onCompare = () =>
    run(async () => {
      const path = await open({ filters: filters(), multiple: false, directory: false });
      if (typeof path === "string") setCompare(await compareWithFile(path));
    });

  const onCommit = () =>
    run(async () => {
      await commitToFlash();
      await message(t`Parameters committed to the autopilot's permanent storage.`, { title: t`Commit Params`, kind: "info" });
    });

  const pendingCount = s.pending.size;
  const source = sourceLabel(s.source);
  const component = s.component;
  const sysid = s.sysid;
  const paramCount = s.params.length;
  const listFrom = component ? t`${component} via ${source}` : sysid !== null ? t`vehicle ${sysid} via ${source}` : source;
  const loadPercent = s.loading?.total ? Math.round((100 * s.loading.done) / s.loading.total) : null;
  const waitingFor = s.waitingForDisarm;
  const writeDone = s.writing?.done;
  const writeTotal = s.writing?.total;
  const pickedSysid = picked?.sysid ?? 0;
  const dictionary = s.component ? t`none for this component` : meta ? docs.text : s.firmware === "Px4" ? t`not available for PX4` : docs.text;

  return (
    <div className="param-page">
      <div className="param-toolbar">
        <button
          className="danger"
          onClick={onRefresh}
          disabled={!canRead || busy || !!s.loading}
          title={pickedName ? t`Read all parameters from ${pickedName} (picked in the vehicle list, top right)` : t`Read all parameters from the vehicle`}
        >
          <Trans>⟳ Refresh Params</Trans>
        </button>
        <button className="primary" onClick={onWrite} disabled={!connected || !s.pending.size || busy} title={t`Write the highlighted changes to the vehicle`}>
          {/* Room for a 4-digit count, so the button doesn't change width as edits come and go. */}
          <span className="size-stack">
            <span>{pendingCount ? t`⇪ Write Params (${pendingCount})` : t`⇪ Write Params`}</span>
            <span className="size-hidden" aria-hidden>
              {t`⇪ Write Params (8888)`}
            </span>
          </span>
        </button>
        <button onClick={() => discardPending()} disabled={!s.pending.size || busy} title={t`Forget all unwritten changes`}>
          <Trans context="discard parameter changes">Discard</Trans>
        </button>
        <span className="sep" />
        <button onClick={onLoad} disabled={busy} title={t`Load a .param file (its values become changes to write)`}>
          <Trans>Load from file</Trans>
        </button>
        <button onClick={onSave} disabled={busy || !s.params.length} title={t`Save the shown values to a .param file`}>
          <Trans>Save to file</Trans>
        </button>
        <button onClick={onCompare} disabled={busy || !s.params.length} title={t`Compare with a .param file and pick values to take`}>
          <Trans>Compare Params</Trans>
        </button>
        <button
          onClick={onCommit}
          disabled={!connected || busy}
          title={t`Save to the autopilot's permanent storage (ArduPilot already does this on every write)`}
        >
          <Trans>Commit Params</Trans>
        </button>
        <span className="sep" />
        <input className="param-search" placeholder={t`Search name or description…`} value={search} onChange={(e) => setSearch(e.target.value)} />
        <label title={t`Only parameters with unwritten changes`}>
          <input type="checkbox" checked={onlyModified} onChange={(e) => setOnlyModified(e.target.checked)} /> <Trans>Modified</Trans>
        </label>
        <label title={s.hasDefaults ? t`Only parameters that differ from the firmware default` : t`Defaults are only known when read over MAVFTP (ArduPilot)`}>
          <input type="checkbox" disabled={!s.hasDefaults} checked={onlyNonDefault} onChange={(e) => setOnlyNonDefault(e.target.checked)} />{" "}
          <Trans>Non-default</Trans>
        </label>
        <label title={t`Only favorites (★)`}>
          <input type="checkbox" checked={onlyFavs} onChange={(e) => setOnlyFavs(e.target.checked)} /> ★
        </label>
      </div>

      <div className="param-status">
        {s.loading ? (
          <span className="param-progress">
            {loadPercent !== null ? t`Reading parameters… ${loadPercent}%` : t`Reading parameters…`}
            <span className="bar">
              <span style={{ width: `${s.loading.total ? (100 * s.loading.done) / s.loading.total : 5}%` }} />
            </span>
          </span>
        ) : s.writing ? (
          <span className="param-progress">
            <Trans>
              Writing {writeDone} / {writeTotal}
            </Trans>
            <span className="bar">
              <span style={{ width: `${(100 * s.writing.done) / Math.max(1, s.writing.total)}%` }} />
            </span>
          </span>
        ) : s.params.length ? (
          <span>
            {plural(paramCount, { one: "# parameter", other: "# parameters" })} · {listFrom}
            {s.sysid !== null && !connected && (
              <span className="bad-text">
                {" · "}
                {onThisLink(s) ? t`not connected (values may be stale)` : t`read on an earlier connection: Refresh Params (values may be stale)`}
              </span>
            )}
          </span>
        ) : s.waitingForDisarm !== null ? null : (
          <span className="muted">
            {canRead ? t`No parameters read yet: Refresh Params.` : t`Connect a vehicle to read its parameters, or Load from file to view one offline.`}
          </span>
        )}
        {s.waitingForDisarm !== null && !s.loading && (
          <span className="warn-text">
            {s.params.length ? " · " : ""}
            <Trans>Vehicle {waitingFor} is armed: its parameters will be read when it disarms (Refresh Params reads them now)</Trans>
          </span>
        )}
        {s.error && <span className="bad-text"> · {s.error}</span>}
        {!s.loading && picked && s.params.length > 0 && !(s.sysid === picked.sysid && s.compid === picked.compid) && (
          <span className="warn-text">
            {" · "}
            {pickedName
              ? t`${pickedName} is picked: Refresh Params reads its parameters`
              : t`Vehicle ${pickedSysid} is picked: Refresh Params reads its parameters`}
          </span>
        )}
        <span className="grow" />
        <span className={docs.warn ? "warn-text" : "muted"} title={docs.title}>
          <Trans>Parameter dictionary: {dictionary}</Trans>
        </span>
        {s.sysid === null && s.params.length > 0 && (
          <select
            value={meta?.firmware ?? ""}
            onChange={(e) => loadMeta(e.target.value as Firmware)}
            title={t`Vehicle type for the parameter dictionary of this file`}
          >
            <option value="" disabled>
              {t`Vehicle type…`}
            </option>
            {FIRMWARES.map((f) => (
              <option key={f.id} value={f.id}>
                {f.label}
              </option>
            ))}
          </select>
        )}
      </div>

      <div className="param-main">
        <nav ref={treeRef} className={`param-tree ${treeWidth === null ? "auto" : ""}`} style={treeWidth === null ? undefined : { width: treeWidth }}>
          {/* Favorites and the user groups, above the prefix tree. */}
          <div className="tree-groups">
            <div className={`tree-row ${group === FAV_KEY ? "active" : ""}`} onClick={() => setGroup(FAV_KEY)} title={t`Your favorite parameters (★)`}>
              <span className="tree-toggle">★</span>
              <span className="tree-label">
                <Trans>Favorites</Trans>
              </span>
              <span className="tree-count">{favs.length}</span>
            </div>
            {groups.map((g, i) => (
              <GroupTreeRow key={i} index={i} name={g.name} count={g.params.length} active={group === groupKey(i)} onPick={() => setGroup(groupKey(i))} />
            ))}
          </div>
          <TreeView node={tree} group={group} onPick={setGroup} depth={0} />
        </nav>
        <TreeResizer
          current={() => treeRef.current?.getBoundingClientRect().width ?? 200}
          onResize={(w) => setTreeWidth(Math.round(Math.min(800, Math.max(80, w))))}
          onAutoFit={() => setTreeWidth(null)}
        />
        <div className="param-right">
          <ParamGrid
            rows={rows}
            meta={m}
            docs={docName}
            pending={s.pending}
            hasDefaults={s.hasDefaults}
            favs={favSet}
            selected={selected}
            onSelect={setSelected}
            onToggleFav={toggleFav}
          />
          <ParamDetail
            param={selParam}
            meta={selParam ? m?.[selParam.name] : undefined}
            pending={selParam ? s.pending.get(selParam.name) : undefined}
            docs={docName}
          />
        </div>
      </div>

      {compare && <CompareDialog rows={compare} onClose={() => setCompare(null)} />}
    </div>
  );
}

/** Drag handle between the tree and the parameter list: drag to resize, double-click to fit the
 *  tree's text again. */
function TreeResizer(props: { current: () => number; onResize: (w: number) => void; onAutoFit: () => void }) {
  // `dir`: -1 right to left (Hebrew), where the tree is on the right.
  const drag = useRef<{ x: number; w: number; dir: number } | null>(null);
  return (
    <div
      className="param-tree-resizer"
      title={t`Drag to resize · double-click to fit the names`}
      onPointerDown={(e) => {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        const dir = getComputedStyle(e.currentTarget).direction === "rtl" ? -1 : 1;
        drag.current = { x: e.clientX, w: props.current(), dir };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (d) props.onResize(d.w + (e.clientX - d.x) * d.dir);
      }}
      onPointerUp={() => (drag.current = null)}
      onDoubleClick={props.onAutoFit}
    />
  );
}

/** Inline rename: a text box that commits on Enter / leaving it, Esc cancels. */
export function RenameInput({ value, onDone }: { value: string; onDone: (name: string | null) => void }) {
  const [text, setText] = useState(value);
  return (
    <input
      className="rename-input"
      autoFocus
      value={text}
      maxLength={40}
      onFocus={(e) => e.target.select()}
      onChange={(e) => setText(e.target.value)}
      onClick={(e) => e.stopPropagation()}
      onBlur={() => onDone(text.trim() && text !== value ? text : null)}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") onDone(null);
      }}
    />
  );
}

/** A user group in the tree: click to list it, double-click to rename. */
function GroupTreeRow(props: { index: number; name: string; count: number; active: boolean; onPick: () => void }) {
  const [editing, setEditing] = useState(false);
  return (
    <div
      className={`tree-row ${props.active ? "active" : ""}`}
      onClick={props.onPick}
      onDoubleClick={() => setEditing(true)}
      title={t`Your parameter group (right-click a parameter to add it). Double-click to rename.`}
    >
      <span className="tree-toggle">▣</span>
      {editing ? (
        <RenameInput
          value={props.name}
          onDone={(n) => {
            if (n) renameGroup(props.index, n);
            setEditing(false);
          }}
        />
      ) : (
        <span className="tree-label">{groupLabel(props.name)}</span>
      )}
      <span className="tree-count">{props.count}</span>
    </div>
  );
}

function TreeView(props: { node: TreeNode; group: string; onPick: (p: string) => void; depth: number }) {
  const { node, group, onPick, depth } = props;
  const [open, setOpen] = useState(depth === 0);
  const active = group === node.prefix;
  // Keep the branch holding the chosen group open.
  useEffect(() => {
    if (group.startsWith(node.prefix) && node.prefix) setOpen(true);
  }, [group, node.prefix]);
  return (
    <div className="tree-node">
      <div className={`tree-row ${active ? "active" : ""}`} style={{ paddingInlineStart: 6 + depth * 14 }} onClick={() => onPick(node.prefix)}>
        {node.children.length ? (
          <span
            className="tree-toggle"
            onClick={(e) => {
              e.stopPropagation();
              setOpen(!open);
            }}
          >
            {open ? "▾" : "▸"}
          </span>
        ) : (
          <span className="tree-toggle" />
        )}
        <span className="tree-label">{node.label}</span>
        <span className="tree-count">{node.count}</span>
      </div>
      {open && node.children.map((c) => <TreeView key={c.prefix} node={c} group={group} onPick={onPick} depth={depth + 1} />)}
    </div>
  );
}

/** The parameter list (virtualized), with a right-click menu per row (favorite, groups). */
export function ParamGrid(props: {
  rows: Param[];
  meta: Record<string, ParamMeta> | undefined;
  /** Name of the parameter dictionary shown ("ArduPilot 4.5.7"): parameters it lacks say so. */
  docs?: string;
  pending: Map<string, number>;
  hasDefaults: boolean;
  favs: Set<string>;
  selected: string | null;
  onSelect: (n: string) => void;
  onToggleFav: (n: string) => void;
  /** Shown when there are no rows. */
  empty?: React.ReactNode;
}) {
  const { rows, meta, pending, hasDefaults } = props;
  const scrollRef = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; name: string; doc: Document } | null>(null);
  const openMenu = (name: string, e: React.MouseEvent) => {
    e.preventDefault();
    props.onSelect(name);
    setMenu({ x: e.clientX, y: e.clientY, name, doc: e.currentTarget.ownerDocument });
  };
  const [scroll, setScroll] = useState({ top: 0, height: 600 });
  useEffect(() => {
    const el = scrollRef.current!;
    const ro = new ResizeObserver(() => setScroll((s) => ({ ...s, height: el.clientHeight })));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  // Back to the top when the list changes (new group / filter).
  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
  }, [rows.length]);

  // Only the visible rows are rendered (1,500+ parameters stay smooth).
  const first = Math.max(0, Math.floor(scroll.top / ROW_H) - 10);
  const last = Math.min(rows.length, Math.ceil((scroll.top + scroll.height) / ROW_H) + 10);

  return (
    <div className={`param-grid ${hasDefaults ? "" : "no-defaults"}`}>
      <div className="param-row param-head">
        <span>
          <Trans>Name</Trans>
        </span>
        <span>
          <Trans>Value</Trans>
        </span>
        <span className="col-default">
          <Trans context="default value">Default</Trans>
        </span>
        <span>
          <Trans>Units</Trans>
        </span>
        <span>
          <Trans>Options</Trans>
        </span>
        <span>
          <Trans>Description</Trans>
        </span>
        <span title={t`Favorite`}>★</span>
      </div>
      <div className="param-scroll" ref={scrollRef} onScroll={(e) => setScroll({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}>
        <div style={{ height: rows.length * ROW_H, position: "relative" }}>
          {rows.slice(first, last).map((p, i) => (
            <ParamRow
              key={p.name}
              top={(first + i) * ROW_H}
              p={p}
              meta={meta?.[p.name]}
              undocumented={meta && !meta[p.name] ? props.docs : undefined}
              pending={pending.get(p.name)}
              fav={props.favs.has(p.name)}
              selected={props.selected === p.name}
              onSelect={() => props.onSelect(p.name)}
              onToggleFav={() => props.onToggleFav(p.name)}
              onContextMenu={(e) => openMenu(p.name, e)}
            />
          ))}
        </div>
        {rows.length === 0 && <div className="param-empty muted">{props.empty ?? t`No parameters match.`}</div>}
      </div>
      {menu && (
        <ContextMenu x={menu.x} y={menu.y} doc={menu.doc} container={scrollRef.current} className="param-menu" onClose={() => setMenu(null)}>
          <ParamMenu name={menu.name} fav={props.favs.has(menu.name)} onToggleFav={() => props.onToggleFav(menu.name)} close={() => setMenu(null)} />
        </ContextMenu>
      )}
    </div>
  );
}

/** Right-click menu of a parameter: favorite, and add to / remove from each user group. */
function ParamMenu(props: { name: string; fav: boolean; onToggleFav: () => void; close: () => void }) {
  const groups = useParamGroups();
  const act = (fn: () => void) => () => {
    fn();
    props.close();
  };
  return (
    <>
      <div className="menu-coords">{props.name}</div>
      <MenuItem onClick={act(props.onToggleFav)}>{props.fav ? t`★ Remove from favorites` : t`☆ Add to favorites`}</MenuItem>
      <hr />
      {groups.length === 0 && (
        <div className="menu-coords">
          <Trans>No groups (Param Groups → ＋ New group)</Trans>
        </div>
      )}
      {groups.map((g, i) => {
        const param = props.name;
        const group = groupLabel(g.name);
        return g.params.includes(param) ? (
          <MenuItem key={i} onClick={act(() => removeFromGroup(i, param))} title={t`Take ${param} out of ${group}`}>
            <Trans>✓ In {group}: remove</Trans>
          </MenuItem>
        ) : (
          <MenuItem key={i} onClick={act(() => addToGroup(i, param))}>
            <Trans>Add to {group}</Trans>
          </MenuItem>
        );
      })}
      <hr />
      <MenuItem onClick={act(() => void navigator.clipboard?.writeText(props.name))}>
        <Trans>Copy name</Trans>
      </MenuItem>
    </>
  );
}

function ParamRow(props: {
  top: number;
  p: Param;
  meta: ParamMeta | undefined;
  /** Set when the parameter dictionary shown (this name) has no entry for the parameter. */
  undocumented?: string;
  pending: number | undefined;
  fav: boolean;
  selected: boolean;
  onSelect: () => void;
  onToggleFav: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}) {
  const { p, meta, pending } = props;
  const dictionary = props.undocumented;
  const value = pending ?? p.value;
  const integer = isIntegerParam(p) || !!meta?.values.length || !!meta?.bitmask.length;
  const outOfRange = !!meta?.range && (value < meta.range[0] || value > meta.range[1]);
  const nonDefault = p.default !== null && Math.abs(p.value - p.default) > 1e-6;
  const cls = [
    "param-row",
    props.selected ? "selected" : "",
    pending !== undefined ? "pending" : "",
    outOfRange ? "out-of-range" : "",
    editedParamWarning(p.name, p.value, value) ? "param-danger" : "",
  ].join(" ");
  return (
    <div className={cls} style={{ top: props.top }} onMouseDown={props.onSelect} onContextMenu={props.onContextMenu}>
      <span className="col-name" title={meta?.displayName || p.name}>
        {p.name}
      </span>
      <span>
        <ValueInput
          value={value}
          integer={integer}
          readOnly={!!meta?.readOnly}
          onCommit={(v) => setPending(p.name, v)}
          title={outOfRange ? outsideText(meta!.range!) : undefined}
        />
      </span>
      <span className={`col-default ${nonDefault ? "non-default" : ""}`}>{fmt(p.default, integer)}</span>
      <span className="col-units" title={meta?.units}>
        {meta?.units}
      </span>
      <span className="col-options">
        <OptionsCell p={p} meta={meta} value={value} />
      </span>
      {props.undocumented ? (
        <span className="col-desc undocumented" title={undocumentedText(props.undocumented)}>
          <Trans>Not in the {dictionary} dictionary</Trans>
        </span>
      ) : (
        <span className="col-desc" title={meta?.description}>
          {meta?.displayName ? `${meta.displayName}: ` : ""}
          {meta?.description}
        </span>
      )}
      <span>
        <button className={`fav ${props.fav ? "on" : ""}`} onClick={props.onToggleFav} title={props.fav ? t`Remove from favorites` : t`Add to favorites`}>
          {props.fav ? "★" : "☆"}
        </button>
      </span>
    </div>
  );
}

/** `v` moved one `step` up (dir 1) or down (-1), kept inside `range` (not snapped to a grid:
 *  1505 + 100 is 1605). */
export function stepValue(v: number, dir: 1 | -1, step: number, range?: [number, number] | null): number {
  const next = Math.round((v + dir * step) * 1e6) / 1e6; // no float dust (0.1 + 0.2)
  return range ? Math.min(range[1], Math.max(range[0], next)) : next;
}

/** Number input: commits on Enter / blur, Esc reverts. With `step`, the Up / Down arrow keys and
 *  the mouse wheel (only while the box has focus, so scrolling the page never changes a value)
 *  change the value by it, kept inside `range`. With `autoCommitMs`, a stepped value is also
 *  committed by itself that long after the last step (as when stepping with the ▲ ▼ arrows). */
export function ValueInput(props: {
  value: number;
  integer: boolean;
  readOnly: boolean;
  onCommit: (v: number) => void;
  title?: string;
  className?: string;
  step?: number;
  range?: [number, number] | null;
  ariaLabel?: string;
  autoCommitMs?: number;
}) {
  const [text, setTextState] = useState<string | null>(null);
  /** Stepped (keys / wheel) and waiting for its auto-commit: shown like a pending edit. */
  const [stepped, setStepped] = useState(false);
  // Read by the wheel listener and the auto-commit timer, which outlive a render.
  const textRef = useRef<string | null>(null);
  const propsRef = useRef(props);
  propsRef.current = props;
  const inputRef = useRef<HTMLInputElement>(null);
  const timer = useRef<number | undefined>(undefined);
  const setText = (t: string | null) => {
    textRef.current = t;
    setTextState(t);
  };
  const shown = text ?? fmt(props.value, props.integer);
  const commit = () => {
    window.clearTimeout(timer.current);
    const t = textRef.current;
    if (t === null) return;
    const n = Number(t.trim().replace(",", "."));
    const p = propsRef.current;
    if (t.trim() !== "" && Number.isFinite(n)) p.onCommit(p.integer ? Math.round(n) : n);
    setText(null);
    setStepped(false);
  };
  const step = (dir: 1 | -1) => {
    const p = propsRef.current;
    if (!p.step || p.readOnly) return;
    const t = textRef.current;
    const typed = Number((t ?? "").trim().replace(",", "."));
    const from = t !== null && t.trim() !== "" && Number.isFinite(typed) ? typed : p.value;
    setText(fmt(stepValue(from, dir, p.step, p.range), p.integer));
    if (p.autoCommitMs !== undefined) {
      window.clearTimeout(timer.current);
      setStepped(true);
      timer.current = window.setTimeout(commit, p.autoCommitMs);
    }
  };
  const stepRef = useRef(step);
  stepRef.current = step;
  // React's onWheel is passive (can't stop the page scrolling): listen directly.
  useEffect(() => {
    const el = inputRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (document.activeElement !== el || !propsRef.current.step || propsRef.current.readOnly || e.deltaY === 0) return;
      e.preventDefault();
      stepRef.current(e.deltaY < 0 ? 1 : -1);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);
  // Leaving mid-wait still commits what was stepped to.
  useEffect(
    () => () => {
      if (timer.current !== undefined) commit();
    },
    [],
  );
  return (
    <input
      ref={inputRef}
      className={`${props.className ?? "param-value"}${stepped ? " pending" : ""}`}
      value={shown}
      readOnly={props.readOnly}
      title={props.readOnly ? t`Read-only` : props.title}
      aria-label={props.ariaLabel}
      onFocus={(e) => {
        setText(fmt(props.value, props.integer));
        e.target.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          window.clearTimeout(timer.current);
          setStepped(false);
          setText(null);
          (e.target as HTMLInputElement).blur();
        }
        if (props.step && !props.readOnly && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
          e.preventDefault();
          step(e.key === "ArrowUp" ? 1 : -1);
        }
      }}
    />
  );
}

function OptionsCell({ p, meta, value }: { p: Param; meta: ParamMeta | undefined; value: number }) {
  if (meta?.values.length) {
    const known = meta.values.some(([v]) => v === value);
    return (
      <select
        value={String(value)}
        disabled={meta.readOnly}
        onChange={(e) => setPending(p.name, Number(e.target.value))}
        title={meta.values.find(([v]) => v === value)?.[1]}
      >
        {!known && <option value={String(value)}>{notListedText(value)}</option>}
        {meta.values.map(([v, label]) => (
          <option key={v} value={String(v)}>
            {fmt(v)}: {label}
          </option>
        ))}
      </select>
    );
  }
  if (meta?.bitmask.length) {
    const bits = bitsOf(value);
    const on = meta.bitmask.filter(([b]) => (bits & (1 << b)) !== 0).map(([, l]) => l);
    return (
      <span className="bitmask-summary" title={on.join(", ") || t({ message: "none", context: "no bits set" })}>
        {on.length ? on.join(", ") : t({ message: "none", context: "no bits set" })}{" "}
        <span className="muted">
          <Trans>(edit below)</Trans>
        </span>
      </span>
    );
  }
  if (meta?.range) return <span className="muted">{rangeText(meta.range, meta.increment)}</span>;
  return null;
}

function outsideText([lo, hi]: [number, number]): string {
  const min = lo;
  const max = hi;
  return t`Outside ${min} … ${max}`;
}

function notListedText(v: number): string {
  const value = fmt(v);
  return t`${value} (not a listed option)`;
}

function rangeText(range: [number, number], increment: number | null | undefined): string {
  const min = fmt(range[0]);
  const max = fmt(range[1]);
  if (!increment) return `${min} … ${max}`;
  const step = fmt(increment);
  return t`${min} … ${max}, step ${step}`;
}

/** Why a parameter has no description: the parameter dictionary shown (`docs`) doesn't have it. */
export const undocumentedText = (docs: string) =>
  t`Not in the ${docs} parameter dictionary: the parameter may come from a newer or older firmware, a board-specific driver, or a Lua script.`;

export function ParamDetail(props: { param: Param | undefined; meta: ParamMeta | undefined; pending: number | undefined; docs?: string }) {
  const { param, meta, pending } = props;
  if (!param)
    return (
      <div className="param-detail muted">
        <Trans>Select a parameter to see its description and options.</Trans>
      </div>
    );
  const value = pending ?? param.value;
  const integer = isIntegerParam(param) || !!meta?.values.length || !!meta?.bitmask.length;
  const facts: string[] = [];
  const units = meta?.units;
  const min = meta?.range ? fmt(meta.range[0]) : "";
  const max = meta?.range ? fmt(meta.range[1]) : "";
  const increment = meta?.increment ? fmt(meta.increment) : "";
  const defaultValue = fmt(param.default, integer);
  const vehicleValue = fmt(param.value, integer);
  if (units) facts.push(t`Units: ${units}`);
  if (meta?.range) facts.push(t`Range: ${min} … ${max}`);
  if (meta?.increment) facts.push(t`Increment: ${increment}`);
  if (param.default !== null) facts.push(t`Default: ${defaultValue}`);
  if (meta?.user) facts.push(meta.user);
  if (meta?.rebootRequired) facts.push(t`Reboot required`);
  if (meta?.readOnly) facts.push(t`Read-only`);
  return (
    <div className="param-detail">
      <div className="detail-head">
        <span className="detail-name">{param.name}</span>
        {meta?.displayName && <span className="detail-display">{meta.displayName}</span>}
        <span className="grow" />
        <span className="muted">
          <Trans>Value</Trans>
        </span>
        <ValueInput value={value} integer={integer} readOnly={!!meta?.readOnly} onCommit={(v) => setPending(param.name, v)} />
        {pending !== undefined && (
          <button onClick={() => discardPending(param.name)} title={t`Back to the vehicle's value (${vehicleValue})`}>
            <Trans>Undo</Trans>
          </button>
        )}
      </div>
      {meta?.description ? (
        <p className="detail-desc">{meta.description}</p>
      ) : (
        <p className="muted">{props.docs ? undocumentedText(props.docs) : t`No description available.`}</p>
      )}
      <ParamWarning text={editedParamWarning(param.name, param.value, value)} />
      {facts.length > 0 && <div className="detail-facts">{facts.join(" · ")}</div>}
      {meta?.bitmask.length ? (
        <div className="bitmask-grid">
          {meta.bitmask.map(([b, label]) => {
            const on = (bitsOf(value) & (1 << b)) !== 0;
            return (
              <label key={b} title={bitTitle(b)}>
                <input type="checkbox" checked={on} disabled={meta.readOnly} onChange={() => setPending(param.name, (bitsOf(value) ^ (1 << b)) >>> 0)} />
                {label}
              </label>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

function bitTitle(bit: number): string {
  const value = 2 ** bit;
  return t`bit ${bit} (${value})`;
}

/** Differences between the shown values and a .param file, ticked ones taken as pending edits:
 *  the vehicle's (default) or, with `onTake`, another editor's (VEHICLE > DroneCAN). */
export function CompareDialog({
  rows,
  onClose,
  onTake,
  missing = t`not on vehicle`,
}: {
  rows: CompareRow[];
  onClose: () => void;
  onTake?: (taken: CompareRow[]) => void;
  /** Shown as the current value of a parameter the file has and the device lacks. */
  missing?: string;
}) {
  const [take, setTake] = useState<Set<string>>(() => new Set(rows.filter((r) => r.current !== null).map((r) => r.name)));
  const apply = () => {
    const taken = rows.filter((r) => take.has(r.name) && r.current !== null);
    if (onTake) onTake(taken);
    else for (const r of taken) setPending(r.name, r.file);
    onClose();
  };
  const toggle = (n: string) => {
    const next = new Set(take);
    if (next.has(n)) next.delete(n);
    else next.add(n);
    setTake(next);
  };
  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal compare-modal" onMouseDown={(e) => e.stopPropagation()}>
        <div className="modal-head">{plural(rows.length, { one: "Compare Params: # difference", other: "Compare Params: # differences" })}</div>
        <div className="compare-table">
          <div className="compare-row compare-head">
            <span />
            <span>
              <Trans>Name</Trans>
            </span>
            <span>
              <Trans context="current value">Current</Trans>
            </span>
            <span>
              <Trans context="value in the file">File</Trans>
            </span>
          </div>
          {rows.map((r) => (
            <label key={r.name} className={`compare-row ${r.current === null ? "missing" : ""}`}>
              <input type="checkbox" disabled={r.current === null} checked={take.has(r.name)} onChange={() => toggle(r.name)} />
              <span>{r.name}</span>
              <span>{r.current === null ? missing : fmt(r.current)}</span>
              <span>{fmt(r.file)}</span>
            </label>
          ))}
          {rows.length === 0 && (
            <div className="muted" style={{ padding: 12 }}>
              <Trans>The file matches the shown values.</Trans>
            </div>
          )}
        </div>
        <div className="modal-actions">
          <button onClick={() => setTake(new Set(rows.filter((r) => r.current !== null).map((r) => r.name)))}>
            <Trans context="select all">All</Trans>
          </button>
          <button onClick={() => setTake(new Set())}>
            <Trans context="select none">None</Trans>
          </button>
          <span className="grow" />
          <button onClick={onClose}>
            <Trans>Cancel</Trans>
          </button>
          <button className="primary" onClick={apply} disabled={!take.size}>
            {plural(take.size, { one: "Take # value from file", other: "Take # values from file" })}
          </button>
        </div>
      </div>
    </div>
  );
}
