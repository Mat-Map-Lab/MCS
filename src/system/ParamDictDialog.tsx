// SYSTEM > Online services > Parameter dictionaries, Export… / Import…: choose which dictionaries go into the
// file, or come in from it, per vehicle type and version (like the UI profile window). An import
// lists what is already on this PC (bringing it in would change nothing) without a tick.
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { DocsCatalog, DocsFile, Firmware } from "../core/types";
import "../layout/profiles.css";
import "./system.css";

export const DICT_NAMES: Partial<Record<Firmware, string>> = {
  get ArduPlane() {
    return t({ message: "Plane", context: "ArduPilot vehicle type" });
  },
  get ArduCopter() {
    return t({ message: "Copter and Heli", context: "ArduPilot vehicle types" });
  },
  get ArduRover() {
    return t({ message: "Rover and Boat", context: "ArduPilot vehicle types" });
  },
  get ArduSub() {
    return t({ message: "Sub", context: "ArduPilot vehicle type" });
  },
};
const ORDER = Object.keys(DICT_NAMES);

export const dictKey = (f: { firmware: string; version: string | null }) => `${f.firmware}|${f.version ?? ""}`;

interface Row {
  key: string;
  file: DocsFile;
  label: string;
  note: string;
  /** False: importing it would change nothing (this PC has it, or a newer latest). */
  usable: boolean;
}

/** "4.10.0" after "4.9.1": newest first. */
function compareVersions(a: string, b: string): number {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < 3; i++) if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pb[i] ?? 0) - (pa[i] ?? 0);
  return 0;
}

/** The rows per vehicle type, in the table's order: the latest first, then releases newest first. */
export function dictRows(kind: "export" | "import", files: DocsFile[], here: DocsCatalog[] | null): [Firmware, Row[]][] {
  const groups = new Map<Firmware, Row[]>();
  for (const file of files) {
    const pc = here?.find((c) => c.firmware === file.firmware);
    const date = file.date;
    let note = t`downloaded ${date}`;
    let usable = true;
    if (kind === "import") {
      if (file.version === null) {
        const mine = pc?.latestDate ?? null;
        usable = !mine || file.date > mine;
        note = !mine
          ? t`from ${date}; not on this PC`
          : usable
            ? t`from ${date}; newer than this PC's (${mine})`
            : t`from ${date}; this PC's is as new (${mine})`;
      } else {
        usable = !pc?.releases.some((r) => r.version === file.version && r.cached);
        note = usable ? t`not on this PC` : t`already on this PC`;
      }
    }
    const row = { key: dictKey(file), file, label: file.version ?? t`Latest (development)`, note, usable };
    groups.set(file.firmware, [...(groups.get(file.firmware) ?? []), row]);
  }
  const rank = (f: string) => (ORDER.includes(f) ? ORDER.indexOf(f) : ORDER.length);
  return [...groups.entries()]
    .sort(([a], [b]) => rank(a) - rank(b))
    .map(([fw, rows]) => [
      fw,
      rows.sort((a, b) => (a.file.version === null ? -1 : b.file.version === null ? 1 : compareVersions(a.file.version, b.file.version))),
    ]);
}

export function ParamDictDialog(props: {
  kind: "export" | "import";
  files: DocsFile[];
  /** This PC's dictionaries (import: what is already here). */
  here: DocsCatalog[] | null;
  /** Import: the file's name. */
  source?: string;
  onConfirm: (files: DocsFile[]) => Promise<void>;
  onClose: () => void;
}) {
  const groups = useMemo(() => dictRows(props.kind, props.files, props.here), [props.kind, props.files, props.here]);
  const usable = groups.flatMap(([, rows]) => rows.filter((r) => r.usable));
  const [chosen, setChosen] = useState(() => new Set(usable.map((r) => r.key)));
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !busy && props.onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, props.onClose]);

  const set = (keys: string[], on: boolean) => {
    const next = new Set(chosen);
    for (const k of keys) {
      if (on) next.add(k);
      else next.delete(k);
    }
    setChosen(next);
  };

  const go = async () => {
    setBusy(true);
    try {
      await props.onConfirm(usable.filter((r) => chosen.has(r.key)).map((r) => r.file));
    } finally {
      setBusy(false);
    }
  };

  const isImport = props.kind === "import";
  const source = props.source ?? t`file`;
  const title = isImport ? t`Import parameter dictionaries from ${source}` : t`Export parameter dictionaries`;
  const count = usable.filter((r) => chosen.has(r.key)).length;
  return createPortal(
    <div className="modal-backdrop" onMouseDown={() => !busy && props.onClose()}>
      <div className="modal profiles-dialog param-dict-dialog" role="dialog" aria-label={title} onMouseDown={(e) => e.stopPropagation()}>
        <div className="modal-head">{title}</div>
        <div className="profiles-dialog-body">
          <div className="profiles-dialog-tools">
            <span className="small muted">{isImport ? t`Add these to this PC:` : t`Put these in the file:`}</span>
            <button
              onClick={() =>
                set(
                  usable.map((r) => r.key),
                  true,
                )
              }
            >
              <Trans context="select all">All</Trans>
            </button>
            <button
              onClick={() =>
                set(
                  usable.map((r) => r.key),
                  false,
                )
              }
            >
              <Trans context="select none">None</Trans>
            </button>
          </div>
          {groups.map(([fw, rows]) => {
            const keys = rows.filter((r) => r.usable).map((r) => r.key);
            const on = keys.filter((k) => chosen.has(k)).length;
            return (
              <div key={fw} className="profiles-group">
                <label className="profiles-group-title param-dict-type">
                  <TypeBox
                    checked={keys.length > 0 && on === keys.length}
                    mixed={on > 0 && on < keys.length}
                    disabled={!keys.length}
                    onChange={(v) => set(keys, v)}
                  />
                  {DICT_NAMES[fw] ?? fw}
                </label>
                {rows.map((r) => (
                  <label key={r.key} className={`profiles-choice param-dict-choice ${r.usable ? "" : "disabled"}`}>
                    <input
                      type="checkbox"
                      aria-label={r.label}
                      checked={r.usable && chosen.has(r.key)}
                      disabled={!r.usable}
                      onChange={(e) => set([r.key], e.target.checked)}
                    />
                    <span>{r.label}</span>
                    <span className="muted small">{r.note}</span>
                  </label>
                ))}
              </div>
            );
          })}
          {groups.length === 0 && <div className="muted">{isImport ? t`That file has no dictionaries.` : t`There are no dictionaries on this PC.`}</div>}
          {isImport && (
            <div className="muted small">
              <Trans>Nothing on this PC is removed or replaced by an older copy.</Trans>
            </div>
          )}
        </div>
        <div className="modal-actions">
          <span className="muted small param-dict-count">{plural(count, { other: "# selected" })}</span>
          <span style={{ flex: 1 }} />
          <button onClick={props.onClose} disabled={busy}>
            <Trans>Cancel</Trans>
          </button>
          <button className="primary" disabled={busy || count === 0} onClick={() => void go()}>
            {isImport ? t`Import` : t`Export…`}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

/** A vehicle type's box: ticks or clears all its versions; shows "some" as a dash. */
function TypeBox(props: { checked: boolean; mixed: boolean; disabled: boolean; onChange: (on: boolean) => void }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = props.mixed;
  }, [props.mixed]);
  return <input ref={ref} type="checkbox" checked={props.checked} disabled={props.disabled} onChange={(e) => props.onChange(e.target.checked)} />;
}
