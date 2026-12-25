// The right-click menu of a map that edits the plan: the 2D map (PlanMode.tsx) and the 3D view
// (map3d/Map3dPanel.tsx). On the map: what every list can add there; on a leg its locks; on an item
// what it can do; and the selection's Delete. `children`: the map's own entries (measure, jump to,
// simulator start).
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { ReactNode } from "react";
import type { MissionKind } from "../../core/types";
import { missionPath, nextLegs } from "../../mission/geo";
import {
  CMD,
  type LockAttr,
  type PlanMode,
  type RowKey,
  addItem,
  canHold,
  docStore,
  hasAltitude,
  holdOnApproach,
  isCircle,
  isInclusion,
  isVertex,
  legTouchesSurvey,
  locksOf,
  newRallyPoint,
  newWaypoint,
  placeHome,
  planStore,
  removeAllSelected,
  removeItem,
  removeItems,
  removePolygon,
  removeRunway,
  selectedCounts,
  selectedUids,
  setFenceType,
  setLock,
  setPlanMode,
  setPolygonInclusion,
  setReturnPoint,
} from "../../mission/planStore";
import { getRunway, getRunways, reverseRunway, runwayClick, runwayDrawingStore } from "../../mission/runways";
import { surveyHandles } from "../../mission/survey";
import {
  addCorner,
  getSurvey,
  minCorners,
  newCircleSurvey,
  newLineSurvey,
  newSurvey,
  removeCorner,
  selectSurvey,
  surveyDrawingStore,
} from "../../mission/surveyStore";
import { ContextMenu, MenuItem } from "../../shell/ContextMenu";
import { MISSION_KINDS, type PlanTools, kindName } from "./planTools";

/** What was right-clicked on a map that edits the plan, and where. */
export interface PlanMenuAt {
  x: number;
  y: number;
  lat: number;
  lon: number;
  /** Item index under the cursor (-1 = home), or null for empty map. */
  index: number | null;
  /** Which list the item under the cursor belongs to; null in Overlay mode (only measuring). */
  kind: MissionKind | null;
  /** Mission: the leg under the cursor, as the index of the item it goes to (its locks are on
   *  that item's row, as in the table). */
  leg?: number;
  /** Survey mode: the survey corner (a line: its point) right-clicked. */
  corner?: { survey: number; i: number };
  /** The runway whose end was right-clicked (its id). */
  runway?: number;
}

