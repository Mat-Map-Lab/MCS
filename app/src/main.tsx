import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./shell/App";
import { startTelemetry } from "./core/telemetry";
import "./styles.css";

startTelemetry().catch((e) => console.error("telemetry listener failed", e));

// Last-resort logging so an unexpected error is visible instead of silently breaking a panel.
window.addEventListener("error", (e) => console.error("Unhandled error", e.error ?? e.message));
window.addEventListener("unhandledrejection", (e) => console.error("Unhandled promise rejection", e.reason));

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
