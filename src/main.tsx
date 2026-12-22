import "./core/startupMark"; // first: marks when the UI's modules start loading
import React from "react";
import ReactDOM from "react-dom/client";
import { Trans } from "@lingui/react/macro";
import { App } from "./shell/App";
import { startTelemetry } from "./core/telemetry";
import { loadCatalog } from "./mission/catalog";
import { startVehicleMission } from "./mission/vehicleMission";
import { startPlanAutosave } from "./mission/planAutosave";
import { startSitlEvents } from "./sim/sitlStore";
import { startParams } from "./vehicle/paramStore";
import { startGcsFailsafeReports } from "./vehicle/gcsFailsafeReports";
import { startFallbackReads } from "./mission/fallbacks";
import { startTerrainOffWatch } from "./mission/terrainOff";
import { savedOnlineApplied } from "./core/mapOnline";
import { startNetwork } from "./core/network";
import { installLinkGuard } from "./core/externalLinks";
import { applyDataDir } from "./core/dataDir";
import { applyTerrainSettings } from "./core/terrainSource";
import { applyTerrainMemory } from "./core/terrainMemory";
import { applyCustomServers } from "./panels/map/customTiles";
import { applyCommercialTiles } from "./panels/map/tilePolicy";
import { startLogic } from "./logic/engine";
import { startSpokenAlerts } from "./core/spokenAlerts";
import { startJoystickEvents } from "./joystick/joystick";
import { startPluginServices } from "./plugins/pluginServices";
import { applyAutoReconnect } from "./core/autoReconnect";
import { applyGcsSysid } from "./core/gcsSysid";
import { applyRelay } from "./core/relay";
import { applyKeepAwake } from "./core/keepAwake";
import { applyLogicPause, applyTlogRecording, startTlog } from "./core/tlog";
import "./styles.css";
import { startTheme } from "./core/theme";
import { startupMark } from "./core/startup";
import { api } from "./core/api";
import { PHONE, PLANNER, REMOTE, WEB } from "./core/platform";
import { installLongPress } from "./shell/longPress";
import { installEditMenu } from "./shell/editMenu";
import { PanelErrorBoundary } from "./shell/PanelErrorBoundary";
import { startLanguage, useLocale } from "./core/i18n";

/** The whole UI drawn again when the language changes (src/core/i18n.ts): text that `t` gave a
 *  plain function, or a memoized component, changes too. */
function LocaleRoot({ children }: { children: React.ReactNode }) {
  return <React.Fragment key={useLocale()}>{children}</React.Fragment>;
}

// The web planner on a phone has its own shell (PLAN without the dock workspaces' layout); its
// code is loaded only there. If that load fails (a dropped mobile connection) or the shell
// crashes, it says so with a Reload button instead of a blank page (React.lazy keeps a failed
// load, so reloading the page is the retry).
const PhoneApp = React.lazy(() => import("./web/PhoneApp").then((m) => ({ default: m.PhoneApp })));
const phoneError = (e: Error) => (
  <div className="panel-error">
    <div className="panel-error-title">
      <Trans>The planner couldn't load</Trans>
    </div>
    <div className="muted">{e.message}</div>
    <button className="big" onClick={() => location.reload()}>
      <Trans>Reload</Trans>
    </button>
  </div>
);

/** While the phone shell downloads; a Reload after a few seconds, for a download that stalls. */
function PhoneLoading() {
  const [slow, setSlow] = React.useState(false);
  React.useEffect(() => {
    const t = setTimeout(() => setSlow(true), 8000);
    return () => clearTimeout(t);
  }, []);
  return (
    <div className="panel-empty">
      <div>
        <Trans>Loading…</Trans>
      </div>
      {slow && (
        <button className="big" onClick={() => location.reload()}>
          <Trans>Reload</Trans>
        </button>
      )}
    </div>
  );
}

startupMark("ui:modules-loaded");

// The saved color theme, before anything is drawn (no flash of the default colors).
startTheme();
// The saved language: its catalog loads (import()) before the first render, below.
const languageReady = startLanguage();

