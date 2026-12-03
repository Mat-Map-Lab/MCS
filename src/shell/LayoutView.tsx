// LAYOUT screen: customise how things look. A list of customisable items on the left (the HUD
// today; other panels and screens can be added here as entries) and its editor on the right.
import { useSetting } from "../core/settings";
import { HudLayoutEditor } from "../layout/HudLayoutEditor";
import { ActionsLayoutEditor } from "../layout/ActionsLayoutEditor";
import { ConfirmationsEditor } from "../layout/ConfirmationsEditor";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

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
];

export function LayoutView() {
  const [current, setCurrent] = useSetting<string>("layout.item", "hud");
  const item = ITEMS.find((i) => i.id === current) ?? ITEMS[0];
  const Editor = item.editor;
  return (
    <div className="layout-screen">
      <nav className="layout-nav">
        <div className="layout-nav-title">Customise</div>
        {ITEMS.map((i) => (
          <button key={i.id} className={`layout-nav-item ${i.id === item.id ? "active" : ""}`} onClick={() => setCurrent(i.id)}>
            <span className="layout-nav-label">{i.label}</span>
            <span className="layout-nav-desc">{i.description}</span>
          </button>
        ))}
        <div className="layout-nav-note">More panels will be customisable here.</div>
      </nav>
      <section className="layout-body">
        {Editor ? (
          <PanelErrorBoundary name={item.label} key={item.id}>
            <Editor />
          </PanelErrorBoundary>
        ) : null}
      </section>
    </div>
  );
}
