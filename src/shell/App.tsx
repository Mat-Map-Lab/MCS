// Application shell: top menu of screens (shell/screens.ts: DATA, PLAN and the screens the user
// adds are dock workspaces, as is SIMULATION; SETUP, CONFIG, LAYOUT are built-in pages) with
// connection controls on the right. Screens stay mounted once shown, so switching is instant and
// maps/HUD keep their state (screens the user added are mounted the first time they are shown).
import { useEffect, useMemo, useState } from "react";
import { api } from "../core/api";
import { useStore } from "../core/store";
import { MODULES } from "../panels/registry";
import { screenStore } from "./navigation";
import { ConnectionControls } from "./ConnectionControls";
import { ConfigView } from "./ConfigView";
import { DATA_WORKSPACE } from "./FlightDataView";
import { LayoutView } from "./LayoutView";
import { PLAN_WORKSPACE } from "./PlanView";
import { SIM_WORKSPACE } from "./SimView";
import { handlePlanKey, isPlanPanel } from "./planShortcuts";
import { ScreenMenu } from "./ScreenMenu";
import { type ScreenEntry, screensStore, workspaceIdOf } from "./screens";
import { SettingsMenu } from "./SettingsMenu";
import { LockButton, lockClassFor } from "./uiLock";
import { locationOf, refuseFileDrops } from "./windowing";
import { Workspace, type WorkspaceDef, workspaces } from "./Workspace";
import { reportFirstFrame, startupMark } from "../core/startup";

refuseFileDrops(window);

/** Errors nothing caught, into the system log (System Log panel, issue reports). */
function useUncaughtErrorLog() {
  useEffect(() => {
    const write = (text: string) => api.systemLogWrite("error", text).catch(() => {});
    const onError = (e: ErrorEvent) =>
      // Chromium reports a resize that took more than one frame as an error; nothing failed.
      !/^ResizeObserver loop/.test(e.message) &&
      write(`Uncaught: ${e.message}${e.filename ? ` (${e.filename}:${e.lineno})` : ""}`);
    const onRejection = (e: PromiseRejectionEvent) => write(`Unhandled promise rejection: ${e.reason instanceof Error ? e.reason.message : String(e.reason)}`);
    window.addEventListener("error", onError);
    window.addEventListener("unhandledrejection", onRejection);
    return () => {
      window.removeEventListener("error", onError);
      window.removeEventListener("unhandledrejection", onRejection);
    };
  }, []);
}
lockClassFor(document);

/** A workspace screen's definition: DATA / PLAN as built in, others from their template. */
function workspaceDefFor(s: ScreenEntry): WorkspaceDef {
  if (s.id === "data") return { ...DATA_WORKSPACE, label: s.label, resettable: true };
  if (s.id === "plan") return { ...PLAN_WORKSPACE, label: s.label, resettable: true };
  if (s.id === "sim") return { ...SIM_WORKSPACE, label: s.label, resettable: true };
  const t = s.template === "data" ? DATA_WORKSPACE : s.template === "plan" ? PLAN_WORKSPACE : s.template === "sim" ? SIM_WORKSPACE : null;
  return {
    id: workspaceIdOf(s.id),
    label: s.label,
    panels: MODULES,
    defaultLayout: t?.defaultLayout ?? ((a) => a.clear()),
    hideTabClose: t?.hideTabClose,
  };
}

function ScreenWorkspace({ screen }: { screen: ScreenEntry }) {
  const def = useMemo(() => workspaceDefFor(screen), [screen.id, screen.label, screen.template]);
  return <Workspace def={def} />;
}

/** The planning shortcuts in the main window: on when the shown screen has a planning panel in
 *  its grid (pop-out windows have their own, see Workspace). */
function usePlanShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const ws = workspaces.get()[workspaceIdOf(screenStore.get())];
      handlePlanKey(e, !!ws?.api.panels.some((p) => isPlanPanel(p.id) && locationOf(p.group) === "grid"));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

export function App() {
  const screens = useStore(screensStore);
  const screen = useStore(screenStore);
  // Screens shown so far (user screens mount on first visit; DATA and PLAN always).
  const [visited, setVisited] = useState<Set<string>>(() => new Set(["data", "plan"]));
  useEffect(() => {
    if (!visited.has(screen)) setVisited(new Set(visited).add(screen));
  }, [screen, visited]);
  // A deleted (or unknown) screen: back to DATA.
  useEffect(() => {
    if (!screens.some((s) => s.id === screen)) screenStore.set("data");
  }, [screens, screen]);
  // Startup timeline (src/core/startup.ts): a page that never lays out a screen (CONFIG first)
  // still reports.
  useEffect(() => {
    startupMark("ui:app-mounted");
    const t = setTimeout(reportFirstFrame, 3000);
    return () => clearTimeout(t);
  }, []);
  // MCS_START_SCREEN (dev/automation) picks the opening screen.
  useEffect(() => {
    api.startupScreen().then((s) => s && screensStore.get().some((x) => x.id === s) && screenStore.set(s)).catch(() => {});
  }, []);
  usePlanShortcuts();
  useUncaughtErrorLog();

  const current = screens.find((s) => s.id === screen);
  const show = (id: string) => ({ display: screen === id ? "block" : "none" });

  return (
    <div className="app">
      <header className="topbar">
        <ScreenMenu />
        <div className="brand">MCS</div>
        <div className="topbar-tools">
          <SettingsMenu workspaceId={current?.kind === "workspace" ? workspaceIdOf(current.id) : undefined} />
          <LockButton />
        </div>
        <ConnectionControls />
      </header>
      <main className="screens">
        {screens
          .filter((s) => s.kind === "workspace" && visited.has(s.id))
          .map((s) => (
            <div key={s.id} className="screen" style={show(s.id)}>
              <ScreenWorkspace screen={s} />
            </div>
          ))}
        <div className="screen" style={show("config")}>
          <ConfigView />
        </div>
        <div className="screen" style={show("layout")}>
          <LayoutView />
        </div>
        {screen === "setup" && (
          <div className="screen placeholder">
            <div>
              <div className="placeholder-title">{current?.label}</div>
              <div>This screen is planned for a later milestone.</div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
