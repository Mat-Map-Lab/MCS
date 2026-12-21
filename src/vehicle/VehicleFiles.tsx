// VEHICLE > MAVFTP: browse the vehicle's files over MAVLink FTP (after Mission Planner's MAVFtp
// page): folders and files of the component picked in the connection bar. Download files or
// whole folders, upload files, view as text, new folder, rename, delete, CRC32, from the toolbar
// or a right-click menu; Ctrl / Shift click selects several. Transfers show in the status line
// (speed, time left) and can be cancelled; while the vehicle is armed a transfer asks first (it
// shares the radio link).
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { useStore, useThrottledStore } from "../core/store";
import { componentLabel, linkStore, selectedComponentStore, selectedSysidStore, snapshotStore } from "../core/telemetry";
import type { FtpEntry } from "../core/types";
import { useMenuDismiss } from "../panels/map/useMenuDismiss";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import "./vehicleFiles.css";
import {
  type BatchResult,
  PLACES,
  type Place,
  type SortKey,
  baseName,
  cancelTransfer,
  crc,
  createFolder,
  crumbs,
  currentTarget,
  download,
  downloadMany,
  filesStore,
  formatSize,
  here,
  joinPath,
  nameProblem,
  onLink,
  openFolder,
  parentPath,
  refresh,
  removeMany,
  rename,
  sameTarget,
  sortEntries,
  startFiles,
  stillHere,
  transferRate,
  uploadMany,
  viewText,
} from "./ftpStore";

/** Largest file View opens (Rust refuses bigger ones too: ftp_read_text). */
const VIEW_MAX = 256 * 1024;

/** An inline name editor: a new folder (at the top of the list) or a rename (in its row). */
type Editing = { kind: "mkdir"; name: string } | { kind: "rename"; from: string; name: string };

/** "3 files, 2 folders" */
function countText(entries: FtpEntry[]): string {
  const files = entries.filter((e) => e.kind === "file").length;
  const dirs = entries.length - files;
  const parts = [files && `${files} file${files === 1 ? "" : "s"}`, dirs && `${dirs} folder${dirs === 1 ? "" : "s"}`].filter(Boolean);
  return parts.join(", ") || "nothing";
}

const NO_ENTRIES: FtpEntry[] = [];

