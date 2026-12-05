// CONFIG > System: the parameter dictionary (ArduPilot's parameter documentation, one per
// firmware release) for offline use. MCS downloads the dictionary for the release a vehicle runs
// when it connects (mcs_vehicle::param_meta); here the user fetches the releases their vehicles run
// ahead of time, for a PC used without internet, or removes ones they no longer want. Export… /
// Import… carry them to another PC in one file (paramDictFile.ts), as a UI profile can
// (profiles/profile.ts, "Parameter dictionary").
import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import type { DocsCatalog, DocsFile, Firmware } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { DICT_NAMES as NAMES, ParamDictDialog } from "./ParamDictDialog";
import { DICT_EXT, dictToText, parseDictText } from "./paramDictFile";

const FILTERS = [
  { name: "MCS parameter dictionary", extensions: [DICT_EXT] },
  { name: "MCS UI profile (with a parameter dictionary)", extensions: ["mcsprofile"] },
];
const plural = (n: number) => `${n} ${n === 1 ? "dictionary" : "dictionaries"}`;

export function ParamDocsSettings() {
  const [catalog, setCatalog] = useState<DocsCatalog[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** "<firmware>|<version or empty for the latest>" being downloaded. */
  const [busy, setBusy] = useState<string | null>(null);
  const [picked, setPicked] = useState<Partial<Record<Firmware, string>>>({});
  /** Result of the last export / import. */
  const [note, setNote] = useState<string | null>(null);
  /** The window choosing what goes into the file / comes in from it. */
  const [dialog, setDialog] = useState<{ kind: "export" | "import"; files: DocsFile[]; source?: string } | null>(null);

  const refresh = () =>
    api
      .paramDocsCatalog()
      .then((c) => {
        setCatalog(c);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  useEffect(() => {
    refresh();
  }, []);

  const name = (firmware: Firmware, version: string | null) => `${NAMES[firmware] ?? firmware} ${version ?? "latest"}`;
  const download = (firmware: Firmware, version: string | null) => {
    setBusy(`${firmware}|${version ?? ""}`);
    setError(null);
    api
      .paramDocsDownload(firmware, version)
      .then(refresh)
      .catch((e) => setError(`${name(firmware, version)}: ${e}`))
      .finally(() => setBusy(null));
  };
  const remove = (firmware: Firmware, version: string | null) => {
    setError(null);
    api
      .paramDocsRemove(firmware, version)
      .then(refresh)
      .catch((e) => setError(`Could not remove ${name(firmware, version)}: ${e}`));
  };

  /** Export…: the dictionaries on this PC, to choose from. */
  const startExport = async () => {
    setError(null);
    setNote(null);
    const files = await api.paramDocsExport();
    if (!files.length) return setNote("There are no dictionaries on this PC to export.");
    setDialog({ kind: "export", files });
  };
  /** Import…: the dictionaries in a dictionary file (or a UI profile that has them), to choose from. */
  const startImport = async () => {
    setError(null);
    setNote(null);
    const path = await open({ filters: FILTERS, multiple: false, directory: false });
    if (typeof path !== "string") return;
    const files = parseDictText(await api.textFileRead(path));
    if (!files.length) return setNote("That file has no dictionaries.");
    setDialog({ kind: "import", files, source: path.split(/[\\/]/).pop() ?? path });
  };
  /** The chosen ones: into a file, or onto this PC. Errors show under the table. */
  const finish = async (files: DocsFile[]) => {
    const kind = dialog?.kind;
    try {
      if (kind === "export") {
        const path = await save({ filters: FILTERS.slice(0, 1), defaultPath: `parameter-dictionary.${DICT_EXT}` });
        if (!path) return; // back to the window
        await api.textFileWrite(path, dictToText(files));
        setNote(`Exported ${plural(files.length)} to ${path}`);
      } else {
        const added = await api.paramDocsImport(files);
        await refresh();
        setNote(`Imported ${plural(added)}.`);
      }
      setDialog(null);
    } catch (e) {
      setDialog(null);
      setError(`${kind === "export" ? "Export" : "Import"} failed: ${e instanceof Error ? e.message : e}`);
    }
  };
  const run = (what: string, f: () => Promise<void>) => () => {
    setBusy(what);
    f()
      .catch((e) => setError(`${what} failed: ${e instanceof Error ? e.message : e}`))
      .finally(() => setBusy(null));
  };

  const offline = catalog?.some((c) => !c.listed);
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>Parameter dictionary</h3>
      </div>
      <p className="muted small">
        The descriptions, options and ranges of each parameter, from ArduPilot, one dictionary per firmware release.
        When a vehicle connects, MCS uses the dictionary for the release it runs, downloading it the first time. For a
        PC used without internet, download the releases your vehicles run here, then Export… them to a file and Import…
        it on the other PC (a UI profile exported with "Parameter dictionary" ticked carries them too). A removed
        dictionary is downloaded again when a vehicle running that release connects while online.
      </p>
      {catalog === null && !error && <div className="system-status muted">Checking which releases are available…</div>}
      {catalog && (
        <div className="param-docs-table">
          <span className="param-docs-headcell">Vehicle</span>
          <span className="param-docs-headcell">Latest (development)</span>
          <span className="param-docs-headcell">Releases on this PC</span>
          <span className="param-docs-headcell">Add a release</span>
          {catalog.map((c) => {
            const missing = c.releases.filter((r) => !r.cached);
            const have = c.releases.filter((r) => r.cached);
            const choice = picked[c.firmware] ?? missing[0]?.version ?? "";
            const doing = busy?.startsWith(`${c.firmware}|`);
            return (
              <div key={c.firmware} className="param-docs-row">
                <span>{NAMES[c.firmware] ?? c.firmware}</span>
                <span className="param-docs-latest">
                  {c.latestDate ? (
                    <span className="param-docs-chip small" title="Downloaded on this date">
                      {c.latestDate}
                      <RemoveButton what={name(c.firmware, null)} disabled={!!busy} onRemove={() => remove(c.firmware, null)} />
                    </span>
                  ) : (
                    <span className="muted small">not on this PC</span>
                  )}
                  <button disabled={!!busy || !c.listed} onClick={() => download(c.firmware, null)} title="Download ArduPilot's current (master) parameter dictionary">
                    {c.latestDate ? "Update" : "Download"}
                  </button>
                </span>
                <span className="param-docs-have small">
                  {have.length ? (
                    have.map((r) => (
                      <span key={r.version} className="param-docs-chip">
                        {r.version}
                        <RemoveButton what={name(c.firmware, r.version)} disabled={!!busy} onRemove={() => remove(c.firmware, r.version)} />
                      </span>
                    ))
                  ) : (
                    <span className="muted">none</span>
                  )}
                </span>
                <span className="param-docs-add">
                  <select value={choice} disabled={!missing.length || !!busy} onChange={(e) => setPicked({ ...picked, [c.firmware]: e.target.value })}>
                    {missing.length ? missing.map((r) => <option key={r.version} value={r.version}>{r.version}</option>) : <option value="">{c.listed ? "all on this PC" : "offline"}</option>}
                  </select>
                  <button disabled={!choice || !!busy} onClick={() => download(c.firmware, choice)}>
                    Download
                  </button>
                  <span className="muted small param-docs-busy">{doing ? "downloading…" : ""}</span>
                </span>
              </div>
            );
          })}
        </div>
      )}
      <div className="param-docs-files">
        <button disabled={!!busy} onClick={run("Export", startExport)} title="Save dictionaries from this PC to one file, for another PC: choose which">
          Export…
        </button>
        <button disabled={!!busy} onClick={run("Import", startImport)} title="Add dictionaries from a file (or a UI profile that has them) that this PC lacks: choose which">
          Import…
        </button>
        {note && <span className="muted small">{note}</span>}
      </div>
      {dialog && (
        <ParamDictDialog kind={dialog.kind} files={dialog.files} here={catalog} source={dialog.source} onConfirm={finish} onClose={() => setDialog(null)} />
      )}
      {offline && <div className="system-status warn">⚠ ArduPilot's server couldn't be reached: only the dictionaries on this PC are listed.</div>}
      {error && <div className="system-status bad">{error}</div>}
    </section>
  );
}

/** ✕ that deletes one dictionary from this PC, asking first (LAYOUT > Confirmations: Delete). */
function RemoveButton(props: { what: string; disabled: boolean; onRemove: () => void }) {
  return (
    <ConfirmButton
      keepSize={false}
      confirmId="delete"
      label="✕"
      confirmLabel="Remove?"
      className="param-docs-remove"
      disabled={props.disabled}
      title={`Remove the ${props.what} parameter dictionary from this PC`}
      onConfirm={props.onRemove}
    />
  );
}