loadCatalog().catch((e) => console.error("mission catalog failed", e));
// The plan as it was left (mission, fence, rally, surveys, overlays), then kept after each change.
void startPlanAutosave();
// Online mode (RFC #148): the status and questions from Rust; the old UI settings handed over once
// (before the maps ask for a tile: mapsReady below); outside links not opened while offline.
if (!WEB) {
  startNetwork();
  void savedOnlineApplied();
  installLinkGuard(window);
}
// The web planner (src/core/platform.ts) has no vehicle, simulator, logic engine or plugins; the
// web demo has a pretend vehicle, which its SIMULATE screen runs (src/demo/), but nothing else
// that runs on the PC.
// Done once the telemetry listeners are on and the link status has been read.
let telemetryStarted: Promise<void> = Promise.resolve();
if (!PLANNER) {
  telemetryStarted = startTelemetry().catch((e) => console.error("telemetry listener failed", e));
  startSitlEvents().catch((e) => console.error("sitl listener failed", e));
  startVehicleMission().catch((e) => console.error("mission listener failed", e));
  startParams().catch((e) => console.error("parameter listener failed", e));
  startGcsFailsafeReports().catch((e) => console.error("GCS failsafe listener failed", e));
  startFallbackReads();
  startTerrainOffWatch();
}
if (!WEB) {
  // WebView2's own right-click menu is off (lib.rs): text fields get MCS's Cut / Copy / Paste.
  installEditMenu(window);
  startLogic();
  // The Joystick panel: Rust reads the gamepad; the UI gives it the setup and hears when it stops.
  startJoystickEvents().catch(
    (e) => void api.systemLogWrite("error", `Joystick: listening to the joystick failed (its on / off state may not show): ${e}`).catch(() => {}),
  );
  // SYSTEM > Settings > Spoken alerts: armed, mode, battery, failsafes, messages, callouts. After
  // the link status is read, so a log being played back (after a reload) is never read out.
  void telemetryStarted.then(startSpokenAlerts).catch((e) => console.error("spoken alerts listener failed", e));
  // Plugin services' state and drawings (listeners only; services start from Rust or SYSTEM > Plugins).
  startPluginServices();
  // Telemetry logs: what is recorded / played (events).
  startTlog().catch((e) => console.error("telemetry log listener failed", e));
  // MCS's settings on this PC, from where the window keeps them. A web browser on another device
  // (REMOTE) has its own storage: it never sends them, the PC's stay as set there.
  if (!REMOTE) {
    applyAutoReconnect().catch((e) => console.error("reconnect setting failed", e));
    applyGcsSysid().catch((e) => console.error("gcs system id setting failed", e));
    applyKeepAwake().catch((e) => console.error("keep-awake setting failed", e));
    // SYSTEM > GCS Relay: open the saved endpoints (nothing while the relay is off).
    applyRelay().catch((e) => console.error("gcs relay setting failed", e));
    // Whether and where to record telemetry logs.
    applyTlogRecording().catch((e) => console.error("telemetry log setting failed", e));
    applyLogicPause().catch((e) => console.error("logic pause setting failed", e));
  }
}

// In a browser on a touch screen: finger-sized controls, the phone layout's styles (styles.css,
// html.touch / html.phone) and long-press for the right-click menus. The desktop app never.
// Its styles (web/touch.css) load only there, not with the startup CSS; the first render waits for
// them (below), so controls never start desktop-sized.
let touchStyles: Promise<unknown> = Promise.resolve();
if (WEB) {
  const root = document.documentElement;
  const touch = matchMedia("(pointer: coarse)").matches;
  root.classList.toggle("touch", touch);
  root.classList.toggle("phone", PHONE);
  if (touch) touchStyles = import("./web/touch.css").catch((e) => console.error("touch styles failed", e));
  installLongPress(document);
}

// Last-resort logging so an unexpected error is visible instead of silently breaking a panel.
window.addEventListener("error", (e) => console.error("Unhandled error", e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => console.error("Unhandled promise rejection", e.reason));

// The data folder (map tiles + terrain, SYSTEM > Settings), which terrain answers ground heights
// (the same page), the user's tile servers (SYSTEM >
// Online services) and whether
// Google / Bing tiles download are set before any map asks for a tile (a tile refused because
// Rust didn't know yet would not be asked for again). Quick calls; the timeout only guards
// against a folder on a drive that doesn't answer.
// (A web browser on another device uses the PC's, as set there.)
const mapsReady = REMOTE
  ? Promise.resolve()
  : Promise.all([
      applyDataDir().catch((e) => console.error("data folder setting failed", e)),
      applyTerrainSettings().catch((e) => console.error("terrain setting failed", e)),
      applyTerrainMemory().catch((e) => console.error("terrain memory setting failed", e)),
      applyCustomServers().catch((e) => console.error("tile servers setting failed", e)),
      applyCommercialTiles().catch((e) => console.error("Google / Bing setting failed", e)),
    ]);
Promise.race([Promise.all([mapsReady, touchStyles, languageReady]), new Promise((r) => setTimeout(r, 2000))]).then(() => {
  startupMark("ui:render-start");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <LocaleRoot>
        {PHONE ? (
          <PanelErrorBoundary name="Planner" renderError={phoneError}>
            <React.Suspense fallback={<PhoneLoading />}>
              <PhoneApp />
            </React.Suspense>
          </PanelErrorBoundary>
        ) : (
          <App />
        )}
      </LocaleRoot>
    </React.StrictMode>,
  );
});
