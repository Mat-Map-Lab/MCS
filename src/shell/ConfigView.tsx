// CONFIG screen: a list of configuration pages on the left (like Mission Planner's Config tab)
// and the chosen page on the right. Pages are added as entries in PAGES.
import { FullParamTree } from "../config/FullParamTree";
import { ParamGroupsPanel } from "../config/ParamGroupsPanel";
import { PlannerSettings } from "../config/PlannerSettings";
import { useSetting } from "../core/settings";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

interface ConfigPage {
  id: string;
  label: string;
  description: string;
  page: () => React.ReactElement;
}

const PAGES: ConfigPage[] = [
  { id: "params", label: "Full Parameter Tree", description: "Every parameter, grouped by prefix", page: FullParamTree },
  { id: "paramGroups", label: "Param Groups", description: "Your own parameter groups, to tune together", page: ParamGroupsPanel },
  { id: "planner", label: "Planner", description: "MCS settings: display units", page: PlannerSettings },
];

export function ConfigView() {
  const [current, setCurrent] = useSetting<string>("config.page", "params");
  const page = PAGES.find((p) => p.id === current) ?? PAGES[0];
  const Page = page.page;
  return (
    <div className="layout-screen">
      <nav className="layout-nav">
        <div className="layout-nav-title">Config</div>
        {PAGES.map((p) => (
          <button key={p.id} className={`layout-nav-item ${p.id === page.id ? "active" : ""}`} onClick={() => setCurrent(p.id)}>
            <span className="layout-nav-label">{p.label}</span>
            <span className="layout-nav-desc">{p.description}</span>
          </button>
        ))}
      </nav>
      <section className="layout-body">
        <PanelErrorBoundary name={page.label} key={page.id}>
          <Page />
        </PanelErrorBoundary>
      </section>
    </div>
  );
}
