// Application shell: top menu of screens (shell/screens.ts: FLIGHT, MISSION, REVIEW, SIMULATE and
// the screens the user adds are dock workspaces; VEHICLE and SETTINGS are built-in pages), the
// flight log open (LogChip) and connection controls on the right. Screens stay mounted once shown, so switching is instant and
// maps/HUD keep their state (screens the user added are mounted the first time they are shown).
import { useEffect, useMemo, useState } from "react";
import { plural, t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { api } from "../core/api";
import { logThrottle, skippedNote, stackFrames } from "../core/errorStack";
import { useStore } from "../core/store";
import { logMessage } from "../core/telemetry";
import { MODULES } from "../panels/registry";
import { lazyRetry, preloadAll } from "../core/lazyRetry";
import { appliedNoteStore, takeAppliedNote } from "../profiles/appliedNote";
import { HOME_SCREEN, openSystemPage, screenStore } from "./navigation";
import { DEMO, PLANNER, WEB } from "../core/platform";
import { WebPlannerBar } from "../web/WebPlannerBar";
import { DemoBar } from "../demo/DemoBar";
import { ConnectionControls } from "./ConnectionControls";
import { LogChip } from "./LogChip";
import { DATA_WORKSPACE } from "./FlightDataView";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import { PLAN_WORKSPACE } from "./PlanView";
import { REVIEW_WORKSPACE } from "./ReviewView";
import { SIM_WORKSPACE } from "./SimView";
import { handlePlanKey, isPlanPanel, planningMapShown } from "./planShortcuts";
import { ScreenMenu } from "./ScreenMenu";
import { type ScreenEntry, currentScreenId, screenLabel, screensStore, setScreenHidden, workspaceIdOf } from "./screens";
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
import { showPageCrashNote } from "./pageCrashNote";

refuseFileDrops(window);

// VEHICLE and SETTINGS aren't the first screen: loaded the first time they're shown
// (.agents/skills/mcs-startup/SKILL.md).
const VehicleView = lazyRetry(
  () => import("./VehicleView").then((m) => m.VehicleView),
  <div className="panel-empty" aria-busy="true">
    <Trans>Loading…</Trans>
  </div>,
).component;
const SystemView = lazyRetry(
  () => import("./SystemView").then((m) => m.SystemView),
  <div className="panel-empty" aria-busy="true">
    <Trans>Loading…</Trans>
  </div>,
).component;

/** Once startup is over (first frame, first map): the code of everything loaded with import()
 *  (panels, pages, dialogs), so nothing waits when first opened. */
afterStartup(preloadAll);

/** A WebView2 (or browser) too old for MCS's CSS: told once, when the first screen is up. */
afterStartup(() => {
  const warning = oldWebViewWarning(missingFeatures(), webviewVersion(), WEB);
  if (warning) toast(warning, { severity: "warn", ms: 30000 });
});

/** A reload after the page's renderer died (page_crash.rs): told once the first screen is up. */
afterStartup(() => void showPageCrashNote());

/** Back on SETTINGS > Profiles after the reload that applied a profile, with what came in and
 *  what didn't (here, not in SystemView: that isn't loaded until SETTINGS is shown). */
function useAppliedProfileNote() {
  useEffect(() => {
    const note = takeAppliedNote();
    if (!note) return;
    appliedNoteStore.set(note);
    openSystemPage("profiles");
    const name = note.name;
    const count = note.warnings.length;
    logMessage(
      count
        ? plural(count, {
            one: `Profile "${name}" applied; # thing could not be imported (SETTINGS > Profiles)`,
            other: `Profile "${name}" applied; # things could not be imported (SETTINGS > Profiles)`,
          })
        : t`Profile "${name}" applied`,
      count ? 4 : 6,
    );
  }, []);
}

/** Errors nothing caught, into the system log (System Log panel, issue reports), with where they
 *  were thrown (the stack's first frames); the same error at most every 10 s. */
function useUncaughtErrorLog() {
  useEffect(() => {
    const allow = logThrottle(10_000);
    const write = (what: string, message: string, error: unknown, at = "") => {
      const skipped = allow(what + message);
      if (skipped === null) return;
      const stack = stackFrames(error);
      api.systemLogWrite("error", `${what}: ${message}${stack ? ` at ${stack}` : at}${skippedNote(skipped)}`).catch(() => {});
    };
    const onError = (e: ErrorEvent) =>
      // Chromium reports a resize that took more than one frame as an error; nothing failed.
      !/^ResizeObserver loop/.test(e.message) && write("Uncaught", e.message, e.error, e.filename ? ` (${e.filename}:${e.lineno})` : "");
    const onRejection = (e: PromiseRejectionEvent) =>
      write("Unhandled promise rejection", e.reason instanceof Error ? e.reason.message : String(e.reason), e.reason);
    window.addEventListener("error", onError);
    window.addEventListener("unhandledrejection", onRejection);
    return () => {
      window.removeEventListener("error", onError);
      window.removeEventListener("unhandledrejection", onRejection);
    };
  }, []);
}
lockClassFor(document);

/** True the first time it is called with `what` in this page: for what App does once at startup,
 *  which a new mount of App (a language change, StrictMode in dev) must not do again. */
const done = new Set<string>();
function once(what: string): boolean {
  if (done.has(what)) return false;
  done.add(what);
  return true;
}

/** A workspace screen's definition: DATA / PLAN as built in, others from their template. */
function workspaceDefFor(s: ScreenEntry): WorkspaceDef {
  if (s.id === "data") return { ...DATA_WORKSPACE, label: screenLabel(s), resettable: true };
  if (s.id === "plan") return { ...PLAN_WORKSPACE, label: screenLabel(s), resettable: true };
  if (s.id === "sim") return { ...SIM_WORKSPACE, label: screenLabel(s), resettable: true };
  if (s.id === "logReview") return { ...REVIEW_WORKSPACE, label: screenLabel(s), resettable: true };
  const tpl =
    s.template === "data"
      ? DATA_WORKSPACE
      : s.template === "plan"
        ? PLAN_WORKSPACE
        : s.template === "sim"
          ? SIM_WORKSPACE
          : s.template === "review"
            ? REVIEW_WORKSPACE
            : null;
  return {
    id: workspaceIdOf(s.id),
    label: s.label,
    panels: MODULES,
    defaultLayout: tpl?.defaultLayout ?? ((a) => a.clear()),
    hideTabClose: tpl?.hideTabClose,
  };
}

function ScreenWorkspace({ screen }: { screen: ScreenEntry }) {
  const def = useMemo(() => workspaceDefFor(screen), [screen.id, screen.label, screen.template]);
  return <Workspace def={def} />;
}

/** The planning shortcuts in the main window: on when the shown screen has a planning panel in
 *  its grid, or a Map panel in Plan mode is shown (pop-out windows have their own, see Workspace). */
function usePlanShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const ws = workspaces.get()[workspaceIdOf(screenStore.get())];
      handlePlanKey(e, !!ws?.api.panels.some((p) => isPlanPanel(p.id) && locationOf(p.group) === "grid") || planningMapShown(document));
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
  // MCS_START_SCREEN (dev/automation) picks the opening screen; once per page load, not again
  // when App mounts anew (a language change redraws the whole UI: main.tsx).
  useEffect(() => {
    if (!once("start-screen")) return;
    api
      .startupScreen()
      .then((name) => {
        const s = name && currentScreenId(name);
        if (s && screensStore.get().some((x) => x.id === s)) screenStore.set(s);
      })
      .catch(() => {});
  }, []);
  // Started with a flight log (.bin, .ulg or .tlog, Open with MCS): REVIEW opens it, and DATA >
  // Log Playback has it loaded, paused (unless a vehicle is connected).
  useEffect(() => {
    if (PLANNER || DEMO || !once("review-startup-file")) return;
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
        {/* The desktop: a 2 x 2 grid, network status | ⚙ over the flight log open | lock. */}
        <div className={WEB ? "topbar-tools" : "topbar-tools topbar-grid"}>
          {!WEB && <NetworkIndicator />}
          <SettingsMenu workspaceId={current?.kind === "workspace" ? workspaceIdOf(current.id) : undefined} />
          {!WEB && <LogChip />}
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
            <div key={s.id} className="screen" data-screen={s.id} style={show(s.id)}>
              <ScreenWorkspace screen={s} />
            </div>
          ))}
        {visited.has("system") && (
          <div className="screen" data-screen="system" style={show("system")}>
            <PanelErrorBoundary name="Settings">
              <SystemView />
            </PanelErrorBoundary>
          </div>
        )}
        {screen === "vehicle" && (
          <div className="screen" data-screen="vehicle">
            <PanelErrorBoundary name="Vehicle">
              <VehicleView />
            </PanelErrorBoundary>
          </div>
        )}
      </main>
    </div>
  );
}
