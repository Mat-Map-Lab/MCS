import "./core/startupMark"; // first: marks when the UI's modules start loading
import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./shell/App";
import { startTelemetry } from "./core/telemetry";
import { loadCatalogue } from "./mission/catalogue";
import { startVehicleMission } from "./mission/vehicleMission";
import { startSitlEvents } from "./sim/sitlStore";
import { startParams } from "./config/paramStore";
import { applyDataDir } from "./core/dataDir";
import { startLogic } from "./logic/engine";
import "./styles.css";
import { startTheme } from "./core/theme";
import { startupMark } from "./core/startup";

startupMark("ui:modules-loaded");

// The saved colour theme, before anything is drawn (no flash of the default colours).
startTheme();

startTelemetry().catch((e) => console.error("telemetry listener failed", e));
startVehicleMission().catch((e) => console.error("mission listener failed", e));
startSitlEvents().catch((e) => console.error("sitl listener failed", e));
startParams().catch((e) => console.error("parameter listener failed", e));
loadCatalogue().catch((e) => console.error("mission catalogue failed", e));
startLogic();

// Last-resort logging so an unexpected error is visible instead of silently breaking a panel.
window.addEventListener("error", (e) => console.error("Unhandled error", e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => console.error("Unhandled promise rejection", e.reason));

// The data folder (map tiles + terrain, CONFIG > System) is set before any map asks for a tile.
// It is a quick call; the timeout only guards against a folder on a drive that doesn't answer.
const dataDirReady = applyDataDir().catch((e) => console.error("data folder setting failed", e));
Promise.race([dataDirReady, new Promise((r) => setTimeout(r, 2000))]).then(() => {
  startupMark("ui:render-start");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
});
