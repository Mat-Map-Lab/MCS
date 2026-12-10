// LAYOUT screen: customize how things look. A list of customizable items on the left (the HUD
// today; other panels and screens can be added here as entries) and its editor on the right.
// Loaded with import() the first time LAYOUT is shown (App.tsx), not at startup.
// The note after a profile was applied is shown from App.tsx (this isn't loaded at startup).
import { Suspense, lazy } from "react";
import { useSetting } from "../core/settings";
import { HudLayoutEditor } from "../layout/HudLayoutEditor";
import { ActionsLayoutEditor } from "../layout/ActionsLayoutEditor";
import { ConfirmationsEditor } from "../layout/ConfirmationsEditor";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import "../layout/layout.css";

// Not needed at startup: loaded when the page is first opened.
const ProfilesEditor = lazy(() => import("../layout/ProfilesEditor").then((m) => ({ default: m.ProfilesEditor })));
const AdsbEditor = lazy(() => import("../layout/AdsbEditor").then((m) => ({ default: m.AdsbEditor })));

interface LayoutItem {
  id: string;
  label: string;
  description: string;
  editor?: () => React.ReactElement;
}

const ITEMS: LayoutItem[] = [
  { id: "hud", label: "AHRS / HUD", description: "Move, resize, show or hide the HUD's elements", editor: HudLayoutEditor },
  { id: "actions", label: "Actions tab", description: "The tab's button grid (lockable); how its buttons confirm", editor: ActionsLayoutEditor },
  { id: "confirm", label: "Confirmations", description: "How every risky button asks: click twice, hold, window…", editor: ConfirmationsEditor },
  { id: "adsb", label: "ADS-B traffic", description: "Aircraft on the Flight Map: on / off, icons, range, altitude, types", editor: () => <AdsbEditor /> },
  { id: "profiles", label: "Profiles", description: "Save, load, import and export your whole setup (or parts of it)", editor: () => <ProfilesEditor /> },
];

export function LayoutView() {
  const [current, setCurrent] = useSetting<string>("layout.item", "hud");
  const item = ITEMS.find((i) => i.id === current) ?? ITEMS[0];
  const Editor = item.editor;
  return (
    <div className="layout-screen">
      <nav className="layout-nav">
        <div className="layout-nav-title">Customize</div>
        {ITEMS.map((i) => (
          <button key={i.id} className={`layout-nav-item ${i.id === item.id ? "active" : ""}`} onClick={() => setCurrent(i.id)}>
            <span className="layout-nav-label">{i.label}</span>
            <span className="layout-nav-desc">{i.description}</span>
          </button>
        ))}
        <div className="layout-nav-note">More panels will be customizable here.</div>
      </nav>
      <section className="layout-body">
        {Editor ? (
          <PanelErrorBoundary name={item.label} key={item.id}>
            <Suspense fallback={<div className="panel-empty">Loading…</div>}>
              <Editor />
            </Suspense>
          </PanelErrorBoundary>
        ) : null}
      </section>
    </div>
  );
}
