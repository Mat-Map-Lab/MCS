import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./shell/App";
import { startTelemetry } from "./core/telemetry";
import { loadCatalogue } from "./mission/catalogue";
import { startVehicleMission } from "./mission/vehicleMission";
import { startSitlEvents } from "./sim/sitlStore";
import { startParams } from "./config/paramStore";
import "./styles.css";

startTelemetry().catch((e) => console.error("telemetry listener failed", e));
startVehicleMission().catch((e) => console.error("mission listener failed", e));
startSitlEvents().catch((e) => console.error("sitl listener failed", e));
startParams().catch((e) => console.error("parameter listener failed", e));
loadCatalogue().catch((e) => console.error("mission catalogue failed", e));

// Last-resort logging so an unexpected error is visible instead of silently breaking a panel.
window.addEventListener("error", (e) => console.error("Unhandled error", e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => console.error("Unhandled promise rejection", e.reason));

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
