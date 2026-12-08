// CONFIG screen: a list of configuration pages on the left (like Mission Planner's Config tab)
// and the chosen page on the right. Pages are added as entries in PAGES (and imported above).
import { ButtonsSwitches } from "../config/ButtonsSwitches";
import { FullParamTree } from "../config/FullParamTree";
import { LogicFunctions } from "../config/LogicFunctions";
import { ParamGroupsPanel } from "../config/ParamGroupsPanel";
import { PluginsSettings } from "../config/PluginsSettings";
import { SystemSettings } from "../config/SystemSettings";
import { VehicleFiles } from "../config/VehicleFiles";
import { WEB } from "../core/platform";
import { useSetting } from "../core/settings";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

interface ConfigPage {
  id: string;
  label: string;
  description: string;
  page: () => React.ReactElement;
}

const ALL_PAGES: ConfigPage[] = [
  { id: "params", label: "Full Parameter Tree", description: "Every parameter, grouped by prefix", page: FullParamTree },
  { id: "paramGroups", label: "Param Groups", description: "Your own parameter groups, to tune together", page: ParamGroupsPanel },
  { id: "ftp", label: "MAVFTP", description: "Files on the vehicle: logs, scripts, system reports", page: VehicleFiles },
  { id: "controls", label: "Buttons & Switches", description: "Your own buttons and switches: modes, commands, reboot…", page: ButtonsSwitches },
  { id: "logic", label: "Logic Functions", description: "When … then …: HUD text, speech, sounds, commands", page: LogicFunctions },
  { id: "plugins", label: "Plugins", description: "Programs that add to MCS: add their folder, set them up, run them", page: PluginsSettings },
  { id: "system", label: "System", description: "MCS settings: units, map and terrain data, theme", page: SystemSettings },
];

/** The web planner has System only (units, positions, theme): the others need a vehicle or the PC. */
const PAGES = WEB ? ALL_PAGES.filter((p) => p.id === "system") : ALL_PAGES;

/** Old page ids still saved in `config.page`. */
const PAGE_ALIASES: Record<string, string> = { planner: "system" };

export function ConfigView() {
  const [current, setCurrent] = useSetting<string>("config.page", "params");
  const id = PAGE_ALIASES[current] ?? current;
  const page = PAGES.find((p) => p.id === id) ?? PAGES[0];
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
