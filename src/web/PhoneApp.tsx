// The web planner on a phone (core/platform PHONE), in place of App: no screens and no dock
// workspace. A Map in Plan mode fills the screen; a drawer along the bottom edge holds the Mission
// panel and the Mission Graph, the same panels as on every other page (one editor each); ⚙ opens
// Settings. The drawer is part of the layout, not a floating window: the map shrinks above it.
// Tablets and desktop browsers get App (dock workspaces) as usual.
import { type PointerEvent as ReactPointerEvent, Suspense, lazy, useEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { reportFirstFrame, startupAwait } from "../core/startup";
import { DOWNLOAD_URL } from "../core/platform";
import { PanelInstanceContext, instanceKey } from "../panels/instances";
import { setSetting } from "../core/settings";
import { MAP_KEYS, MAP_MODULE } from "../panels/map/mapModes";
import { MODULES } from "../panels/registry";
import { PanelErrorBoundary } from "../shell/PanelErrorBoundary";
// The phone's styles: loaded with this shell, never with the startup CSS.
import "./phone.css";

const SystemView = lazy(() => import("../shell/SystemView").then((m) => ({ default: m.SystemView })));

/** How far the drawer is open: its tab row only, half the screen, or most of it. */
type Stop = "peek" | "half" | "full";
const STOPS: Stop[] = ["peek", "half", "full"];
/** The drawer's tabs: module ids from panels/registry.ts (labels are getters: `t` runs when shown). */
const TABS = [
  {
    id: "waypoints",
    get label() {
      return t({ message: "Mission", context: "phone drawer tab" });
    },
  },
  {
    id: "missionGraph",
    get label() {
      return t({ message: "Graph", context: "phone drawer tab: the Mission Graph" });
    },
  },
] as const;
type Tab = (typeof TABS)[number]["id"];

/** The phone's map: a Map tab of its own, always in Plan mode (no tab menu to change it). */
const PHONE_MAP = `${MAP_MODULE}~phone`;
setSetting(instanceKey(MAP_KEYS.mode, PHONE_MAP), "plan");

/** A module rendered as a dock workspace would (`instance`: its instance id, default the first copy's). */
function Panel({ id, instance = id }: { id: string; instance?: string }) {
  const def = MODULES.find((m) => m.id === id)!;
  return (
    <div className="panel-host">
      <PanelInstanceContext.Provider value={instance}>
        <PanelErrorBoundary name={def.title}>
          <def.component />
        </PanelErrorBoundary>
      </PanelInstanceContext.Provider>
    </div>
  );
}

/** The drawer: drag its top row (or tap it) to open or close it; a tab opens it too. */
function Drawer() {
  const [stop, setStop] = useState<Stop>("half");
  const [tab, setTab] = useState<Tab>("waypoints");
  // Tabs shown so far stay mounted (the graph loads the first time it is shown).
  const [shown, setShown] = useState<Set<Tab>>(() => new Set<Tab>(["waypoints"]));
  const ref = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; y: number; h: number; moved: boolean } | null>(null);

  const pick = (t: Tab) => {
    setTab(t);
    setShown((s) => (s.has(t) ? s : new Set(s).add(t)));
    if (stop === "peek") setStop("half");
  };

  const onDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    // One finger owns a drag: a second one landing on the head is ignored (its lift would end
    // the first's drag and leave the drawer at the dragged height).
    if (drag.current || (e.target as HTMLElement).closest("button") || !ref.current) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { id: e.pointerId, y: e.clientY, h: ref.current.getBoundingClientRect().height, moved: false };
  };
  const onMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    const el = ref.current;
    if (!d || d.id !== e.pointerId || !el) return;
    const dy = d.y - e.clientY;
    if (!d.moved && Math.abs(dy) < 6) return;
    d.moved = true;
    const max = el.parentElement?.clientHeight ?? window.innerHeight;
    el.classList.add("dragging");
    el.style.height = `${Math.max(0, Math.min(max, d.h + dy))}px`;
  };
  const onUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    const el = ref.current;
    if (!d || d.id !== e.pointerId || !el) return;
    drag.current = null;
    if (!d.moved) {
      // A tap: open from the tab row, otherwise back down to it.
      setStop(stop === "peek" ? "half" : "peek");
      return;
    }
    // A drag: the stop nearest to where it was let go.
    const h = el.getBoundingClientRect().height;
    el.style.height = "";
    el.classList.remove("dragging");
    setStop(STOPS.reduce((best, s) => (Math.abs(stopHeight(el, s) - h) < Math.abs(stopHeight(el, best) - h) ? s : best)));
  };

  return (
    <div ref={ref} className={`phone-drawer ${stop}`}>
      <div className="phone-drawer-head" onPointerDown={onDown} onPointerMove={onMove} onPointerUp={onUp} onPointerCancel={onUp}>
        {TABS.map((t) => (
          <button key={t.id} className={`phone-tab ${tab === t.id ? "active" : ""}`} onClick={() => pick(t.id)}>
            {t.label}
          </button>
        ))}
        <span className="phone-drawer-grip" aria-hidden />
      </div>
      <div className="phone-drawer-body">
        {TABS.filter((t) => shown.has(t.id)).map((t) => (
          <div key={t.id} className="phone-drawer-page" style={{ display: tab === t.id ? "block" : "none" }}>
            <Panel id={t.id} />
          </div>
        ))}
      </div>
    </div>
  );
}

/** The drawer's height (px) at a stop, from the stylesheet (styles.css .phone-drawer). */
function stopHeight(el: HTMLElement, s: Stop): number {
  const parent = el.parentElement?.clientHeight ?? window.innerHeight;
  if (s === "peek") return el.querySelector(".phone-drawer-head")?.getBoundingClientRect().height ?? 0;
  return s === "half" ? parent * 0.45 : parent - 72;
}

export function PhoneApp() {
  const [page, setPage] = useState<"map" | "settings">("map");
  const settings = page === "settings";
  // Startup ends with the first frame (and the map: Workspace does this on the desktop shell);
  // then every lazy module's code loads (App.tsx: preloadAll), so a panel opened later works
  // offline too.
  useEffect(() => {
    startupAwait("ui:map-ready"); // the phone opens on its map
    reportFirstFrame();
  }, []);
  return (
    <div className="app phone-app">
      <header className="phone-bar">
        {settings ? (
          <button className="phone-icon-button" title={t`Back to the map`} onClick={() => setPage("map")}>
            ‹
          </button>
        ) : null}
        <strong className="phone-title">{settings ? t`Settings` : t`MCS planner`}</strong>
        <span className="phone-spacer" />
        <a href={DOWNLOAD_URL} target="_blank" rel="noopener" title={t`Download MCS for Windows to fly the plan`}>
          <Trans>Get MCS to fly it</Trans>
        </a>
        {!settings && (
          <button className="phone-icon-button" title={t`Settings`} onClick={() => setPage("settings")}>
            ⚙
          </button>
        )}
      </header>
      {/* The map and drawer stay mounted under Settings (the map keeps its view, the table its edits). */}
      <main className="phone-body" style={{ display: settings ? "none" : "flex" }}>
        <div className="phone-map">
          <Panel id={MAP_MODULE} instance={PHONE_MAP} />
        </div>
        <Drawer />
      </main>
      {settings && (
        <main className="phone-page">
          <PanelErrorBoundary name="Settings">
            <Suspense
              fallback={
                <div className="panel-empty">
                  <Trans>Loading…</Trans>
                </div>
              }
            >
              <SystemView />
            </Suspense>
          </PanelErrorBoundary>
        </main>
      )}
    </div>
  );
}