export function PlanMenu({
  menu,
  tools,
  container,
  onClose,
  children,
}: {
  menu: PlanMenuAt;
  tools: PlanTools;
  container: HTMLElement | null;
  onClose: () => void;
  children?: ReactNode;
}) {
  const { drawing, surveyDrawing, surveyLine } = tools;
  const menuAction = (fn: () => void) => {
    fn();
    onClose();
  };
  /** A menu item that adds to a list: that list is then shown in the Mission panel. */
  const menuAdd = (m: PlanMode, fn: () => void) =>
    menuAction(() => {
      setPlanMode(m);
      fn();
    });
  const menuItem = menu && menu.kind && menu.index !== null && menu.index >= 0 ? docStore(menu.kind).get().items[menu.index] : undefined;
  /** The selected items of the list the menu is for (offered for deletion when 2 or more). */
  const menuSel = menu?.kind ? selectedUids(docStore(menu.kind).get()) : [];
  /** A selection across lists (Box / Lasso, Ctrl+click): how many in all, else 0. */
  const selCounts = selectedCounts();
  const mixedSel = MISSION_KINDS.filter((k) => selCounts[k] > 0).length > 1 ? MISSION_KINDS.reduce((n, k) => n + selCounts[k], 0) : 0;
  const mixedLists = MISSION_KINDS.filter((k) => selCounts[k] > 0)
    .map((k) => kindName(k))
    .join(t({ message: ", ", comment: "Separator between the items of a list" }));
  const selectedCount = menuSel.length;
  const itemNumber = (menu?.index ?? 0) + 1;
  const otherCircle = (c: number) => (c === CMD.CIRCLE_IN ? CMD.CIRCLE_OUT : CMD.CIRCLE_IN);

  /** A lock toggle for the menu, as the table's padlock: on a selected row it locks / unlocks
   *  every selected row. Shows ✓ when the clicked row has it locked. */
  const lockToggle = (index: number, attr: LockAttr, label: string, disabled?: string) => {
    const s = planStore.get();
    const it = s.items[index];
    if (!it) return null;
    const on = locksOf(it).includes(attr);
    const sel = selectedUids(s);
    const rows: RowKey[] = sel.length > 1 && sel.includes(it.uid) ? sel : [it.uid];
    const count = rows.length;
    return (
      <MenuItem
        key={attr}
        role="menuitemcheckbox"
        aria-checked={on}
        disabled={!!disabled}
        title={disabled}
        onClick={() => menuAction(() => setLock(rows, attr, !on))}
      >
        <span className="menu-check">{on ? "✓" : ""}</span>
        {rows.length > 1 ? t`${label} (${count} selected)` : label}
      </MenuItem>
    );
  };
  /** Hold the clicked waypoint (on a selected row: every selected one) on a runway's approach. */
  const approachToggle = (index: number, id: number, runwayName: string) => {
    const s = planStore.get();
    const it = s.items[index];
    const on = it.runway === id;
    const sel = selectedUids(s);
    const rows = sel.length > 1 && sel.includes(it.uid) ? sel : [it.uid];
    const label = t`Hold on ${runwayName}'s approach`;
    const count = rows.length;
    return (
      <MenuItem key={`rwy${id}`} role="menuitemcheckbox" aria-checked={on} onClick={() => menuAction(() => holdOnApproach(rows, on ? null : id))}>
        <span className="menu-check">{on ? "✓" : ""}</span>
        {count > 1 ? t`${label} (${count} selected)` : label}
      </MenuItem>
    );
  };
  const runway = menu.runway === undefined ? undefined : getRunway(menu.runway);
  /** The leg menu.leg's two ends ("3 → 4", H = home) and why its climb angle can't be locked
   *  (altitude frames that can't be compared, a leg that follows the ground), if it can't. */
  const menuLeg = (() => {
    if (menu?.kind !== "mission" || menu.leg === undefined) return null;
    const s = planStore.get();
    // A survey's legs, and those into and out of it, are made from its settings: nothing to lock.
    if (legTouchesSurvey(s.items, menu.leg)) return null;
    const path = missionPath(s.home, s.items);
    const k = path.findIndex((p) => p.index === menu.leg);
    if (k < 1) return null;
    const from = path[k - 1].index;
    const legs = nextLegs(s.home, s.items);
    const leg = from === -1 ? legs.home : legs.items[from];
    return {
      name: `${from === -1 ? "H" : from + 1} → ${menu.leg + 1}`,
      end: menu.leg,
      noAoc: leg?.terrain
        ? t`This leg follows the ground (a Terrain end): its climb angle can't be locked`
        : leg?.aoc == null
          ? t`Can't compare these altitude frames`
          : undefined,
    };
  })();
  const legName = menuLeg?.name ?? "";
  return (
    <ContextMenu x={menu.x} y={menu.y} container={container} onClose={() => onClose()}>
      {/* ---- a survey corner */}
      {menu.corner &&
        (() => {
          const v = getSurvey(menu.corner.survey);
          const c = menu.corner;
          const corner = c.i + 1;
          const surveyName = v?.name ?? "";
          const last = !!v && surveyHandles(v).length <= minCorners(v);
          return (
            v && (
              <>
                <div className="menu-coords">{v.line ? t`${surveyName}, point ${corner}` : t`${surveyName}, corner ${corner}`}</div>
                <MenuItem
                  disabled={last}
                  title={!last ? undefined : v.line ? t`A line needs at least 2 points` : t`An area needs at least 3 corners`}
                  onClick={() => menuAction(() => removeCorner(c.survey, c.i))}
                >
                  {v.line ? <Trans>Delete this point</Trans> : <Trans>Delete this corner</Trans>}
                </MenuItem>
                <MenuItem
                  onClick={() =>
                    menuAdd("survey", () => {
                      selectSurvey(c.survey);
                      surveyDrawingStore.set(c.survey);
                    })
                  }
                >
                  {v.line ? <Trans>Add points to this line</Trans> : <Trans>Add corners to this area</Trans>}
                </MenuItem>
                <hr />
              </>
            )
          );
        })()}
      {/* ---- a runway's end */}
      {runway && (
        <>
          <div className="menu-coords">{runway.name}</div>
          <MenuItem
            title={t`Land the other way: the waypoints held on one approach move to the other. Each end keeps its own approach angle`}
            onClick={() => menuAdd("runway", () => reverseRunway(runway.id))}
          >
            <Trans>Reverse landing direction</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("runway", () => removeRunway(runway.id))}>
            <Trans>Delete runway</Trans>
          </MenuItem>
          <hr />
        </>
      )}
      {/* ---- the map (or a leg): what every list can add here; an area being drawn first */}
      {menu.index === null && !menu.corner && !runway && (
        <>
          {drawing !== null && (
            <>
              <MenuItem onClick={() => menuAdd("fence", () => tools.fenceClick(menu.lat, menu.lon))}>
                <Trans>Add corner here</Trans>
              </MenuItem>
              <MenuItem onClick={() => menuAction(() => tools.setDrawing(null))}>
                <Trans>Finish polygon</Trans>
              </MenuItem>
              <hr />
            </>
          )}
          {surveyDrawing !== null && (
            <>
              <MenuItem onClick={() => menuAdd("survey", () => addCorner(surveyDrawing, menu.lat, menu.lon))}>
                {surveyLine ? <Trans>Add point here</Trans> : <Trans>Add corner here</Trans>}
              </MenuItem>
              <MenuItem onClick={() => menuAction(() => surveyDrawingStore.set(null))}>
                {surveyLine ? <Trans>Finish line</Trans> : <Trans>Finish area</Trans>}
              </MenuItem>
              <hr />
            </>
          )}
          <div className="menu-coords">
            <Trans context="menu heading: the mission">Mission</Trans>
          </div>
          <MenuItem onClick={() => menuAdd("mission", () => addItem(newWaypoint(menu.lat, menu.lon), true, "mission"))}>
            <Trans>Add waypoint here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("mission", () => addItem(newWaypoint(menu.lat, menu.lon), false, "mission"))}>
            <Trans>Insert waypoint after selected</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAction(() => placeHome(menu.lat, menu.lon))}>
            <Trans>Set home here</Trans>
          </MenuItem>
          <div className="menu-coords">
            <Trans>Geofence</Trans>
          </div>
          <MenuItem
            onClick={() =>
              menuAdd("fence", () => {
                tools.setDrawing(null);
                tools.fenceClick(menu.lat, menu.lon, "polyIn");
              })
            }
          >
            <Trans>Start inclusion polygon here</Trans>
          </MenuItem>
          <MenuItem
            onClick={() =>
              menuAdd("fence", () => {
                tools.setDrawing(null);
                tools.fenceClick(menu.lat, menu.lon, "polyOut");
              })
            }
          >
            <Trans>Start exclusion polygon here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("fence", () => tools.fenceClick(menu.lat, menu.lon, "circleIn"))}>
            <Trans>Inclusion circle here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("fence", () => tools.fenceClick(menu.lat, menu.lon, "circleOut"))}>
            <Trans>Exclusion circle here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("fence", () => setReturnPoint(menu.lat, menu.lon))}>
            <Trans>Set return point here</Trans>
          </MenuItem>
          <div className="menu-coords">
            <Trans>Rally points and surveys</Trans>
          </div>
          <MenuItem onClick={() => menuAdd("rally", () => addItem(newRallyPoint(menu.lat, menu.lon), true, "rally"))}>
            <Trans>Add rally point here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("survey", () => surveyDrawingStore.set(newSurvey([[menu.lat, menu.lon]])))}>
            <Trans>Start a survey area here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("survey", () => newCircleSurvey(menu.lat, menu.lon))}>
            <Trans>Survey circle here</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAdd("survey", () => surveyDrawingStore.set(newLineSurvey([[menu.lat, menu.lon]])))}>
            <Trans>Start a survey line here</Trans>
          </MenuItem>
          <MenuItem
            onClick={() =>
              menuAdd("runway", () => {
                // Its threshold; the next click puts the far end. An area being drawn ends.
                tools.setDrawing(null);
                surveyDrawingStore.set(null);
                runwayDrawingStore.set(null);
                runwayClick(menu.lat, menu.lon);
              })
            }
          >
            <Trans>Start a runway here</Trans>
          </MenuItem>
          <hr />
        </>
      )}
      {children}

      {/* ---- on a mission leg: its locks (the row of the waypoint it goes to) */}
      {menuLeg && (
        <>
          <hr />
          <div className="menu-coords">{t`Leg ${legName}`}</div>
          {lockToggle(menuLeg.end, "dist", t`Lock distance`)}
          {lockToggle(menuLeg.end, "bearing", t`Lock bearing`)}
          {lockToggle(menuLeg.end, "aoc", t`Lock climb angle`, menuLeg.noAoc)}
        </>
      )}

      {/* ---- on an item */}
      {menu.kind === "mission" && menuItem && (
        <>
          <hr />
          <div className="menu-coords">{t`Waypoint ${itemNumber}`}</div>
          {lockToggle(menu.index!, "pos", t`Lock position`)}
          {hasAltitude(menuItem) && lockToggle(menu.index!, "alt", t`Lock altitude`)}
          {canHold(menuItem) && getRunways().map((r) => approachToggle(menu.index!, r.id, r.name))}
          <hr />
        </>
      )}
      {menu.kind === "mission" && menu.index !== null && menu.index >= 0 && (
        <MenuItem onClick={() => menuAction(() => menuItem && removeItem(menuItem.uid, "mission"))}>{t`Delete item ${itemNumber}`}</MenuItem>
      )}
      {menu.kind === "fence" && menuItem && isVertex(menuItem) && (
        <>
          <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>
            <Trans>Delete this corner</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAction(() => removePolygon(menuItem.uid))}>
            <Trans>Delete polygon</Trans>
          </MenuItem>
          <MenuItem onClick={() => menuAction(() => setPolygonInclusion(menuItem.uid, !isInclusion(menuItem)))}>
            {isInclusion(menuItem) ? t`Make it an exclusion polygon` : t`Make it an inclusion polygon`}
          </MenuItem>
          <MenuItem onClick={() => menuAction(() => tools.setDrawing(menuItem.poly ?? null))}>
            <Trans>Add corners to this polygon</Trans>
          </MenuItem>
        </>
      )}
      {menu.kind === "fence" && menuItem && isCircle(menuItem) && (
        <>
          <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>
            <Trans>Delete circle</Trans>
          </MenuItem>
          <MenuItem
            onClick={() =>
              // Both circle types keep their radius in P1 (see mission_commands.rs).
              menuAction(() => setFenceType(menuItem.uid, otherCircle(menuItem.command), (it, command) => ({ ...it, command, param2: 0 })))
            }
          >
            {isInclusion(menuItem) ? t`Make it an exclusion circle` : t`Make it an inclusion circle`}
          </MenuItem>
        </>
      )}
      {menu.kind === "fence" && menuItem && menuItem.command === CMD.RETURN && (
        <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "fence"))}>
          <Trans>Delete return point</Trans>
        </MenuItem>
      )}
      {menu.kind === "rally" && menuItem && (
        <MenuItem onClick={() => menuAction(() => removeItem(menuItem.uid, "rally"))}>{t`Delete rally point R${itemNumber}`}</MenuItem>
      )}

      {mixedSel ? (
        <MenuItem onClick={() => menuAction(removeAllSelected)} title={t`Every selected item, of every list (as Delete)`}>
          {t`Delete the ${mixedSel} selected (${mixedLists})`}
        </MenuItem>
      ) : (
        menu.kind &&
        menuSel.length > 1 && (
          <MenuItem onClick={() => menuAction(() => menu.kind && removeItems(menuSel, menu.kind))}>{t`Delete the ${selectedCount} selected`}</MenuItem>
        )
      )}
    </ContextMenu>
  );
}
