// SYSTEM > Online services: the parameter dictionary (ArduPilot's parameter documentation, one per
// firmware release) for offline use. MCS downloads the dictionary for the release a vehicle runs
// when it connects (mcs_vehicle::param_meta); here the user fetches the releases their vehicles run
// ahead of time, for a PC used without internet, or removes ones they no longer want. Export… /
// Import… carry them to another PC in one file (paramDictFile.ts), as a UI profile can
// (profiles/profile.ts, "Parameter dictionary"). Downloads are ArduPilot downloads (mcs-net): while
// they can't happen (offline, the group off) the buttons say why.
import { useEffect, useState } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import type { DocsCatalog, DocsFile, Firmware } from "../core/types";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { useDownloadsBlocked } from "./netSettings";
import { DICT_NAMES as NAMES, ParamDictDialog } from "./ParamDictDialog";
import { DICT_EXT, dictToText, parseDictText } from "./paramDictFile";
import "./system.css";

const filters = () => [
  { name: t`MCS parameter dictionary`, extensions: [DICT_EXT] },
  { name: t`MCS UI profile (with a parameter dictionary)`, extensions: ["mcsprofile"] },
];

export function ParamDocsSettings() {
  const [catalog, setCatalog] = useState<DocsCatalog[] | null>(null);
  /** Why the list couldn't be read (what the user did goes in a toast). */
  const [error, setError] = useState<string | null>(null);
  /** "<firmware>|<version or empty for the latest>" being downloaded. */
  const [busy, setBusy] = useState<string | null>(null);
  const [picked, setPicked] = useState<Partial<Record<Firmware, string>>>({});
  /** The window choosing what goes into the file / comes in from it. */
  const [dialog, setDialog] = useState<{ kind: "export" | "import"; files: DocsFile[]; source?: string } | null>(null);
  const blocked = useDownloadsBlocked("arduPilotDownloads");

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

  const name = (firmware: Firmware, version: string | null) => {
    const type = NAMES[firmware] ?? firmware;
    return version === null ? t`${type} latest` : t`${type} ${version}`;
  };
  const download = (firmware: Firmware, version: string | null) => {
    setBusy(`${firmware}|${version ?? ""}`);
    api
      .paramDocsDownload(firmware, version)
      .then(refresh)
      .catch((e) => {
        const what = name(firmware, version);
        const error = String(e);
        toast(t`${what}: ${error}`);
      })
      .finally(() => setBusy(null));
  };
  const remove = (firmware: Firmware, version: string | null) => {
    api
      .paramDocsRemove(firmware, version)
      .then(refresh)
      .catch((e) => {
        const what = name(firmware, version);
        const error = String(e);
        toast(t`Could not remove ${what}: ${error}`);
      });
  };

  /** Export…: the dictionaries on this PC, to choose from. */
  const startExport = async () => {
    const files = await api.paramDocsExport();
    if (!files.length) return toast(t`There are no dictionaries on this PC to export.`, { severity: "info" });
    setDialog({ kind: "export", files });
  };
  /** Import…: the dictionaries in a dictionary file (or a UI profile that has them), to choose from. */
  const startImport = async () => {
    const path = await open({ filters: filters(), multiple: false, directory: false });
    if (typeof path !== "string") return;
    const files = parseDictText(await api.textFileRead(path));
    if (!files.length) return toast(t`That file has no dictionaries.`, { severity: "warn" });
    setDialog({ kind: "import", files, source: path.split(/[\\/]/).pop() ?? path });
  };
  /** The chosen ones: into a file, or onto this PC. The outcome is a toast. */
  const finish = async (files: DocsFile[]) => {
    const kind = dialog?.kind;
    try {
      if (kind === "export") {
        const path = await save({ filters: filters().slice(0, 1), defaultPath: `parameter-dictionary.${DICT_EXT}` });
        if (!path) return; // back to the window
        await api.textFileWrite(path, dictToText(files));
        const n = files.length;
        toast(plural(n, { one: `Exported # dictionary to ${path}`, other: `Exported # dictionaries to ${path}` }), { severity: "info" });
      } else {
        const added = await api.paramDocsImport(files);
        await refresh();
        toast(plural(added, { one: "Imported # dictionary.", other: "Imported # dictionaries." }), { severity: "info" });
      }
      setDialog(null);
    } catch (e) {
      setDialog(null);
      toast(failed(kind === "export" ? "Export" : "Import", e));
    }
  };
  /** "Export failed: …" / "Import failed: …". */
  const failed = (what: "Export" | "Import", e: unknown) => {
    const error = String(e instanceof Error ? e.message : e);
    return what === "Export" ? t`Export failed: ${error}` : t`Import failed: ${error}`;
  };
  const run = (what: "Export" | "Import", f: () => Promise<void>) => () => {
    setBusy(what);
    f()
      .catch((e) => toast(failed(what, e)))
      .finally(() => setBusy(null));
  };

  const offline = catalog?.some((c) => !c.listed);
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Parameter dictionaries</Trans>
        </h3>
      </div>
      <p className="muted small">
        <Trans>
          The descriptions, options and ranges of each parameter, from ArduPilot, one dictionary per firmware release. When a vehicle connects, MCS uses the
          dictionary for the release it runs, downloading it the first time. For a PC used without internet, download the releases your vehicles run here, then
          Export… them to a file and Import… it on the other PC (a UI profile exported with "Parameter dictionary" ticked carries them too). A removed
          dictionary is downloaded again when a vehicle running that release connects while online.
        </Trans>
      </p>
      {catalog === null && !error && (
        <div className="system-status muted">
          <Trans>Checking which releases are available…</Trans>
        </div>
      )}
      {catalog && (
        <div className="param-docs-table">
          <span className="param-docs-headcell">
            <Trans>Vehicle</Trans>
          </span>
          <span className="param-docs-headcell">
            <Trans>Latest (development)</Trans>
          </span>
          <span className="param-docs-headcell">
            <Trans>Releases on this PC</Trans>
          </span>
          <span className="param-docs-headcell">
            <Trans>Add a release</Trans>
          </span>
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
                    <span className="param-docs-chip small" title={t`Downloaded on this date`}>
                      {c.latestDate}
                      <RemoveButton what={name(c.firmware, null)} disabled={!!busy} onRemove={() => remove(c.firmware, null)} />
                    </span>
                  ) : (
                    <span className="muted small">
                      <Trans>not on this PC</Trans>
                    </span>
                  )}
                  <button
                    disabled={!!busy || !c.listed || !!blocked}
                    onClick={() => download(c.firmware, null)}
                    title={blocked ?? t`Download ArduPilot's current (master) parameter dictionary`}
                  >
                    {c.latestDate ? t`Update` : t`Download`}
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
                    <span className="muted">
                      <Trans context="no releases">none</Trans>
                    </span>
                  )}
                </span>
                <span className="param-docs-add">
                  <select value={choice} disabled={!missing.length || !!busy} onChange={(e) => setPicked({ ...picked, [c.firmware]: e.target.value })}>
                    {missing.length ? (
                      missing.map((r) => (
                        <option key={r.version} value={r.version}>
                          {r.version}
                        </option>
                      ))
                    ) : (
                      <option value="">{c.listed ? t`all on this PC` : t`offline`}</option>
                    )}
                  </select>
                  <button disabled={!choice || !!busy || !!blocked} title={blocked ?? undefined} onClick={() => download(c.firmware, choice)}>
                    <Trans>Download</Trans>
                  </button>
                  <span className="muted small param-docs-busy">{doing ? t`downloading…` : ""}</span>
                </span>
              </div>
            );
          })}
        </div>
      )}
      <div className="param-docs-files">
        <button disabled={!!busy} onClick={run("Export", startExport)} title={t`Save dictionaries from this PC to one file, for another PC: choose which`}>
          <Trans>Export…</Trans>
        </button>
        <button
          disabled={!!busy}
          onClick={run("Import", startImport)}
          title={t`Add dictionaries from a file (or a UI profile that has them) that this PC lacks: choose which`}
        >
          <Trans>Import…</Trans>
        </button>
      </div>
      {dialog && (
        <ParamDictDialog kind={dialog.kind} files={dialog.files} here={catalog} source={dialog.source} onConfirm={finish} onClose={() => setDialog(null)} />
      )}
      {blocked && (
        <div className="system-status muted small">
          <Trans>Downloads off: {blocked} Export… and Import… still work.</Trans>
        </div>
      )}
      {offline && !blocked && (
        <div className="system-status warn">
          ⚠ <Trans>ArduPilot's server couldn't be reached: only the dictionaries on this PC are listed.</Trans>
        </div>
      )}
      {error && <div className="system-status bad">{error}</div>}
    </section>
  );
}

/** ✕ that deletes one dictionary from this PC, asking first (LAYOUT > Confirmations: Delete). */
function RemoveButton(props: { what: string; disabled: boolean; onRemove: () => void }) {
  const what = props.what;
  return (
    <ConfirmButton
      keepSize={false}
      confirmId="delete"
      label="✕"
      confirmLabel={t`Remove?`}
      className="param-docs-remove"
      disabled={props.disabled}
      title={t`Remove the ${what} parameter dictionary from this PC`}
      onConfirm={props.onRemove}
    />
  );
}
