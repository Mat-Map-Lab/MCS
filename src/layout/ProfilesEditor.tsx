// LAYOUT > Profiles: save the whole MCS setup (or chosen parts) as a preset on this computer or
// as a file, and bring one back. Choosing the parts happens in one window for every direction;
// for an import it also lists, before anything changes, what this version can't take in.
// Loaded on demand (LayoutView), not at startup.
import { useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { getVersion } from "@tauri-apps/api/app";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "../core/api";
import { useStore } from "../core/store";
import { ConfirmButton } from "../shell/ConfirmButton";
import { toast } from "../shell/toast";
import { type AppliedNote, appliedNoteStore } from "../profiles/appliedNote";
import {
  CATEGORIES,
  LOGIC_PART,
  PARAM_DOCS_PART,
  type PartChoice,
  type PartGroup,
  PROFILE_EXT,
  type Profile,
  applyImport,
  buildProfile,
  defaultsProfile,
  isKnownPart,
  paramDocsOf,
  parseProfile,
  partChoices,
  planImport,
  profileToText,
  withParamDocs,
} from "../profiles/profile";
import { MAX_NAME, MAX_PRESETS, type Preset, deletePreset, presetsStore, renamePreset, savePreset } from "../profiles/presets";
import { screensStore } from "../shell/screens";
import "./layoutPage.css";
import "./profiles.css";

const filters = () => [{ name: t`MCS UI profile`, extensions: [PROFILE_EXT] }];
const GROUPS: PartGroup[] = ["Screens", "Layout and look", "Settings", "This computer"];

/** A group of parts as shown (the group itself is a key). */
function groupLabel(g: PartGroup): string {
  switch (g) {
    case "Screens":
      return t({ message: "Screens", context: "profile part group" });
    case "Layout and look":
      return t({ message: "Layout and look", context: "profile part group" });
    case "Settings":
      return t({ message: "Settings", context: "profile part group" });
    case "This computer":
      return t({ message: "This computer", context: "profile part group" });
    default:
      return g;
  }
}

type Failed = "import" | "export" | "rename" | "delete" | "saving";
/** "Import failed: …" */
function failText(what: Failed, why: string): string {
  switch (what) {
    case "import":
      return t`Import failed: ${why}`;
    case "export":
      return t`Export failed: ${why}`;
    case "rename":
      return t`Rename failed: ${why}`;
    case "delete":
      return t`Delete failed: ${why}`;
    case "saving":
      return t`Saving failed: ${why}`;
  }
}

/** "3 things could not be imported:" */
const notImported = (n: number) => plural(n, { one: "# thing could not be imported:", other: "# things could not be imported:" });
const safeName = (s: string) => s.replace(/[\\/:*?"<>|]/g, "").trim() || "profile";

async function appInfo(): Promise<Profile["app"]> {
  let version: string | undefined;
  try {
    version = await getVersion();
  } catch {
    /* not in Tauri (tests) */
  }
  return { version, commit: __MCS_COMMIT__ };
}

type Dialog = { kind: "export" } | { kind: "savePreset"; over?: Preset } | { kind: "import"; profile: Profile; source: string };

export function ProfilesEditor() {
  const presets = useStore(presetsStore);
  const note = useStore(appliedNoteStore);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const most = MAX_PRESETS;

  const fail = (what: Failed) => (e: unknown) => toast(failText(what, e instanceof Error ? e.message : String(e)));

  const importFile = async () => {
    const path = await open({ filters: filters(), multiple: false, directory: false });
    if (typeof path !== "string") return;
    const profile = parseProfile(await api.textFileRead(path));
    setDialog({ kind: "import", profile, source: path.split(/[\\/]/).pop() ?? path });
  };

  const exportPreset = async (p: Preset) => {
    const path = await save({ filters: filters(), defaultPath: `${safeName(p.name)}.${PROFILE_EXT}` });
    if (!path) return;
    await api.textFileWrite(path, profileToText(p.profile));
    const name = p.name;
    toast(t`Preset "${name}" exported to ${path}`, { severity: "info" });
  };

  return (
    <div className="layout-page profiles-page">
      <div className="layout-page-head">
        <h2>
          <Trans>Profiles</Trans>
        </h2>
      </div>
      <p className="muted small layout-page-intro">
        <Trans>
          A profile is your MCS setup: screens and their panels, the HUD, the Actions tab, confirmations, theme, units, logic functions, parameter groups and
          more. Save it as a preset on this computer, or export it to a file to use on another one. You choose which parts to save and which to load. A profile
          made by a newer or older MCS loads what this version has and lists what it couldn't.
        </Trans>
      </p>

      {note && <AppliedBanner note={note} onClose={() => appliedNoteStore.set(null)} />}

      <h3 className="layout-page-sub">
        <Trans>Files</Trans>
      </h3>
      <div className="profiles-buttons">
        <button className="primary" onClick={() => setDialog({ kind: "export" })} title={t`Save the current setup (the parts you choose) to a file`}>
          <Trans>Export current setup…</Trans>
        </button>
        <button onClick={() => importFile().catch(fail("import"))} title={t`Load a profile file (you choose which parts to apply)`}>
          <Trans>Import from file…</Trans>
        </button>
      </div>

      <h3 className="layout-page-sub">
        <Trans>Presets on this computer</Trans>{" "}
        <span className="muted small">
          ({presets.length} / {MAX_PRESETS})
        </span>
      </h3>
      <div className="profiles-list">
        {/* Built in: every built-in screen and setting back to how MCS comes (your own screens,
            logic functions, saved presets, tile servers and parameter groups stay). */}
        <div className="profiles-row">
          <span className="profiles-name">
            <Trans>MCS defaults</Trans>
          </span>
          <span className="muted small profiles-meta">
            <Trans>Built in · screens, layouts, HUD, theme, settings as MCS comes</Trans>
          </span>
          <span className="profiles-row-buttons">
            <button
              className="primary"
              onClick={() => setDialog({ kind: "import", profile: defaultsProfile(), source: t`MCS defaults` })}
              title={t`Put the parts you choose back to how MCS comes: built-in screens and their layouts, HUD, Actions tab, confirmations, theme, units, map and other settings. Your own screens, logic functions, saved presets, tile servers, parameter groups and This computer settings are not changed.`}
            >
              <Trans>Load…</Trans>
            </button>
          </span>
        </div>
        {presets.length === 0 && (
          <div className="muted small">
            <Trans>No presets yet.</Trans>
          </div>
        )}
        {presets.map((p) => {
          const parts = p.profile.parts.length;
          const name = p.name;
          return (
            <div key={p.id} className="profiles-row">
              {renaming?.id === p.id ? (
                <input
                  autoFocus
                  maxLength={MAX_NAME}
                  value={renaming.name}
                  onChange={(e) => setRenaming({ id: p.id, name: e.target.value })}
                  onBlur={() => {
                    try {
                      renamePreset(p.id, renaming.name);
                    } catch (e) {
                      fail("rename")(e);
                    }
                    setRenaming(null);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                    if (e.key === "Escape") setRenaming(null);
                  }}
                />
              ) : (
                <span className="profiles-name" title={t`Double-click to rename`} onDoubleClick={() => setRenaming({ id: p.id, name: p.name })}>
                  {p.name}
                </span>
              )}
              <span className="muted small profiles-meta" title={p.profile.parts.map((x) => x.label).join(", ")}>
                {new Date(p.savedAt).toLocaleString()} · {plural(parts, { one: "# part", other: "# parts" })}
              </span>
              <span className="profiles-row-buttons">
                <button
                  className="primary"
                  onClick={() => setDialog({ kind: "import", profile: p.profile, source: t`preset "${name}"` })}
                  title={t`Apply this preset (you choose which parts)`}
                >
                  <Trans>Load…</Trans>
                </button>
                <button onClick={() => setDialog({ kind: "savePreset", over: p })} title={t`Replace this preset with the current setup`}>
                  <Trans>Save over…</Trans>
                </button>
                <button onClick={() => exportPreset(p).catch(fail("export"))} title={t`Save this preset to a file`}>
                  <Trans>Export…</Trans>
                </button>
                <button onClick={() => setRenaming({ id: p.id, name: p.name })}>
                  <Trans>Rename</Trans>
                </button>
                <ConfirmButton
                  label={t`Delete`}
                  confirmLabel={t`Delete it?`}
                  confirmId="delete"
                  onConfirm={() => {
                    try {
                      deletePreset(p.id);
                    } catch (e) {
                      fail("delete")(e);
                    }
                  }}
                />
              </span>
            </div>
          );
        })}
      </div>
      <div className="profiles-buttons">
        <button
          disabled={presets.length >= MAX_PRESETS}
          title={presets.length >= MAX_PRESETS ? t`There are ${most} presets: save over one or delete one` : t`Save the current setup as a new preset`}
          onClick={() => setDialog({ kind: "savePreset" })}
        >
          <Trans>Save current setup as preset…</Trans>
        </button>
      </div>

      {dialog && (
        <PartsDialog
          dialog={dialog}
          onClose={() => setDialog(null)}
          onDone={(text) => {
            setDialog(null);
            toast(text, { severity: "info" });
          }}
          onError={(e) => fail(dialog.kind === "import" ? "import" : "saving")(e)}
        />
      )}
    </div>
  );
}

function AppliedBanner({ note, onClose }: { note: AppliedNote; onClose: () => void }) {
  const name = note.name;
  const loaded = note.applied.join(", ") || t({ message: "nothing", context: "no profile parts loaded" });
  return (
    <div className={`profiles-applied ${note.warnings.length ? "warn" : ""}`}>
      <div className="profiles-applied-head">
        <b>
          <Trans>Profile "{name}" applied</Trans>
        </b>
        <button onClick={onClose} title={t`Close`}>
          ✕
        </button>
      </div>
      <div className="small">
        <Trans>Loaded: {loaded}.</Trans>
      </div>
      {note.warnings.length > 0 && (
        <>
          <div className="small">
            <b>{notImported(note.warnings.length)}</b>
          </div>
          <ul className="profiles-warnings">
            {note.warnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

// ------------------------------------------------------------------ choosing the parts

interface Row extends PartChoice {
  /** Import: what happens to it here ("Replaces your …", "Added as a new screen"). */
  note?: string;
}

/** Import: the profile's parts this version can take (labels and hints from this version where it
 *  knows the part), and the labels of the ones it can't. */
const screenNote = (screen: string) => t`replaces your ${screen} screen`;

function importRows(profile: Profile): { rows: Row[]; unknown: string[] } {
  const rows: Row[] = [];
  const unknown: string[] = [];
  const screens = screensStore.get();
  for (const part of profile.parts) {
    if (!isKnownPart(part)) {
      unknown.push(part.label);
      continue;
    }
    if (part.id.startsWith("screen:")) {
      const here = screens.find((s) => s.id === part.id.slice(7));
      rows.push({
        id: part.id,
        label: part.label,
        group: "Screens",
        defaultOn: true,
        hint: t`The screen's panels and layout, and the panels' own settings`,
        note: here ? screenNote(here.label) : t`added as a new screen`,
      });
    } else if (part.id === PARAM_DOCS_PART.id) {
      // Ticked: whoever exported it chose to carry them, and they only add to the files here.
      const n = paramDocsOf(part).length;
      rows.push({
        ...PARAM_DOCS_PART,
        defaultOn: true,
        note: plural(n, { one: "# dictionary; adds the ones this PC lacks", other: "# dictionaries; adds the ones this PC lacks" }),
      });
    } else if (part.id === LOGIC_PART.id) {
      const n = Array.isArray(part.logic?.rules) ? part.logic.rules.length : 0;
      rows.push({ ...LOGIC_PART, defaultOn: true, note: plural(n, { one: "# function; replaces yours", other: "# functions; replaces yours" }) });
    } else {
      const c = CATEGORIES.find((x) => x.id === part.id)!;
      rows.push({ id: c.id, label: c.label, hint: c.hint, group: c.group, defaultOn: c.defaultOn });
    }
  }
  return { rows, unknown };
}

/** "Made by MCS 0.9.1 on 3/4/2026, 10:00:00." */
function madeBy(version: string, createdAt: string | number | undefined): string {
  if (!createdAt) return t`Made by MCS ${version}.`;
  const when = new Date(createdAt).toLocaleString();
  return t`Made by MCS ${version} on ${when}.`;
}

function PartsDialog(props: { dialog: Dialog; onClose: () => void; onDone: (text: string) => void; onError: (e: unknown) => void }) {
  const { dialog } = props;
  const isImport = dialog.kind === "import";
  const { rows, unknown } = useMemo(
    () => (dialog.kind === "import" ? importRows(dialog.profile) : { rows: partChoices(dialog.kind === "export") as Row[], unknown: [] as string[] }),
    [dialog],
  );
  const [chosen, setChosen] = useState<Set<string>>(() => {
    // Saving over a preset starts from the parts it had.
    if (dialog.kind === "savePreset" && dialog.over) return new Set(dialog.over.profile.parts.map((p) => p.id).filter((id) => rows.some((r) => r.id === id)));
    return new Set(rows.filter((r) => r.defaultOn).map((r) => r.id));
  });
  const [name, setName] = useState(
    dialog.kind === "savePreset" && dialog.over ? dialog.over.name : dialog.kind === "import" ? dialog.profile.name : t`My MCS setup`,
  );
  const [busy, setBusy] = useState(false);
  const plan = useMemo(() => (dialog.kind === "import" ? planImport(dialog.profile, chosen) : null), [dialog, chosen]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !busy && props.onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, props.onClose]);

  const toggle = (id: string, on: boolean) => {
    const next = new Set(chosen);
    if (on) next.add(id);
    else next.delete(id);
    setChosen(next);
  };

  const overName = dialog.kind === "savePreset" ? (dialog.over?.name ?? "") : "";
  const source = dialog.kind === "import" ? dialog.source : "";
  const title =
    dialog.kind === "export"
      ? t`Export current setup`
      : dialog.kind === "savePreset"
        ? dialog.over
          ? t`Save over "${overName}"`
          : t`Save as preset`
        : t`Load profile from ${source}`;
  const action = dialog.kind === "export" ? t`Export…` : dialog.kind === "savePreset" ? t`Save preset` : t`Apply and reload`;

  const go = async () => {
    setBusy(true);
    try {
      if (dialog.kind === "import") {
        await applyImport(plan!, dialog.profile.name || "profile");
        return; // the window reloads
      }
      const profile = buildProfile(name.trim() || t`My MCS setup`, chosen, await appInfo());
      if (dialog.kind === "export") {
        const full = await withParamDocs(profile, chosen);
        const path = await save({ filters: filters(), defaultPath: `${safeName(name)}.${PROFILE_EXT}` });
        if (!path) return setBusy(false);
        await api.textFileWrite(path, profileToText(full));
        props.onDone(plural(full.parts.length, { one: `Exported # part to ${path}`, other: `Exported # parts to ${path}` }));
      } else {
        savePreset(name, profile, dialog.over?.id);
        const saved = name.trim() || t({ message: "Preset", context: "a profile preset" });
        props.onDone(t`Preset "${saved}" saved`);
      }
    } catch (e) {
      setBusy(false);
      props.onError(e);
      props.onClose();
    }
  };

  return createPortal(
    <div className="modal-backdrop" onMouseDown={() => !busy && props.onClose()}>
      <div className="modal profiles-dialog" role="dialog" aria-label={title} onMouseDown={(e) => e.stopPropagation()}>
        <div className="modal-head">{title}</div>
        <div className="profiles-dialog-body">
          {isImport ? (
            dialog.profile.app?.version && <div className="muted small">{madeBy(dialog.profile.app.version, dialog.profile.createdAt)}</div>
          ) : (
            <label className="profiles-name-field">
              <Trans>Name</Trans>
              <input value={name} maxLength={MAX_NAME} onChange={(e) => setName(e.target.value)} autoFocus />
            </label>
          )}
          <div className="profiles-dialog-tools">
            <span className="small muted">{isImport ? t`Apply these parts:` : t`Save these parts:`}</span>
            <button onClick={() => setChosen(new Set(rows.map((r) => r.id)))}>
              <Trans context="select all parts">All</Trans>
            </button>
            <button onClick={() => setChosen(new Set())}>
              <Trans context="select no parts">None</Trans>
            </button>
          </div>
          {GROUPS.filter((g) => rows.some((r) => r.group === g)).map((g) => (
            <div key={g} className="profiles-group">
              <div className="profiles-group-title">
                {groupLabel(g)}
                {g === "This computer" && (
                  <span className="muted small">
                    {" "}
                    <Trans>(off unless you tick them: they may not suit another PC)</Trans>
                  </span>
                )}
              </div>
              {rows
                .filter((r) => r.group === g)
                .map((r) => (
                  <label key={r.id} className="profiles-choice" title={r.hint}>
                    <input type="checkbox" checked={chosen.has(r.id)} onChange={(e) => toggle(r.id, e.target.checked)} />
                    <span>{r.label}</span>
                    <span className="muted small">{r.note ?? r.hint}</span>
                  </label>
                ))}
            </div>
          ))}
          {unknown.length > 0 && (
            <div className="profiles-group">
              <div className="profiles-group-title">
                <Trans>Not in this version of MCS</Trans>
              </div>
              {unknown.map((u) => (
                <label key={u} className="profiles-choice disabled">
                  <input type="checkbox" disabled checked={false} readOnly />
                  <span>{u}</span>
                  <span className="muted small">
                    <Trans>can't be imported</Trans>
                  </span>
                </label>
              ))}
            </div>
          )}
          {plan && plan.warnings.length > 0 && (
            <div className="profiles-applied warn">
              <div className="small">
                <b>{notImported(plan.warnings.length)}</b>
              </div>
              <ul className="profiles-warnings">
                {plan.warnings.map((w, i) => (
                  <li key={i}>{w}</li>
                ))}
              </ul>
            </div>
          )}
          {isImport && (
            <div className="muted small">
              <Trans>
                MCS reloads its window to apply the profile; a connected vehicle stays connected. Parts you don't tick are left as they are; screens that aren't
                in the profile are kept. Settings newer than the profile (made by an older MCS) keep their values here.
              </Trans>
            </div>
          )}
        </div>
        <div className="modal-actions">
          <span style={{ flex: 1 }} />
          <button onClick={props.onClose} disabled={busy}>
            <Trans>Cancel</Trans>
          </button>
          <button className="primary" disabled={busy || chosen.size === 0} onClick={() => void go()}>
            {action}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
