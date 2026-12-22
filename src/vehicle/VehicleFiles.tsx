// VEHICLE > MAVFTP: browse the vehicle's files over MAVLink FTP (after Mission Planner's MAVFtp
// page): folders and files of the component picked in the connection bar. Download files or
// whole folders, upload files, view as text, new folder, rename, delete, CRC32, from the toolbar
// or a right-click menu; Ctrl / Shift click selects several. Transfers show in the status line
// (speed, time left) and can be cancelled; while the vehicle is armed a transfer asks first (it
// shares the radio link).
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useMemo, useRef, useState } from "react";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { useStore, useThrottledStore } from "../core/store";
import { componentLabel, linkStore, selectedComponentStore, selectedSysidStore, snapshotStore } from "../core/telemetry";
import type { FtpEntry } from "../core/types";
import { ContextMenu, MenuItem } from "../shell/ContextMenu";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import "./vehicleFiles.css";
import {
  type BatchResult,
  PLACES,
  type Place,
  type SortKey,
  type Transfer,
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
  const fileText = plural(files, { one: "# file", other: "# files" });
  const folderText = plural(dirs, { one: "# folder", other: "# folders" });
  if (files && dirs) return t`${fileText}, ${folderText}`;
  if (files) return fileText;
  if (dirs) return folderText;
  return t({ message: "nothing", context: "no files or folders" });
}

/** "Uploading params.parm (2 of 3)… 12 KB of 40 KB" */
function transferText(tr: Transfer): string {
  const path = tr.path;
  if (tr.batch?.count === 0) return t`Listing ${path}…`;
  const name = tr.batch ? baseName(tr.path) : tr.path;
  const index = tr.batch?.index ?? 0;
  const count = tr.batch?.count ?? 0;
  const done = formatSize(tr.done);
  const total = formatSize(tr.total);
  const upload = tr.direction === "upload";
  if (tr.batch) {
    if (tr.total)
      return upload ? t`Uploading ${name} (${index} of ${count})… ${done} of ${total}` : t`Reading ${name} (${index} of ${count})… ${done} of ${total}`;
    return upload ? t`Uploading ${name} (${index} of ${count})… ${done}` : t`Reading ${name} (${index} of ${count})… ${done}`;
  }
  if (tr.total) return upload ? t`Uploading ${name}… ${done} of ${total}` : t`Reading ${name}… ${done} of ${total}`;
  return upload ? t`Uploading ${name}… ${done}` : t`Reading ${name}… ${done}`;
}

