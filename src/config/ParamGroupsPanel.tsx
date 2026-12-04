// Param Groups (CONFIG page and dockable module, native to Config): the user's parameter groups
// as tabs (double-click or ✎ to rename), each listing its parameters for editing like the full
// tree (pending edits highlighted, Write / Discard here too). Parameters are added from the
// right-click menu of any parameter list.
import { useMemo, useState } from "react";
import { message } from "@tauri-apps/plugin-dialog";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { vehicleStore } from "../core/telemetry";
import { ParamDetail, ParamGrid, RenameInput, writeParamsInteractive } from "./FullParamTree";
import { MAX_GROUPS, type ParamGroup, deleteGroup, newGroup, renameGroup, useParamGroups } from "./paramGroups";
import { ConfirmButton } from "../shell/ConfirmButton";
import { discardPending, docsName, metaStore, paramStore } from "./paramStore";

export function ParamGroupsPanel() {
  const s = useThrottledStore(paramStore, 100);
  const meta = useStore(metaStore);
  const vehicle = useThrottledStore(vehicleStore, 500);
  const groups = useParamGroups();
  const [tab, setTab] = useSetting<number>("params.groupTab", 0);
  const [renaming, setRenaming] = useState<number | null>(null);
  const [favs, setFavs] = useSetting<string[]>("params.favourites", []);
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const favSet = useMemo(() => new Set(favs), [favs]);
  const current = Math.min(Math.max(0, tab), groups.length - 1);
  /** Undefined only when every group has been deleted. */
  const group: ParamGroup | undefined = groups[current];
  const groupParams = group?.params ?? [];

  // The group's parameters in the order they were added; names the vehicle / file doesn't have
  // are listed separately (so a group made for another vehicle isn't silently emptied).
  const rows = useMemo(() => groupParams.map((n) => s.byName.get(n)).filter((p) => p !== undefined), [groupParams, s.byName]);
  const missing = s.params.length ? groupParams.filter((n) => !s.byName.has(n)) : [];
  const groupPending = groupParams.filter((n) => s.pending.has(n)).length;

  const onNew = () => {
    const i = newGroup();
    if (i < 0) return;
    setTab(i);
    setRenaming(i); // type its name straight away
  };
  const onDelete = () => {
    if (!group) return;
    deleteGroup(current);
    setRenaming(null);
    setTab(Math.max(0, current - 1));
  };
  const connected = !!vehicle?.connected && s.sysid !== null && vehicle.sysid === s.sysid;
  const selParam = selected ? s.byName.get(selected) : undefined;

  const onWrite = async () => {
    setBusy(true);
    try {
      await writeParamsInteractive();
    } catch (e) {
      await message(String(e), { title: "Parameters", kind: "error" });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="param-page param-groups">
      <div className="param-toolbar">
        <div className="group-tabs" role="tablist">
          {groups.map((g, i) => (
            <div
              key={i}
              role="tab"
              aria-selected={i === current}
              className={`group-tab ${i === current ? "active" : ""}`}
              onClick={() => setTab(i)}
              onDoubleClick={() => setRenaming(i)}
              title="Double-click to rename"
            >
              {renaming === i ? (
                <RenameInput
                  value={g.name}
                  onDone={(n) => {
                    if (n) renameGroup(i, n);
                    setRenaming(null);
                  }}
                />
              ) : (
                <>
                  {g.name} <span className="tree-count">{g.params.length}</span>
                </>
              )}
            </div>
          ))}
          {group && <button className="group-rename" onClick={() => setRenaming(current)} title={`Rename "${group.name}"`}>✎</button>}
        </div>
        <span className="sep" />
        <button className="primary" onClick={onWrite} disabled={!connected || !s.pending.size || busy}
          title="Write all highlighted changes to the vehicle (also changes made outside this group)">
          {/* Room for a 4-digit count, so the button doesn't change width as edits come and go. */}
          <span className="size-stack">
            <span>⇪ Write Params{s.pending.size ? ` (${s.pending.size})` : ""}</span>
            <span className="size-hidden" aria-hidden>⇪ Write Params (8888)</span>
          </span>
        </button>
        <button onClick={() => groupParams.forEach((n) => discardPending(n))} disabled={!groupPending || busy}
          title="Forget the unwritten changes to this group's parameters">
          Discard group changes
        </button>
        <span className="sep" />
        <button onClick={onNew} disabled={groups.length >= MAX_GROUPS} title={groups.length >= MAX_GROUPS ? `At most ${MAX_GROUPS} groups` : "Add an empty group and name it"}>
          ＋ New group
        </button>
        <ConfirmButton
          confirmId="delete"
          label="Delete group"
          confirmLabel={group ? `Delete "${group.name}"?` : "Delete?"}
          className="danger"
          disabled={!group}
          title={group ? `Delete the group "${group.name}" (its parameters and their values are not changed)` : undefined}
          onConfirm={onDelete}
        />
      </div>
      <div className="param-right">
        <ParamGrid
          rows={rows}
          meta={meta?.params}
          docs={docsName(meta)}
          pending={s.pending}
          hasDefaults={s.hasDefaults}
          favs={favSet}
          selected={selected}
          onSelect={setSelected}
          onToggleFav={(n) => setFavs(favSet.has(n) ? favs.filter((f) => f !== n) : [...favs, n])}
          empty={
            !group
              ? "No groups: press ＋ New group."
              : !s.params.length
              ? "No parameters read yet (Refresh Params on the CONFIG screen, or connect a vehicle)."
              : group.params.length
                ? "None of this group's parameters are on this vehicle."
                : `"${group.name}" is empty: right-click a parameter in any parameter list and choose "Add to ${group.name}".`
          }
        />
        {missing.length > 0 && (
          <div className="param-missing muted" title={missing.join(", ")}>
            Not on this vehicle: {missing.join(", ")}
          </div>
        )}
        <ParamDetail param={selParam} meta={selParam ? meta?.params[selParam.name] : undefined} pending={selParam ? s.pending.get(selParam.name) : undefined} docs={docsName(meta)} />
      </div>
    </div>
  );
}
