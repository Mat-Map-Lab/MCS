// VEHICLE > Full Parameter Tree, after Mission Planner's: a prefix tree on the left, the
// parameters of the chosen group on the right (Name, Value, Default, Units, Options,
// Description, Fav), edits held as pending (highlighted) until "Write Params". Search, Modified /
// Non-default / Favorites filters, .param load/save, compare with a file, commit to flash.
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
  writePending,
} from "./paramStore";
import { type TreeNode, buildTree } from "./paramTree";
import { FAV_KEY, addToGroup, groupIndexOf, groupKey, removeFromGroup, renameGroup, useParamGroups } from "./paramGroups";
import { createPortal } from "react-dom";
import { useMenuDismiss } from "../panels/map/useMenuDismiss";

/**
 * Write the pending changes, asking first when it matters (warnings, armed vehicle), and report
 * what wasn't written / needs a reboot. Shared by the parameter tree and the Param Groups panel.
 */
export async function writeParamsInteractive(): Promise<void> {
  const s = paramStore.get();
  const vehicle = vehicleStore.get();
  const warnings = pendingWarnings();
  const n = s.pending.size;
  const armedNote = vehicle?.armed ? "\n\nThe vehicle is ARMED." : "";
  const text = warnings.length
    ? `Write ${n} parameter${n === 1 ? "" : "s"}?\n\n${warnings.join("\n")}${armedNote}`
    : vehicle?.armed
      ? `Write ${n} parameter${n === 1 ? "" : "s"}?${armedNote}`
      : "";
  if (text && !(await ask(text, { title: "Write Params", kind: "warning" }))) return;
  const r = await writePending();
  const lines: string[] = [];
  if (r.failed.length) lines.push(`Not written:\n${r.failed.join("\n")}`);
  if (r.rebootNeeded.length) lines.push(`Reboot the autopilot for these to take effect:\n${r.rebootNeeded.join(", ")}`);
  if (lines.length) await message(lines.join("\n\n"), { title: "Write Params", kind: r.failed.length ? "warning" : "info" });
  // Enabling a feature makes its parameters appear: read them, as Mission Planner does (asking
  // first while armed: reading every parameter over a weak link in flight can take minutes).
  if (r.enabledFeature) {
    const armedNow = vehicleStore.get()?.armed;
    if (
      !armedNow ||
      (await ask("New parameters appeared after enabling a feature. The vehicle is ARMED: re-read all parameters now?", {
        title: "Refresh Params",
        kind: "warning",
      }))
    ) {
      const s = paramStore.get();
      await refreshParams(s.sysid !== null && s.compid !== null ? { sysid: s.sysid, compid: s.compid } : undefined);
    }
  }
}