/** "3 selected, 1.2 MB" */
function selectedText(count: number, bytes: number): string {
  const size = formatSize(bytes);
  return bytes ? t`${count} selected, ${size}` : t`${count} selected`;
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
  const targetSysid = target?.sysid ?? 0;
  const targetName = comp ? componentLabel(comp) : target ? t`Vehicle ${targetSysid}` : "";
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
      if (text === "cancelled") toast(t`${what}: cancelled`, { severity: "info", doc });
      else toast(t`${what}: ${text}`, { doc });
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
    if (changed()) throw new Error(t`The folder or vehicle shown changed: nothing was done`);
    const armedNow = snapshotStore.get().vehicles.some((v) => v.sysid === p.target.sysid && v.armed);
    if (armedNow && !(await ask(t`The vehicle is ARMED. ${what} anyway? It shares the telemetry link while it runs.`, { title: "MAVFTP", kind: "warning" })))
      return false;
    if (changed()) throw new Error(t`The folder or vehicle shown changed: nothing was done`);
    return true;
  };
  /** What a batch did, as one toast. */
  const report = (kind: "download" | "upload", r: BatchResult, doc: Document) => {
    const size = formatSize(r.bytes);
    const parts = [
      kind === "download"
        ? plural(r.files, { one: `Downloaded # file (${size})`, other: `Downloaded # files (${size})` })
        : plural(r.files, { one: `Uploaded # file (${size})`, other: `Uploaded # files (${size})` }),
    ];
    if (r.skipped) parts.push(plural(r.skipped, { one: "# already there, kept", other: "# already there, kept" }));
    const done = parts.join("; ");
    const failed = r.failed.join("\n");
    if (r.failed.length)
      toast(`${done}; ` + plural(r.failed.length, { one: `# failed:\n${failed}`, other: `# failed:\n${failed}` }), { severity: "warn", doc });
    else toast(done, { severity: "info", doc });
  };

  const onDownload = (items: FtpEntry[], doc: Document) => {
    const first = items[0]?.name ?? "";
    const what = countText(items);
    return run(
      items.length === 1 ? t`Download ${first}` : t({ message: "Download", context: "verb" }),
      async () => {
        const p = here();
        if (items.length === 1 && items[0].kind === "file") {
          const e = items[0];
          const name = e.name;
          const dest = await save({ defaultPath: e.name });
          if (!dest || !(await readyFor(p, t`Download ${name}`))) return;
          const size = formatSize(await download(p, e.name, dest));
          toast(t`Downloaded ${name} (${size})`, { severity: "info", doc });
          return;
        }
        const dir = await open({ directory: true, multiple: false, title: t`Download ${what} into…` });
        if (typeof dir !== "string" || !(await readyFor(p, t`Download ${what}`))) return;
        report("download", await downloadMany(p, items, dir), doc);
      },
      doc,
    );
  };
  const onView = (e: FtpEntry, doc: Document) => {
    const name = e.name;
    return run(
      t`View ${name}`,
      async () => {
        const p = here();
        if (!(await readyFor(p, t`Read ${name}`))) return;
        setViewing({ path: joinPath(p.path, e.name), text: await viewText(p, e.name) });
      },
      doc,
    );
  };
  const onUpload = (doc: Document) =>
    run(
      t({ message: "Upload", context: "verb" }),
      async () => {
        const p = here();
        const folder = p.path;
        const chosen = await open({ multiple: true, directory: false, title: t`Upload into ${folder}` });
        const sources = typeof chosen === "string" ? [chosen] : (chosen ?? []);
        if (!sources.length) return;
        if (!stillHere(p)) throw new Error(t`The folder or vehicle shown changed: nothing was done`);
        const replaced = sources.map(baseName).filter((n) => filesStore.get().entries.some((x) => x.name === n));
        const names = replaced.join(", ");
        if (replaced.length && !(await ask(t`Replace ${names} in ${folder} on the vehicle?`, { title: "MAVFTP", kind: "warning" }))) return;
        const name = baseName(sources[0]);
        const what = sources.length === 1 ? t`Upload ${name}` : plural(sources.length, { one: "Upload # file", other: "Upload # files" });
        if (!(await readyFor(p, what))) return;
        const r = await uploadMany(p, sources);
        setSelected(sources.map(baseName));
        if (sources.length === 1 && !r.failed.length) toast(t`Uploaded ${name} (checked)`, { severity: "info", doc });
        else report("upload", r, doc);
      },
      doc,
    );
  const onCrc = (e: FtpEntry, doc: Document) => {
    const name = e.name;
    return run(
      t`CRC32 of ${name}`,
      async () => {
        const v = await crc(here(), e.name);
        const value = v === null ? "" : v.toString(16).toUpperCase().padStart(8, "0");
        toast(v === null ? t`The vehicle can't compute a CRC32` : t`CRC32 of ${name}: ${value}`, {
          severity: "info",
          doc,
          ms: 10_000,
        });
      },
      doc,
    );
  };
  const onDelete = (items: FtpEntry[], doc: Document) =>
    run(
      t({ message: "Delete", context: "verb" }),
      async () => {
        const failed = await removeMany(here(), items);
        setSelected([]);
        const list = failed.join("\n");
        if (failed.length) toast(t`Not deleted:\n${list}`, { doc });
      },
      doc,
    );
  const onCopyPath = (items: FtpEntry[], doc: Document) => {
    const text = items.length ? items.map((e) => joinPath(s.path, e.name)).join("\n") : s.path;
    void navigator.clipboard?.writeText(text);
    toast(items.length > 1 ? plural(items.length, { one: "Copied # path", other: "Copied # paths" }) : t`Copied ${text}`, { severity: "info", doc });
  };
  const commitEdit = (doc: Document) => {
    if (!editing) return;
    const problem = nameProblem(editing.name);
    if (problem) return toast(problem, { severity: "warn", doc });
    const ed = editing;
    setEditing(null);
    const name = ed.name;
    if (ed.kind === "mkdir") void run(t`New folder ${name}`, async () => (await createFolder(here(), ed.name), setSelected([ed.name])), doc);
    else if (ed.name !== ed.from) {
      const from = ed.from;
      void run(t`Rename ${from}`, async () => (await rename(here(), ed.from, ed.name), setSelected([ed.name])), doc);
    }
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
    setMenu({ x: e.clientX, y: e.clientY, doc: e.currentTarget.ownerDocument, onRow: name !== null });
  };
  const sortBy = (key: SortKey) => setSort((cur) => ({ key, desc: cur.key === key ? !cur.desc : false }));
  const arrow = (key: SortKey) => (sort.key === key ? (sort.desc ? " ▾" : " ▴") : "");
  const closeMenu = () => setMenu(null);

  const tr = s.transfer;
  const pct = tr?.total ? Math.min(100, Math.round((100 * tr.done) / tr.total)) : null;
  const rate = tr ? transferRate(tr, now) : null;
  const selBytes = sel.reduce((n, e) => n + e.size, 0);
  const viewMaxKb = VIEW_MAX / 1024;
  const selCount = sel.length;
  const shownCount = rows.length;

  return (
    <div className="param-page ftp-page" ref={pageRef}>
      <div className="param-toolbar">
        <button onClick={() => up !== null && go(up)} disabled={noVehicle || up === null || busy} title={t`The folder above (Backspace)`}>
          <Trans context="parent folder">↑ Up</Trans>
        </button>
        <button onClick={() => void refresh()} disabled={noVehicle || busy} title={t`Read this folder again (F5)`}>
          <Trans>⟳ Refresh</Trans>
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
            title={t`A folder on the vehicle: type it and press Enter`}
          />
        </form>
        <select
          value=""
          disabled={noVehicle || busy}
          onChange={(e) => e.target.value && go(e.target.value)}
          title={t`Folders an ArduPilot vehicle has (the SD card's are missing on a vehicle without one)`}
        >
          <option value="">{t`Go to…`}</option>
          {PLACES.map((p) => (
            <option key={p.path} value={p.path}>
              {p.label}
            </option>
          ))}
        </select>
        <input
          className="ftp-filter"
          placeholder={t`Filter names…`}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          disabled={!folderOk}
          title={t`Show only names containing this`}
        />
        <span className="sep" />
        <button
          onClick={(e) => void onUpload(e.currentTarget.ownerDocument)}
          disabled={!folderOk || busy}
          title={t`Copy files from this PC into this folder (each checked by the vehicle's CRC32)`}
        >
          <Trans>⇧ Upload…</Trans>
        </button>
        <button onClick={startMkdir} disabled={!folderOk || busy} title={t`Create a folder here`}>
          <Trans>+ New folder</Trans>
        </button>
        <span className="sep" />
        <button
          onClick={(e) => void onDownload(sel, e.currentTarget.ownerDocument)}
          disabled={noVehicle || busy || !sel.length}
          title={t`Copy the selection to this PC (folders with everything in them)`}
        >
          <Trans>⇩ Download…</Trans>
        </button>
        <button
          onClick={(e) => oneFile && void onView(oneFile, e.currentTarget.ownerDocument)}
          disabled={noVehicle || busy || !oneFile || oneFile.size > VIEW_MAX}
          title={t`Show the selected file as text (up to ${viewMaxKb} KB)`}
        >
          <Trans context="view a file">View</Trans>
        </button>
        <button onClick={startRename} disabled={noVehicle || busy || !one} title={t`Rename the selected file or folder (F2)`}>
          <Trans>Rename</Trans>
        </button>
        <button
          onClick={(e) => oneFile && void onCrc(oneFile, e.currentTarget.ownerDocument)}
          disabled={noVehicle || busy || !oneFile}
          title={t`The vehicle's CRC32 of the selected file (to compare with a copy)`}
        >
          CRC32
        </button>
        <ConfirmButton
          key={deleteKey}
          confirmId="ftpDelete"
          armed={armed}
          label={t({ message: "Delete", context: "verb" })}
          confirmLabel={sel.length > 1 ? t`Delete ${selCount}?` : t`Delete it?`}
          className="danger"
          disabled={noVehicle || busy || !sel.length}
          title={t`Delete the selection from the vehicle (folders only when empty)`}
          onConfirm={() => void onDelete(sel, pageRef.current?.ownerDocument ?? document)}
        />
      </div>

      <div className="param-status">
        {tr ? (
          <span className="param-progress">
            {transferText(tr)}
            <span className="bar">
              <span style={{ width: `${pct ?? 5}%` }} />
            </span>
            {rate && <span className="muted">{rate}</span>}
            <button className="ftp-cancel" onClick={() => void cancelTransfer()} title={t`Stop this transfer (and the rest of the batch)`}>
              <Trans>Cancel</Trans>
            </button>
          </span>
        ) : noVehicle ? (
          <span className="muted">
            <Trans>Connect a vehicle to see its files.</Trans>
          </span>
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
              <span className="muted">
                {" · "}
                <Trans>reading…</Trans>
              </span>
            ) : (
              !s.error && (
                <span className="muted">
                  {" "}
                  · {countText(entries)}
                  {filter && " · " + t`${shownCount} shown`}
                  {sel.length > 1 && " · " + selectedText(selCount, selBytes)}
                </span>
              )
            )}
          </span>
        )}
        {s.error && !tr && <span className="bad-text"> · {s.error}</span>}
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
                <th className="ftp-name sortable" onClick={() => sortBy("name")} title={t`Sort by name`}>
                  <Trans>Name</Trans>
                  {arrow("name")}
                </th>
                <th className="ftp-size sortable" onClick={() => sortBy("size")} title={t`Sort by size`}>
                  <Trans>Size</Trans>
                  {arrow("size")}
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
                      placeholder={t`Folder name`}
                      onChange={(name) => setEditing({ ...editing, name })}
                      onDone={commitEdit}
                      onCancel={() => setEditing(null)}
                    />
                  </td>
                  <td />
                </tr>
              )}
              {up !== null && folderOk && !filter && (
                <tr className="ftp-up" onDoubleClick={() => !busy && go(up)} title={t`The folder above`}>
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
                      <span className="muted" title={t`The vehicle doesn't say (a virtual file)`}>
                        ?
                      </span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {folderOk && rows.length === 0 && editing?.kind !== "mkdir" && (
            <div className="param-empty muted">{filter ? t`No names match the filter.` : t`Empty folder`}</div>
          )}
        </div>
        {viewing && (
          <div className="ftp-view">
            <div className="ftp-view-head">
              <b>{viewing.path}</b>
              <span className="grow" />
              <button onClick={() => void navigator.clipboard?.writeText(viewing.text)} title={t`Copy the text`}>
                <Trans>Copy</Trans>
              </button>
              <button onClick={() => setViewing(null)} title={t`Close the view`}>
                ✕
              </button>
            </div>
            <pre className="ftp-view-text">{viewing.text}</pre>
          </div>
        )}
      </div>

      {menu && (
        <ContextMenu x={menu.x} y={menu.y} doc={menu.doc} container={pageRef.current} className="ftp-menu" onClose={() => setMenu(null)}>
          {menu.onRow && sel.length > 0 ? (
            <>
              <div className="menu-coords">{one ? one.name : selectedText(selCount, selBytes)}</div>
              {one?.kind === "dir" && <Item label={t`Open`} onClick={() => go(joinPath(s.path, one.name))} close={closeMenu} />}
              {oneFile && (
                <Item
                  label={t`View as text`}
                  disabled={busy || oneFile.size > VIEW_MAX}
                  title={oneFile.size > VIEW_MAX ? t`Larger than ${viewMaxKb} KB: download it` : undefined}
                  onClick={() => void onView(oneFile, menu.doc)}
                  close={closeMenu}
                />
              )}
              <Item
                label={
                  sel.some((e) => e.kind === "dir")
                    ? t`Download with folder contents…`
                    : sel.length > 1
                      ? plural(selCount, { one: "Download # file…", other: "Download # files…" })
                      : t`Download…`
                }
                disabled={busy}
                onClick={() => void onDownload(sel, menu.doc)}
                close={closeMenu}
              />
              <hr />
              <Item label={t`Rename`} disabled={busy || !one} onClick={startRename} close={closeMenu} />
              <Item label={sel.length > 1 ? t`Copy paths` : t`Copy path`} onClick={() => onCopyPath(sel, menu.doc)} close={closeMenu} />
              {oneFile && <Item label="CRC32" disabled={busy} onClick={() => void onCrc(oneFile, menu.doc)} close={closeMenu} />}
              <hr />
              <ConfirmButton
                role="menuitem"
                key={deleteKey}
                confirmId="ftpDelete"
                armed={armed}
                keepSize={false}
                label={sel.length > 1 ? plural(selCount, { one: "Delete # item", other: "Delete # items" }) : t({ message: "Delete", context: "verb" })}
                confirmLabel={
                  sel.length > 1 ? plural(selCount, { one: "Delete # item? Click again", other: "Delete # items? Click again" }) : t`Delete it? Click again`
                }
                className="danger-text"
                disabled={busy}
                title={t`Delete from the vehicle (folders only when empty)`}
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
              <Item label={t`Upload files here…`} disabled={busy || !folderOk} onClick={() => void onUpload(menu.doc)} close={closeMenu} />
              <Item label={t`New folder`} disabled={busy || !folderOk} onClick={startMkdir} close={closeMenu} />
              <hr />
              <Item label={t`Select all`} disabled={!rows.length} onClick={() => setSelected(rows.map((r) => r.name))} close={closeMenu} />
              <Item label={t`Copy folder path`} onClick={() => onCopyPath([], menu.doc)} close={closeMenu} />
              <Item label={t`Refresh`} disabled={busy} onClick={() => void refresh()} close={closeMenu} />
            </>
          )}
        </ContextMenu>
      )}
    </div>
  );
}

/** An entry that closes the menu, then runs. */
function Item(props: { label: string; onClick: () => void; close: () => void; disabled?: boolean; title?: string }) {
  return (
    <MenuItem
      disabled={props.disabled}
      title={props.title}
      onClick={() => {
        props.close();
        props.onClick();
      }}
    >
      {props.label}
    </MenuItem>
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
