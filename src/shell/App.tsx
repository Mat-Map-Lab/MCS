// Application shell: top menu of screens (shell/screens.ts: DATA, PLAN and the screens the user
// adds are dock workspaces, as is SIMULATION; VEHICLE, REVIEW, SETTINGS are built-in pages,
// REVIEW a page with a dock workspace of its own panels) with
// connection controls on the right. Screens stay mounted once shown, so switching is instant and
// maps/HUD keep their state (screens the user added are mounted the first time they are shown).
import { useEffect, useMemo, useState } from "react";
import { api } from "../core/api";
import { useStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { MODULES } from "../panels/registry";
import { lazyRetry, preloadAll } from "../core/lazyRetry";
import { appliedNoteStore, takeAppliedNote } from "../profiles/appliedNote";
import { HOME_SCREEN, openSystemPage, screenStore } from "./navigation";
import { DEMO, PLANNER, WEB } from "../core/platform";
import { notInDemoPanel } from "./NotInDemo";
import { WebPlannerBar } from "../web/WebPlannerBar";
import { DemoBar } from "../demo/DemoBar";
import { ConnectionControls } from "./ConnectionControls";
import { DATA_WORKSPACE } from "./FlightDataView";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { PLAN_WORKSPACE } from "./PlanView";
import { SIM_WORKSPACE } from "./SimView";
import { handlePlanKey, isPlanPanel } from "./planShortcuts";
import { ScreenMenu } from "./ScreenMenu";
import { type ScreenEntry, currentScreenId, screensStore, setScreenHidden, workspaceIdOf } from "./screens";
import { openLogForBoth } from "../logReview/reviewStore";
import { NetworkAsk, NetworkIndicator } from "./NetworkIndicator";
import { SettingsMenu } from "./SettingsMenu";
import { VehicleTitle } from "./VehicleTitle";
import { LockButton, lockClassFor } from "./uiLock";
import { locationOf, refuseFileDrops } from "./windowing";
import { Workspace, type WorkspaceDef, workspaces } from "./Workspace";
import { afterStartup, reportFirstFrame, startupMark } from "../core/startup";
import { missingFeatures, oldWebViewWarning, webviewVersion } from "../core/webviewSupport";
import { toast } from "./toast";

refuseFileDrops(window);

// VEHICLE and SETTINGS aren't the first screen: loaded the first time they're shown
// (.agents/skills/mcs-startup/SKILL.md).
const VehicleView = lazyRetry(() => import("./VehicleView").then((m) => m.VehicleView), <div className="panel-empty">Loading…</div>).component;
const SystemView = lazyRetry(() => import("./SystemView").then((m) => m.SystemView), <div className="panel-empty">Loading…</div>).component;
// The web demo lists REVIEW, marked (it reads logs with the Rust side): shell/NotInDemo.tsx.
const LogReview = DEMO
  ? notInDemoPanel("REVIEW")
  : lazyRetry(() => import("../logReview/LogReview").then((m) => m.LogReview), <div className="panel-empty">Loading…</div>).component;

/** Once startup is over (first frame, first map): the code of everything loaded with import()
 *  (panels, pages, dialogs), so nothing waits when first opened. */
afterStartup(preloadAll);

/** A WebView2 (or browser) too old for MCS's CSS: told once, when the first screen is up. */
afterStartup(() => {
  const warning = oldWebViewWarning(missingFeatures(), webviewVersion(), WEB);
  if (warning) toast(warning, { severity: "warn", ms: 30000 });
});

/** Back on SETTINGS > Profiles after the reload that applied a profile, with what came in and
 *  what didn't (here, not in SystemView: that isn't loaded until SETTINGS is shown). */
function useAppliedProfileNote() {
  useEffect(() => {
    const note = takeAppliedNote();
    if (!note) return;
    appliedNoteStore.set(note);
    openSystemPage("profiles");
    logMessage(
      `Profile "${note.name}" applied${note.warnings.length ? `; ${note.warnings.length} thing${note.warnings.length === 1 ? "" : "s"} could not be imported (SETTINGS > Profiles)` : ""}`,
      note.warnings.length ? 4 : 6,
    );
  }, []);
}

/** Errors nothing caught, into the system log (System Log panel, issue reports). */
function useUncaughtErrorLog() {
  useEffect(() => {
    const write = (text: string) => api.systemLogWrite("error", text).catch(() => {});
    const onError = (e: ErrorEvent) =>
      // Chromium reports a resize that took more than one frame as an error; nothing failed.
      !/^ResizeObserver loop/.test(e.message) && write(`Uncaught: ${e.message}${e.filename ? ` (${e.filename}:${e.lineno})` : ""}`);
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
  // A deleted (or unknown) screen: back to DATA (PLAN in the web planner).
  useEffect(() => {
    if (!screens.some((s) => s.id === screen)) screenStore.set(HOME_SCREEN);
  }, [screens, screen]);
  // Startup timeline (src/core/startup.ts): a page that never lays out a screen (SETTINGS first)
  // still reports.
  useEffect(() => {
    startupMark("ui:app-mounted");
    const t = setTimeout(reportFirstFrame, 3000);
    return () => clearTimeout(t);
  }, []);
  // MCS_START_SCREEN (dev/automation) picks the opening screen.
  useEffect(() => {
    api
      .startupScreen()
      .then((name) => {
        const s = name && currentScreenId(name);
        if (s && screensStore.get().some((x) => x.id === s)) screenStore.set(s);
      })
      .catch(() => {});
  }, []);
  // Started with a flight log (.bin or .tlog, Open with MCS): REVIEW opens it, and DATA >
  // Log Playback has it loaded, paused (unless a vehicle is connected).
  useEffect(() => {
    if (PLANNER || DEMO) return;
    api
      .reviewStartupFile()
      .then((path) => {
        if (!path || !screensStore.get().some((x) => x.id === "logReview")) return;
        setScreenHidden("logReview", false);
        screenStore.set("logReview");
        openLogForBoth(path);
      })
      .catch(() => {});
  }, []);
  usePlanShortcuts();
  useUncaughtErrorLog();
  useAppliedProfileNote();

  const current = screens.find((s) => s.id === screen);
  const show = (id: string) => ({ display: screen === id ? "block" : "none" });

  return (
    <div className="app">
      <header className="topbar">
        <ScreenMenu />
        <VehicleTitle />
        <div className="brand">MCS</div>
        {/* The desktop: a 2 x 2 grid, network status | ⚙ over (kept free) | lock. */}
        <div className={WEB ? "topbar-tools" : "topbar-tools topbar-grid"}>
          {!WEB && <NetworkIndicator />}
          {/* REVIEW is a page with a workspace of its own panels: its layout resets here too. */}
          <SettingsMenu
            workspaceId={current?.kind === "workspace" ? workspaceIdOf(current.id) : current?.id === "logReview" && !DEMO ? "logReview" : undefined}
          />
          {!WEB && <span className="topbar-reserved" aria-hidden />}
          <LockButton />
        </div>
        {PLANNER ? (
          <WebPlannerBar />
        ) : (
          <>
            {DEMO && <DemoBar />}
            <ConnectionControls />
          </>
        )}
      </header>
      {!WEB && <NetworkAsk />}
      <main className="screens">
        {screens
          .filter((s) => s.kind === "workspace" && visited.has(s.id))
          .map((s) => (
            <div key={s.id} className="screen" style={show(s.id)}>
              <ScreenWorkspace screen={s} />
            </div>
          ))}
        {visited.has("system") && (
          <div className="screen" style={show("system")}>
            <PanelErrorBoundary name="Settings">
              <SystemView />
            </PanelErrorBoundary>
          </div>
        )}
        {visited.has("logReview") && (
          <div className="screen" style={show("logReview")}>
            <PanelErrorBoundary name="Review">
              <LogReview />
            </PanelErrorBoundary>
          </div>
        )}
        {screen === "vehicle" && (
          <div className="screen">
            <PanelErrorBoundary name="Vehicle">
              <VehicleView />
            </PanelErrorBoundary>
          </div>
        )}
      </main>
    </div>
  );
}