export function VehicleFiles() {
  const s = useStore(filesStore);
  const snap = useThrottledStore(snapshotStore, 500);
  // Follow the connection bar's pick (and the shown vehicle when nothing is picked).
  const picked = useStore(selectedComponentStore);
  const shown = useStore(selectedSysidStore);
  /** Selected names. */
  const [selected, setSelected] = useState<string[]>([]);
  /** Where a Shift-click range starts (and the arrow keys move from). */
  const anchor = useRef<string | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [viewing, setViewing] = useState<{ path: string; text: string } | null>(null);
  const [typedPath, setTypedPath] = useState(s.path);
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<{ key: SortKey; desc: boolean }>({ key: "name", desc: false });
  const [menu, setMenu] = useState<{ x: number; y: number; doc: Document; onRow: boolean } | null>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  useMenuDismiss(!!menu, () => setMenu(null), pageRef);
  // The status line's speed / time left moves on its own while a transfer runs.
  const [now, setNow] = useState(() => performance.now());
  const running = s.transfer !== null;
  useEffect(() => {
    if (!running) return;
    const id = setInterval(() => setNow(performance.now()), 500);
    return () => clearInterval(id);
  }, [running]);

  const target = currentTarget();
  const connected = onLink(target);
  const vehicle = snap.vehicles.find((v) => v.sysid === target?.sysid);
  const armed = !!vehicle?.armed;
  const comp = target && snap.components.find((c) => c.sysid === target.sysid && c.compid === target.compid);
  const targetName = comp ? componentLabel(comp) : target ? `Vehicle ${target.sysid}` : "";
  const busy = running;
  const noVehicle = !connected;
  const folderOk = !noVehicle && !s.listing && !s.error;

  useEffect(startFiles, []);
  // A new target or link (or the first visit with a vehicle): show its root, or the folder last
  // shown when it is the same one on the same link.
  const link = useStore(linkStore).link;
  const targetKey = target ? `${target.sysid}-${target.compid}` : "";
  const shownKey = s.target ? `${s.target.sysid}-${s.target.compid}` : "";
  useEffect(() => {
    if (!target || !connected) return;
    if (targetKey !== shownKey || link !== s.link) void openFolder("/", target);
    else if (!s.entries.length && !s.listing && !s.error) void refresh();
  }, [targetKey, connected, picked, shown, link]);
  // Files listed on another link are never shown (or acted on) as this one's.
  const entries = s.link === link ? s.entries : NO_ENTRIES;
  useEffect(() => setTypedPath(s.path), [s.path]);
  useEffect(() => {
    setSelected([]);
    setEditing(null);
    setFilter("");
    anchor.current = null;
  }, [s.path, shownKey]);

  const rows = useMemo(() => {
    const q = filter.trim().toLowerCase();
    return sortEntries(q ? entries.filter((e) => e.name.toLowerCase().includes(q)) : entries, sort.key, sort.desc);
  }, [entries, filter, sort]);
  // The selection as shown (names gone after a refresh, delete or filter drop out).
  const sel = rows.filter((e) => selected.includes(e.name));
  const one = sel.length === 1 ? sel[0] : null;
  const oneFile = one?.kind === "file" ? one : null;
  // A Delete half confirmed starts over when what it would delete changes.
  const deleteKey = JSON.stringify([shownKey, s.path, sel.map((e) => e.name)]);
  const go = (path: string) => void openFolder(path);
  const up = parentPath(s.path);

  /** Run a vehicle file action, reporting a failure as a toast (from the clicked window). */
  const run = async (what: string, f: () => Promise<unknown>, doc?: Document) => {
    try {
      await f();
    } catch (e) {
      const text = String(e);
      if (text === "cancelled") toast(`${what}: cancelled`, { severity: "info", doc });
      else toast(`${what}: ${text}`, { doc });
    }
  };
  /** Just before a transfer starts (after any file dialog): the folder shown must still be
   *  `p`, and while its vehicle is armed (now, not when the dialog opened) the user is asked
   *  first: transfers share the radio link. */
  const readyFor = async (p: Place, what: string) => {
    const changed = () => {
      const now = filesStore.get();
      return (
        !sameTarget(p.target, currentTarget()) ||
        !sameTarget(p.target, now.target) ||
        p.path !== now.path ||
        p.link !== now.link ||
        p.link !== linkStore.get().link
      );
    };
    if (changed()) throw new Error("The folder or vehicle shown changed: nothing was done");
    const armedNow = snapshotStore.get().vehicles.some((v) => v.sysid === p.target.sysid && v.armed);
    if (armedNow && !(await ask(`The vehicle is ARMED. ${what} anyway? It shares the telemetry link while it runs.`, { title: "MAVFTP", kind: "warning" })))
      return false;
    if (changed()) throw new Error("The folder or vehicle shown changed: nothing was done");
    return true;
  };
  /** What a batch did, as one toast. */
  const report = (verb: string, r: BatchResult, doc: Document) => {
    const skipped = r.skipped ? `; ${r.skipped} already there, kept` : "";
    const done = `${verb} ${r.files} file${r.files === 1 ? "" : "s"} (${formatSize(r.bytes)})${skipped}`;
    if (r.failed.length) toast(`${done}; ${r.failed.length} failed:\n${r.failed.join("\n")}`, { severity: "warn", doc });
    else toast(done, { severity: "info", doc });
  };

  const onDownload = (items: FtpEntry[], doc: Document) =>
    run(
      items.length === 1 ? `Download ${items[0].name}` : "Download",
      async () => {
        const p = here();
        if (items.length === 1 && items[0].kind === "file") {
          const e = items[0];
          const dest = await save({ defaultPath: e.name });
          if (!dest || !(await readyFor(p, `Download ${e.name}`))) return;
          const n = await download(p, e.name, dest);
          toast(`Downloaded ${e.name} (${formatSize(n)})`, { severity: "info", doc });
          return;
        }
        const dir = await open({ directory: true, multiple: false, title: `Download ${countText(items)} into…` });
        if (typeof dir !== "string" || !(await readyFor(p, `Download ${countText(items)}`))) return;
        report("Downloaded", await downloadMany(p, items, dir), doc);
      },
      doc,
    );
  const onView = (e: FtpEntry, doc: Document) =>
    run(
      `View ${e.name}`,
      async () => {
        const p = here();
        if (!(await readyFor(p, `Read ${e.name}`))) return;
        setViewing({ path: joinPath(p.path, e.name), text: await viewText(p, e.name) });
      },
      doc,
    );
  const onUpload = (doc: Document) =>
    run(
      "Upload",
      async () => {
        const p = here();
        const chosen = await open({ multiple: true, directory: false, title: `Upload into ${p.path}` });
        const sources = typeof chosen === "string" ? [chosen] : (chosen ?? []);
        if (!sources.length) return;
        if (!stillHere(p)) throw new Error("The folder or vehicle shown changed: nothing was done");
        const replaced = sources.map(baseName).filter((n) => filesStore.get().entries.some((x) => x.name === n));
        if (replaced.length && !(await ask(`Replace ${replaced.join(", ")} in ${p.path} on the vehicle?`, { title: "MAVFTP", kind: "warning" }))) return;
        if (!(await readyFor(p, `Upload ${sources.length === 1 ? baseName(sources[0]) : `${sources.length} files`}`))) return;
        const r = await uploadMany(p, sources);
        setSelected(sources.map(baseName));
        if (sources.length === 1 && !r.failed.length) toast(`Uploaded ${baseName(sources[0])} (checked)`, { severity: "info", doc });
        else report("Uploaded", r, doc);
      },
      doc,
    );
  const onCrc = (e: FtpEntry, doc: Document) =>
    run(
      `CRC32 of ${e.name}`,
      async () => {
        const v = await crc(here(), e.name);
        toast(v === null ? "The vehicle can't compute a CRC32" : `CRC32 of ${e.name}: ${v.toString(16).toUpperCase().padStart(8, "0")}`, {
          severity: "info",
          doc,
          ms: 10_000,
        });
      },
      doc,
    );
  const onDelete = (items: FtpEntry[], doc: Document) =>
    run(
      "Delete",
      async () => {
        const failed = await removeMany(here(), items);
        setSelected([]);
        if (failed.length) toast(`Not deleted:\n${failed.join("\n")}`, { doc });
      },
      doc,
    );
  const onCopyPath = (items: FtpEntry[], doc: Document) => {
    const text = items.length ? items.map((e) => joinPath(s.path, e.name)).join("\n") : s.path;
    void navigator.clipboard?.writeText(text);
    toast(`Copied ${items.length > 1 ? `${items.length} paths` : text}`, { severity: "info", doc });
  };
  const commitEdit = (doc: Document) => {
    if (!editing) return;
    const problem = nameProblem(editing.name);
    if (problem) return toast(problem, { severity: "warn", doc });
    const ed = editing;
    setEditing(null);
    if (ed.kind === "mkdir") void run(`New folder ${ed.name}`, async () => (await createFolder(here(), ed.name), setSelected([ed.name])), doc);
    else if (ed.name !== ed.from) void run(`Rename ${ed.from}`, async () => (await rename(here(), ed.from, ed.name), setSelected([ed.name])), doc);
  };
  const activate = (e: FtpEntry, doc: Document) => {
    if (e.kind === "dir") go(joinPath(s.path, e.name));
    else if (e.size > 0 && e.size <= VIEW_MAX) void onView(e, doc);
    else void onDownload([e], doc);
  };
  const startRename = () => one && setEditing({ kind: "rename", from: one.name, name: one.name });
  const startMkdir = () => setEditing({ kind: "mkdir", name: "" });

  /** Click, Ctrl-click (toggle), Shift-click (range from the last click). */
  const pick = (name: string, e: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) => {
    if (e.shiftKey && anchor.current) {
      const a = rows.findIndex((r) => r.name === anchor.current);
      const b = rows.findIndex((r) => r.name === name);
      if (a >= 0 && b >= 0) {
        const range = rows.slice(Math.min(a, b), Math.max(a, b) + 1).map((r) => r.name);
        setSelected(e.ctrlKey || e.metaKey ? [...new Set([...selected, ...range])] : range);
        return;
      }
    }
    anchor.current = name;
    if (e.ctrlKey || e.metaKey) setSelected(selected.includes(name) ? selected.filter((n) => n !== name) : [...selected, name]);
    else setSelected([name]);
  };
  const openMenu = (e: React.MouseEvent, name: string | null) => {
    e.preventDefault();
    e.stopPropagation();
    if (noVehicle || editing) return;
    // Right-clicking outside the selection selects just that one, as Explorer does.
    if (name !== null && !selected.includes(name)) {
      anchor.current = name;
      setSelected([name]);
    }
    if (name === null) setSelected([]);
    const doc = e.currentTarget.ownerDocument;
    const win = doc.defaultView ?? window;
    setMenu({ x: Math.min(e.clientX, win.innerWidth - 240), y: Math.min(e.clientY, win.innerHeight - 300), doc, onRow: name !== null });
  };
  const sortBy = (key: SortKey) => setSort((cur) => ({ key, desc: cur.key === key ? !cur.desc : false }));
  const arrow = (key: SortKey) => (sort.key === key ? (sort.desc ? " ▾" : " ▴") : "");
  const closeMenu = () => setMenu(null);

  const t = s.transfer;
  const pct = t?.total ? Math.min(100, Math.round((100 * t.done) / t.total)) : null;
  const rate = t ? transferRate(t, now) : null;
  const selBytes = sel.reduce((n, e) => n + e.size, 0);

  return (
    <div className="param-page ftp-page" ref={pageRef}>
      <div className="param-toolbar">
        <button onClick={() => up !== null && go(up)} disabled={noVehicle || up === null || busy} title="The folder above (Backspace)">
          ↑ Up
        </button>
        <button onClick={() => void refresh()} disabled={noVehicle || busy} title="Read this folder again (F5)">
          ⟳ Refresh
        </button>
        <form
          className="ftp-path"
          onSubmit={(e) => {
            e.preventDefault();
            go(typedPath.trim() || "/");
          }}
        >
          <input
            value={typedPath}
            onChange={(e) => setTypedPath(e.target.value)}
            disabled={noVehicle}
            spellCheck={false}
            title="A folder on the vehicle: type it and press Enter"
          />
        </form>
        <select
          value=""
          disabled={noVehicle || busy}
          onChange={(e) => e.target.value && go(e.target.value)}
          title="Folders an ArduPilot vehicle has (the SD card's are missing on a vehicle without one)"
        >
          <option value="">Go to…</option>
          {PLACES.map((p) => (
            <option key={p.path} value={p.path}>
              {p.label}
            </option>
          ))}
        </select>
        <input
          className="ftp-filter"
          placeholder="Filter names…"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          disabled={!folderOk}
          title="Show only names containing this"
        />
        <span className="sep" />
        <button
          onClick={(e) => void onUpload(e.currentTarget.ownerDocument)}
          disabled={!folderOk || busy}
          title="Copy files from this PC into this folder (each checked by the vehicle's CRC32)"
        >
          ⇧ Upload…
        </button>
        <button onClick={startMkdir} disabled={!folderOk || busy} title="Create a folder here">
          + New folder
        </button>
        <span className="sep" />
        <button
          onClick={(e) => void onDownload(sel, e.currentTarget.ownerDocument)}
          disabled={noVehicle || busy || !sel.length}
          title="Copy the selection to this PC (folders with everything in them)"
        >
          ⇩ Download…
        </button>
        <button
          onClick={(e) => oneFile && void onView(oneFile, e.currentTarget.ownerDocument)}
          disabled={noVehicle || busy || !oneFile || oneFile.size > VIEW_MAX}
          title={`Show the selected file as text (up to ${VIEW_MAX / 1024} KB)`}
        >
          View
        </button>
        <button onClick={startRename} disabled={noVehicle || busy || !one} title="Rename the selected file or folder (F2)">
          Rename
        </button>
        <button
          onClick={(e) => oneFile && void onCrc(oneFile, e.currentTarget.ownerDocument)}
          disabled={noVehicle || busy || !oneFile}
          title="The vehicle's CRC32 of the selected file (to compare with a copy)"
        >
          CRC32
        </button>
        <ConfirmButton
          key={deleteKey}
          confirmId="ftpDelete"
          armed={armed}
          label="Delete"
          confirmLabel={sel.length > 1 ? `Delete ${sel.length}?` : "Delete it?"}
          className="danger"
          disabled={noVehicle || busy || !sel.length}
          title="Delete the selection from the vehicle (folders only when empty)"
          onConfirm={() => void onDelete(sel, pageRef.current?.ownerDocument ?? document)}
        />
      </div>

      <div className="param-status">
        {t ? (
          <span className="param-progress">
            {t.batch?.count === 0
              ? `Listing ${t.path}…`
              : `${t.direction === "upload" ? "Uploading" : "Reading"} ${t.batch ? baseName(t.path) : t.path}${t.batch ? ` (${t.batch.index} of ${t.batch.count})` : ""}… ${formatSize(t.done)}${t.total ? ` of ${formatSize(t.total)}` : ""}`}
            <span className="bar">
              <span style={{ width: `${pct ?? 5}%` }} />
            </span>
            {rate && <span className="muted">{rate}</span>}
            <button className="ftp-cancel" onClick={() => void cancelTransfer()} title="Stop this transfer (and the rest of the batch)">
              Cancel
            </button>
          </span>
        ) : noVehicle ? (
          <span className="muted">Connect a vehicle to see its files.</span>
        ) : (
          <span className="ftp-crumbs">
            {targetName}:{" "}
            {crumbs(s.path).map(([label, path], i, all) => (
              <span key={path}>
                {i > 1 && <span className="muted">/</span>}
                {i < all.length - 1 ? <a onClick={() => go(path)}>{label}</a> : <b>{label}</b>}
              </span>
            ))}
            {s.listing ? (
              <span className="muted"> · reading…</span>
            ) : (
              !s.error && (
                <span className="muted">
                  {" "}
                  · {countText(entries)}
                  {filter && ` · ${rows.length} shown`}
                  {sel.length > 1 && ` · ${sel.length} selected${selBytes ? `, ${formatSize(selBytes)}` : ""}`}
                </span>
              )
            )}
          </span>
        )}
        {s.error && !t && <span className="bad-text"> · {s.error}</span>}
      </div>

      <div className="ftp-main">
        <div
          className="ftp-scroll"
          tabIndex={0}
          onContextMenu={(e) => openMenu(e, null)}
          onMouseDown={(e) => {
            if (e.button === 0 && !(e.target as HTMLElement).closest("tbody tr")) setSelected([]);
          }}
          onKeyDown={(e) => {
            if (editing) return;
            const doc = e.currentTarget.ownerDocument;
            const i = rows.findIndex((x) => x.name === anchor.current);
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              const next = rows[Math.max(0, Math.min(rows.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
              if (next) pick(next.name, { ctrlKey: false, metaKey: false, shiftKey: false });
            } else if (e.key === "a" && (e.ctrlKey || e.metaKey)) {
              e.preventDefault();
              setSelected(rows.map((r) => r.name));
            } else if (e.key === "Enter" && one && !busy) activate(one, doc);
            else if (e.key === "Backspace" && up !== null && !busy) go(up);
            else if (e.key === "F2" && one && !busy) startRename();
            else if (e.key === "F5" && !busy) {
              e.preventDefault();
              void refresh();
            } else if (e.key === "Escape") setSelected([]);
          }}
        >
          <table className="ftp-table">
            <thead>
              <tr>
                <th className="ftp-name sortable" onClick={() => sortBy("name")} title="Sort by name">
                  Name{arrow("name")}
                </th>
                <th className="ftp-size sortable" onClick={() => sortBy("size")} title="Sort by size">
                  Size{arrow("size")}
                </th>
              </tr>
            </thead>
            <tbody>
              {editing?.kind === "mkdir" && (
                <tr className="selected">
                  <td className="ftp-name">
                    <span className="ftp-icon">📁</span>
                    <NameInput
                      value={editing.name}
                      placeholder="Folder name"
                      onChange={(name) => setEditing({ ...editing, name })}
                      onDone={commitEdit}
                      onCancel={() => setEditing(null)}
                    />
                  </td>
                  <td />
                </tr>
              )}
              {up !== null && folderOk && !filter && (
                <tr className="ftp-up" onDoubleClick={() => !busy && go(up)} title="The folder above">
                  <td className="ftp-name">
                    <span className="ftp-icon">📁</span>..
                  </td>
                  <td />
                </tr>
              )}
              {rows.map((e) => (
                <tr
                  key={e.name}
                  className={selected.includes(e.name) ? "selected" : ""}
                  onMouseDown={(ev) => ev.button === 0 && pick(e.name, ev)}
                  onDoubleClick={(ev) => !busy && activate(e, ev.currentTarget.ownerDocument)}
                  onContextMenu={(ev) => openMenu(ev, e.name)}
                >
                  <td className="ftp-name">
                    <span className="ftp-icon">{e.kind === "dir" ? "📁" : "📄"}</span>
                    {editing?.kind === "rename" && editing.from === e.name ? (
                      <NameInput
                        value={editing.name}
                        onChange={(name) => setEditing({ ...editing, name })}
                        onDone={commitEdit}
                        onCancel={() => setEditing(null)}
                      />
                    ) : (
                      e.name
                    )}
                  </td>
                  <td className="ftp-size">
                    {e.kind === "dir" ? (
                      ""
                    ) : e.size ? (
                      formatSize(e.size)
                    ) : (
                      <span className="muted" title="The vehicle doesn't say (a virtual file)">
                        ?
                      </span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {folderOk && rows.length === 0 && editing?.kind !== "mkdir" && (
            <div className="param-empty muted">{filter ? "No names match the filter." : "Empty folder"}</div>
          )}
        </div>
        {viewing && (
          <div className="ftp-view">
            <div className="ftp-view-head">
              <b>{viewing.path}</b>
              <span className="grow" />
              <button onClick={() => void navigator.clipboard?.writeText(viewing.text)} title="Copy the text">
                Copy
              </button>
              <button onClick={() => setViewing(null)} title="Close the view">
                ✕
              </button>
            </div>
            <pre className="ftp-view-text">{viewing.text}</pre>
          </div>
        )}
      </div>

      {menu &&
        createPortal(
          <div className="context-menu ftp-menu" style={{ left: menu.x, top: menu.y }} onContextMenu={(e) => e.preventDefault()}>
            {menu.onRow && sel.length > 0 ? (
              <>
                <div className="menu-coords">{one ? one.name : `${sel.length} selected${selBytes ? `, ${formatSize(selBytes)}` : ""}`}</div>
                {one?.kind === "dir" && <MenuItem label="Open" onClick={() => go(joinPath(s.path, one.name))} close={closeMenu} />}
                {oneFile && (
                  <MenuItem
                    label="View as text"
                    disabled={busy || oneFile.size > VIEW_MAX}
                    title={oneFile.size > VIEW_MAX ? `Larger than ${VIEW_MAX / 1024} KB: download it` : undefined}
                    onClick={() => void onView(oneFile, menu.doc)}
                    close={closeMenu}
                  />
                )}
                <MenuItem
                  label={sel.some((e) => e.kind === "dir") ? "Download with folder contents…" : sel.length > 1 ? `Download ${sel.length} files…` : "Download…"}
                  disabled={busy}
                  onClick={() => void onDownload(sel, menu.doc)}
                  close={closeMenu}
                />
                <hr />
                <MenuItem label="Rename" disabled={busy || !one} onClick={startRename} close={closeMenu} />
                <MenuItem label={sel.length > 1 ? "Copy paths" : "Copy path"} onClick={() => onCopyPath(sel, menu.doc)} close={closeMenu} />
                {oneFile && <MenuItem label="CRC32" disabled={busy} onClick={() => void onCrc(oneFile, menu.doc)} close={closeMenu} />}
                <hr />
                <ConfirmButton
                  key={deleteKey}
                  confirmId="ftpDelete"
                  armed={armed}
                  keepSize={false}
                  label={sel.length > 1 ? `Delete ${sel.length} items` : "Delete"}
                  confirmLabel={sel.length > 1 ? `Delete ${sel.length} items? Click again` : "Delete it? Click again"}
                  className="danger-text"
                  disabled={busy}
                  title="Delete from the vehicle (folders only when empty)"
                  onConfirm={() => {
                    const items = sel;
                    closeMenu();
                    void onDelete(items, menu.doc);
                  }}
                />
              </>
            ) : (
              <>
                <div className="menu-coords">{s.path}</div>
                <MenuItem label="Upload files here…" disabled={busy || !folderOk} onClick={() => void onUpload(menu.doc)} close={closeMenu} />
                <MenuItem label="New folder" disabled={busy || !folderOk} onClick={startMkdir} close={closeMenu} />
                <hr />
                <MenuItem label="Select all" disabled={!rows.length} onClick={() => setSelected(rows.map((r) => r.name))} close={closeMenu} />
                <MenuItem label="Copy folder path" onClick={() => onCopyPath([], menu.doc)} close={closeMenu} />
                <MenuItem label="Refresh" disabled={busy} onClick={() => void refresh()} close={closeMenu} />
              </>
            )}
          </div>,
          menu.doc.body,
        )}
    </div>
  );
}

function MenuItem(props: { label: string; onClick: () => void; close: () => void; disabled?: boolean; title?: string }) {
  return (
    <button
      disabled={props.disabled}
      title={props.title}
      onClick={() => {
        props.close();
        props.onClick();
      }}
    >
      {props.label}
    </button>
  );
}

/** The name field of a new folder or a rename: Enter keeps it, Escape cancels. */
function NameInput(props: { value: string; placeholder?: string; onChange: (v: string) => void; onDone: (doc: Document) => void; onCancel: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const input = ref.current;
    if (!input) return;
    input.focus();
    // Select the name without its extension, as Explorer does.
    const dot = input.value.lastIndexOf(".");
    input.setSelectionRange(0, dot > 0 ? dot : input.value.length);
  }, []);
  return (
    <input
      ref={ref}
      className="ftp-name-input"
      value={props.value}
      spellCheck={false}
      placeholder={props.placeholder}
      onChange={(e) => props.onChange(e.target.value)}
      onMouseDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") props.onDone(e.currentTarget.ownerDocument);
        else if (e.key === "Escape") props.onCancel();
      }}
      onBlur={props.onCancel}
    />
  );
}