const FILTERS = [{ name: "Parameter file", extensions: ["param", "parm"] }];
const ROW_H = 28;
const FIRMWARES: { id: Firmware; label: string }[] = [
  { id: "ArduPlane", label: "Plane" },
  { id: "ArduCopter", label: "Copter" },
  { id: "ArduRover", label: "Rover" },
  { id: "ArduSub", label: "Sub" },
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
      await message(String(e), { title: "Parameters", kind: "error" });
    } finally {
      setRunning(false);
    }
  };

  const onRefresh = () =>
    run(async () => {
      if (vehicle?.armed && !(await ask("The vehicle is ARMED. Re-read all parameters anyway?", { title: "Refresh Params", kind: "warning" }))) return;
      await refreshParams();
    });

  const onWrite = () => run(writeParamsInteractive);

  const onLoad = () =>
    run(async () => {
      const path = await open({ filters: FILTERS, multiple: false, directory: false });
      if (typeof path !== "string") return;
      const r = await loadFile(path);
      if (r.unknown.length || r.changed || r.unchanged) {
        const parts = [`${r.changed} value${r.changed === 1 ? "" : "s"} differ and are ready to write (highlighted).`];
        if (r.unknown.length) parts.push(`Not on this vehicle (${r.unknown.length}): ${r.unknown.slice(0, 20).join(", ")}${r.unknown.length > 20 ? " …" : ""}`);
        if (s.sysid !== null) await message(parts.join("\n\n"), { title: "Load from file", kind: "info" });
      }
    });

  const onSave = () =>
    run(async () => {
      const path = await save({ filters: FILTERS, defaultPath: "params.param" });
      if (path) await saveFile(path);
    });

  const onCompare = () =>
    run(async () => {
      const path = await open({ filters: FILTERS, multiple: false, directory: false });
      if (typeof path === "string") setCompare(await compareWithFile(path));
    });

  const onCommit = () =>
    run(async () => {
      await commitToFlash();
      await message("Parameters committed to the autopilot's permanent storage.", { title: "Commit Params", kind: "info" });
    });

  return (
    <div className="param-page">
      <div className="param-toolbar">
        <button
          className="danger"
          onClick={onRefresh}
          disabled={!canRead || busy || !!s.loading}
          title={pickedName ? `Read all parameters from ${pickedName} (picked in the vehicle list, top right)` : "Read all parameters from the vehicle"}
        >
          ⟳ Refresh Params
        </button>
        <button className="primary" onClick={onWrite} disabled={!connected || !s.pending.size || busy} title="Write the highlighted changes to the vehicle">
          {/* Room for a 4-digit count, so the button doesn't change width as edits come and go. */}
          <span className="size-stack">
            <span>⇪ Write Params{s.pending.size ? ` (${s.pending.size})` : ""}</span>
            <span className="size-hidden" aria-hidden>
              ⇪ Write Params (8888)
            </span>
          </span>
        </button>
        <button onClick={() => discardPending()} disabled={!s.pending.size || busy} title="Forget all unwritten changes">
          Discard
        </button>
        <span className="sep" />
        <button onClick={onLoad} disabled={busy} title="Load a .param file (its values become changes to write)">
          Load from file
        </button>
        <button onClick={onSave} disabled={busy || !s.params.length} title="Save the shown values to a .param file">
          Save to file
        </button>
        <button onClick={onCompare} disabled={busy || !s.params.length} title="Compare with a .param file and pick values to take">
          Compare Params
        </button>
        <button onClick={onCommit} disabled={!connected || busy} title="Save to the autopilot's permanent storage (ArduPilot already does this on every write)">
          Commit Params
        </button>
        <span className="sep" />
        <input className="param-search" placeholder="Search name or description…" value={search} onChange={(e) => setSearch(e.target.value)} />
        <label title="Only parameters with unwritten changes">
          <input type="checkbox" checked={onlyModified} onChange={(e) => setOnlyModified(e.target.checked)} /> Modified
        </label>
        <label title={s.hasDefaults ? "Only parameters that differ from the firmware default" : "Defaults are only known when read over MAVFTP (ArduPilot)"}>
          <input type="checkbox" disabled={!s.hasDefaults} checked={onlyNonDefault} onChange={(e) => setOnlyNonDefault(e.target.checked)} /> Non-default
        </label>
        <label title="Only favorites (★)">
          <input type="checkbox" checked={onlyFavs} onChange={(e) => setOnlyFavs(e.target.checked)} /> ★
        </label>
      </div>

      <div className="param-status">
        {s.loading ? (
          <span className="param-progress">
            Reading parameters… {s.loading.total ? `${Math.round((100 * s.loading.done) / s.loading.total)}%` : ""}
            <span className="bar">
              <span style={{ width: `${s.loading.total ? (100 * s.loading.done) / s.loading.total : 5}%` }} />
            </span>
          </span>
        ) : s.writing ? (
          <span className="param-progress">
            Writing {s.writing.done} / {s.writing.total}
            <span className="bar">
              <span style={{ width: `${(100 * s.writing.done) / Math.max(1, s.writing.total)}%` }} />
            </span>
          </span>
        ) : s.params.length ? (
          <span>
            {s.params.length} parameters · {s.component ? `${s.component} via ${s.source}` : s.sysid !== null ? `vehicle ${s.sysid} via ${s.source}` : s.source}
            {s.sysid !== null && !connected && (
              <span className="bad-text"> · {onThisLink(s) ? "not connected" : "read on an earlier connection: Refresh Params"} (values may be stale)</span>
            )}
          </span>
        ) : s.waitingForDisarm !== null ? null : (
          <span className="muted">
            {canRead ? "No parameters read yet: Refresh Params." : "Connect a vehicle to read its parameters, or Load from file to view one offline."}
          </span>
        )}
        {s.waitingForDisarm !== null && !s.loading && (
          <span className="warn-text">
            {s.params.length ? " · " : ""}Vehicle {s.waitingForDisarm} is armed: its parameters will be read when it disarms (Refresh Params reads them now)
          </span>
        )}
        {s.error && <span className="bad-text"> · {s.error}</span>}
        {!s.loading && picked && s.params.length > 0 && !(s.sysid === picked.sysid && s.compid === picked.compid) && (
          <span className="warn-text"> · {pickedName ?? `Vehicle ${picked.sysid}`} is picked: Refresh Params reads its parameters</span>
        )}
        <span className="grow" />
        <span className={docs.warn ? "warn-text" : "muted"} title={docs.title}>
          Parameter dictionary: {s.component ? "none for this component" : meta ? docs.text : s.firmware === "Px4" ? "not available for PX4" : docs.text}
        </span>
        {s.sysid === null && s.params.length > 0 && (
          <select
            value={meta?.firmware ?? ""}
            onChange={(e) => loadMeta(e.target.value as Firmware)}
            title="Vehicle type for the parameter dictionary of this file"
          >
            <option value="" disabled>
              Vehicle type…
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
            <div className={`tree-row ${group === FAV_KEY ? "active" : ""}`} onClick={() => setGroup(FAV_KEY)} title="Your favorite parameters (★)">
              <span className="tree-toggle">★</span>
              <span className="tree-label">Favorites</span>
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
  const drag = useRef<{ x: number; w: number } | null>(null);
  return (
    <div
      className="param-tree-resizer"
      title="Drag to resize · double-click to fit the names"
      onPointerDown={(e) => {
        e.preventDefault();
        e.currentTarget.setPointerCapture(e.pointerId);
        drag.current = { x: e.clientX, w: props.current() };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (d) props.onResize(d.w + e.clientX - d.x);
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
      title="Your parameter group (right-click a parameter to add it). Double-click to rename."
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
        <span className="tree-label">{props.name}</span>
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
      <div className={`tree-row ${active ? "active" : ""}`} style={{ paddingLeft: 6 + depth * 14 }} onClick={() => onPick(node.prefix)}>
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
  useMenuDismiss(menu !== null, () => setMenu(null), scrollRef);
  const openMenu = (name: string, e: React.MouseEvent) => {
    e.preventDefault();
    props.onSelect(name);
    const doc = e.currentTarget.ownerDocument;
    const win = doc.defaultView ?? window;
    setMenu({ x: Math.min(e.clientX, win.innerWidth - 240), y: Math.min(e.clientY, win.innerHeight - 200), name, doc });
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
        <span>Name</span>
        <span>Value</span>
        <span className="col-default">Default</span>
        <span>Units</span>
        <span>Options</span>
        <span>Description</span>
        <span title="Favorite">★</span>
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
        {rows.length === 0 && <div className="param-empty muted">{props.empty ?? "No parameters match."}</div>}
      </div>
      {menu &&
        createPortal(
          <ParamMenu
            x={menu.x}
            y={menu.y}
            name={menu.name}
            fav={props.favs.has(menu.name)}
            onToggleFav={() => props.onToggleFav(menu.name)}
            close={() => setMenu(null)}
          />,
          menu.doc.body,
        )}
    </div>
  );
}

/** Right-click menu of a parameter: favorite, and add to / remove from each user group. */
function ParamMenu(props: { x: number; y: number; name: string; fav: boolean; onToggleFav: () => void; close: () => void }) {
  const groups = useParamGroups();
  const act = (fn: () => void) => () => {
    fn();
    props.close();
  };
  return (
    <div className="context-menu param-menu" style={{ left: props.x, top: props.y }}>
      <div className="menu-coords">{props.name}</div>
      <button onClick={act(props.onToggleFav)}>{props.fav ? "★ Remove from favorites" : "☆ Add to favorites"}</button>
      <hr />
      {groups.length === 0 && <div className="menu-coords">No groups (Param Groups → ＋ New group)</div>}
      {groups.map((g, i) =>
        g.params.includes(props.name) ? (
          <button key={i} onClick={act(() => removeFromGroup(i, props.name))} title={`Take ${props.name} out of ${g.name}`}>
            ✓ In {g.name}: remove
          </button>
        ) : (
          <button key={i} onClick={act(() => addToGroup(i, props.name))}>
            Add to {g.name}
          </button>
        ),
      )}
      <hr />
      <button onClick={act(() => void navigator.clipboard?.writeText(props.name))}>Copy name</button>
    </div>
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
  const value = pending ?? p.value;
  const integer = isIntegerParam(p) || !!meta?.values.length || !!meta?.bitmask.length;
  const outOfRange = !!meta?.range && (value < meta.range[0] || value > meta.range[1]);
  const nonDefault = p.default !== null && Math.abs(p.value - p.default) > 1e-6;
  const cls = ["param-row", props.selected ? "selected" : "", pending !== undefined ? "pending" : "", outOfRange ? "out-of-range" : ""].join(" ");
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
          title={outOfRange ? `Outside ${meta!.range![0]} … ${meta!.range![1]}` : undefined}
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
          Not in the {props.undocumented} dictionary
        </span>
      ) : (
        <span className="col-desc" title={meta?.description}>
          {meta?.displayName ? `${meta.displayName}: ` : ""}
          {meta?.description}
        </span>
      )}
      <span>
        <button className={`fav ${props.fav ? "on" : ""}`} onClick={props.onToggleFav} title={props.fav ? "Remove from favorites" : "Add to favorites"}>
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
      title={props.readOnly ? "Read-only" : props.title}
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
        {!known && <option value={String(value)}>{fmt(value)} (not a listed option)</option>}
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
      <span className="bitmask-summary" title={on.join(", ") || "none"}>
        {on.length ? on.join(", ") : "none"} <span className="muted">(edit below)</span>
      </span>
    );
  }
  if (meta?.range)
    return (
      <span className="muted">
        {fmt(meta.range[0])} … {fmt(meta.range[1])}
        {meta.increment ? `, step ${fmt(meta.increment)}` : ""}
      </span>
    );
  return null;
}

/** Why a parameter has no description: the parameter dictionary shown (`docs`) doesn't have it. */
export const undocumentedText = (docs: string) =>
  `Not in the ${docs} parameter dictionary: the parameter may come from a newer or older firmware, a board-specific driver, or a Lua script.`;

export function ParamDetail(props: { param: Param | undefined; meta: ParamMeta | undefined; pending: number | undefined; docs?: string }) {
  const { param, meta, pending } = props;
  if (!param) return <div className="param-detail muted">Select a parameter to see its description and options.</div>;
  const value = pending ?? param.value;
  const integer = isIntegerParam(param) || !!meta?.values.length || !!meta?.bitmask.length;
  const facts: string[] = [];
  if (meta?.units) facts.push(`Units: ${meta.units}`);
  if (meta?.range) facts.push(`Range: ${fmt(meta.range[0])} … ${fmt(meta.range[1])}`);
  if (meta?.increment) facts.push(`Increment: ${fmt(meta.increment)}`);
  if (param.default !== null) facts.push(`Default: ${fmt(param.default, integer)}`);
  if (meta?.user) facts.push(meta.user);
  if (meta?.rebootRequired) facts.push("Reboot required");
  if (meta?.readOnly) facts.push("Read-only");
  return (
    <div className="param-detail">
      <div className="detail-head">
        <span className="detail-name">{param.name}</span>
        {meta?.displayName && <span className="detail-display">{meta.displayName}</span>}
        <span className="grow" />
        <span className="muted">Value</span>
        <ValueInput value={value} integer={integer} readOnly={!!meta?.readOnly} onCommit={(v) => setPending(param.name, v)} />
        {pending !== undefined && (
          <button onClick={() => discardPending(param.name)} title={`Back to the vehicle's value (${fmt(param.value, integer)})`}>
            Undo
          </button>
        )}
      </div>
      {meta?.description ? (
        <p className="detail-desc">{meta.description}</p>
      ) : (
        <p className="muted">{props.docs ? undocumentedText(props.docs) : "No description available."}</p>
      )}
      {facts.length > 0 && <div className="detail-facts">{facts.join(" · ")}</div>}
      {meta?.bitmask.length ? (
        <div className="bitmask-grid">
          {meta.bitmask.map(([b, label]) => {
            const on = (bitsOf(value) & (1 << b)) !== 0;
            return (
              <label key={b} title={`bit ${b} (${2 ** b})`}>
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

/** Differences between the shown values and a .param file, ticked ones taken as pending edits:
 *  the vehicle's (default) or, with `onTake`, another editor's (VEHICLE > DroneCAN). */
export function CompareDialog({
  rows,
  onClose,
  onTake,
  missing = "not on vehicle",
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
    const t = new Set(take);
    if (t.has(n)) t.delete(n);
    else t.add(n);
    setTake(t);
  };
  return (
    <div className="modal-backdrop" onMouseDown={onClose}>
      <div className="modal compare-modal" onMouseDown={(e) => e.stopPropagation()}>
        <div className="modal-head">
          Compare Params: {rows.length} difference{rows.length === 1 ? "" : "s"}
        </div>
        <div className="compare-table">
          <div className="compare-row compare-head">
            <span />
            <span>Name</span>
            <span>Current</span>
            <span>File</span>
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
              The file matches the shown values.
            </div>
          )}
        </div>
        <div className="modal-actions">
          <button onClick={() => setTake(new Set(rows.filter((r) => r.current !== null).map((r) => r.name)))}>All</button>
          <button onClick={() => setTake(new Set())}>None</button>
          <span className="grow" />
          <button onClick={onClose}>Cancel</button>
          <button className="primary" onClick={apply} disabled={!take.size}>
            Take {take.size} value{take.size === 1 ? "" : "s"} from file
          </button>
        </div>
      </div>
    </div>
  );
}
