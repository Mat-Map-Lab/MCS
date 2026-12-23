// The recovery page (recovery.html): what the main window shows when MCS's own page keeps crashing
// (src-tauri/src/page_crash.rs). Rust still has the link, so the vehicle's data goes on here.
//
// Keep it small and apart from what may have crashed: no maps, WebGL, canvas, dock layout, plugins or
// plan. It imports from src/core/ and a few plain pieces of src/shell/ only (recovery.test.tsx).
import ReactDOM from "react-dom/client";
import "../styles.css";
import { api } from "../core/api";
import { startLanguage } from "../core/i18n";
import { startTelemetry } from "../core/telemetry";
import { startTheme } from "../core/theme";
import { RecoveryPage } from "./RecoveryPage";

startTheme();
startTelemetry().catch((e) => console.error("telemetry listener failed", e));
const crash = api.takePageCrash().catch(() => null);
// The language is worth a short wait, never a blank page.
const language = Promise.race([startLanguage(), new Promise((r) => setTimeout(r, 2000))]);

void Promise.all([crash, language]).then(([c]) => {
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(<RecoveryPage crash={c} openMcs={() => location.replace("/")} />);
});
