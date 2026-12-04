// SETUP screen: setting up the vehicle's hardware (Mission Planner's Initial Setup). A list of
// pages on the left and the chosen page on the right, like CONFIG; pages are entries in PAGES.
import { Suspense, lazy } from "react";
import { useSetting } from "../core/settings";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

// Not needed at startup: loaded when the page is first opened.
const ServoOutput = lazy(() => import("../setup/ServoOutput").then((m) => ({ default: m.ServoOutput })));

interface SetupPage {
  id: string;
  label: string;
  description: string;
  page: () => React.ReactElement;
}

const PAGES: SetupPage[] = [
  { id: "servo", label: "Servo Output", description: "Each output's function, reverse, min / trim / max, live position", page: () => <ServoOutput /> },
];

export function SetupView() {
  const [current, setCurrent] = useSetting<string>("setup.page", "servo");
  const page = PAGES.find((p) => p.id === current) ?? PAGES[0];
  const Page = page.page;
  return (
    <div className="layout-screen">
      <nav className="layout-nav">
        <div className="layout-nav-title">Setup</div>
        {PAGES.map((p) => (
          <button key={p.id} className={`layout-nav-item ${p.id === page.id ? "active" : ""}`} onClick={() => setCurrent(p.id)}>
            <span className="layout-nav-label">{p.label}</span>
            <span className="layout-nav-desc">{p.description}</span>
          </button>
        ))}
      </nav>
      <section className="layout-body">
        <PanelErrorBoundary name={page.label} key={page.id}>
          <Suspense fallback={<div className="panel-empty">Loading…</div>}>
            <Page />
          </Suspense>
        </PanelErrorBoundary>
      </section>
    </div>
  );
}
