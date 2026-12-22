// Param Groups (VEHICLE page and dockable module, native to Vehicle): the user's parameter groups
// as tabs (double-click or ✎ to rename), each listing its parameters for editing like the full
// tree (pending edits highlighted, Write / Discard here too). Parameters are added from the
// right-click menu of any parameter list.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useMemo, useState } from "react";
import { message } from "@tauri-apps/plugin-dialog";
import { useSetting } from "../core/settings";
import { useStore, useThrottledStore } from "../core/store";
import { snapshotStore } from "../core/telemetry";
import { ParamDetail, ParamGrid, RenameInput, writeParamsInteractive } from "./FullParamTree";
import { MAX_GROUPS, type ParamGroup, deleteGroup, groupLabel, newGroup, renameGroup, useParamGroups } from "./paramGroups";
import { ConfirmButton } from "../shell/ConfirmButton";
import { discardPending, docsName, fromLink, listMeta, metaStore, paramStore } from "./paramStore";

export function ParamGroupsPanel() {
  const s = useThrottledStore(paramStore, 100);
  const meta = listMeta(useStore(metaStore), s);
  const snap = useThrottledStore(snapshotStore, 500);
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
  const name = group ? groupLabel(group.name) : "";
  const pendingCount = s.pending.size;
  const maxGroups = MAX_GROUPS;
  const missingList = missing.join(", ");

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
  const connected = fromLink(s, snap);
  const selParam = selected ? s.byName.get(selected) : undefined;

  const onWrite = async () => {
    setBusy(true);
    try {
      await writeParamsInteractive();
    } catch (e) {
      await message(String(e), { title: t`Parameters`, kind: "error" });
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
              title={t`Double-click to rename`}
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
                  {groupLabel(g.name)} <span className="tree-count">{g.params.length}</span>
                </>
              )}
            </div>
          ))}
          {group && (
            <button className="group-rename" onClick={() => setRenaming(current)} title={t`Rename "${name}"`}>
              ✎
            </button>
          )}
        </div>
        <span className="sep" />
        <button
          className="primary"
          onClick={onWrite}
          disabled={!connected || !s.pending.size || busy}
          title={t`Write all highlighted changes to the vehicle (also changes made outside this group)`}
        >
          {/* Room for a 4-digit count, so the button doesn't change width as edits come and go. */}
          <span className="size-stack">
            <span>{pendingCount ? t`⇪ Write Params (${pendingCount})` : t`⇪ Write Params`}</span>
            <span className="size-hidden" aria-hidden>{t`⇪ Write Params (8888)`}</span>
          </span>
        </button>
        <button
          onClick={() => groupParams.forEach((n) => discardPending(n))}
          disabled={!groupPending || busy}
          title={t`Forget the unwritten changes to this group's parameters`}
        >
          <Trans>Discard group changes</Trans>
        </button>
        <span className="sep" />
        <button
          onClick={onNew}
          disabled={groups.length >= MAX_GROUPS}
          title={groups.length >= MAX_GROUPS ? t`At most ${maxGroups} groups` : t`Add an empty group and name it`}
        >
          <Trans>＋ New group</Trans>
        </button>
        <ConfirmButton
          confirmId="delete"
          label={t`Delete group`}
          confirmLabel={group ? t`Delete "${name}"?` : t`Delete?`}
          className="danger"
          disabled={!group}
          title={group ? t`Delete the group "${name}" (its parameters and their values are not changed)` : undefined}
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
              ? t`No groups: press ＋ New group.`
              : !s.params.length
                ? t`No parameters read yet (Refresh Params on VEHICLE > Full Parameter Tree, or connect a vehicle).`
                : group.params.length
                  ? t`None of this group's parameters are on this vehicle.`
                  : t`"${name}" is empty: right-click a parameter in any parameter list and choose "Add to ${name}".`
          }
        />
        {missing.length > 0 && (
          <div className="param-missing muted" title={missing.join(", ")}>
            <Trans>Not on this vehicle: {missingList}</Trans>
          </div>
        )}
        <ParamDetail
          param={selParam}
          meta={selParam ? meta?.params[selParam.name] : undefined}
          pending={selParam ? s.pending.get(selParam.name) : undefined}
          docs={docsName(meta)}
        />
      </div>
    </div>
  );
}
