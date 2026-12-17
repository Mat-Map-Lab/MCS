// SYSTEM screen: MCS itself on this PC, nothing here talks to the vehicle (that is VEHICLE):
// your buttons and switches, logic functions, plugins and settings. A list of pages on the left
// and the chosen page on the right; pages are entries in PAGES (and imported above).
import { ButtonsSwitches } from "../system/ButtonsSwitches";
import { GcsRelay } from "../system/GcsRelay";
import { LogicFunctions } from "../system/LogicFunctions";
import { OnlineServices } from "../system/OnlineServices";
import { PluginsSettings } from "../system/PluginsSettings";
import { SystemSettings } from "../system/SystemSettings";
import { ON_THE_PC, PLANNER, REMOTE, WEB } from "../core/platform";
import { NOT_IN_DEMO_TITLE, NotInDemoTag } from "./NotInDemo";
import { useSetting } from "../core/settings";
import { PanelErrorBoundary } from "./PanelErrorBoundary";

interface SystemPage {
  id: string;
  label: string;
  description: string;
  page: () => React.ReactElement;
  /** Runs on the PC only (logic engine, relay, network, plugins): not in a browser. */
  desktopOnly?: boolean;
  /** Sets up MCS on the PC: a web browser showing that PC's MCS lists it, not opened (set there). */
  pcOnly?: boolean;
}

const ALL_PAGES: SystemPage[] = [
  {
    id: "controls",
    label: "Buttons & Switches",
    description: "Your own buttons and switches: modes, commands, reboot…",
    page: ButtonsSwitches,
    desktopOnly: true,
    pcOnly: true,
  },
  {
    id: "logic",
    label: "Logic Functions",
    description: "When … then …: HUD text, speech, sounds, commands",
    page: LogicFunctions,
    desktopOnly: true,
    pcOnly: true,
  },
  {
    id: "relay",
    label: "GCS Relay",
    description: "Share the vehicle link with other ground stations, with or without control",
    page: GcsRelay,
    desktopOnly: true,
    pcOnly: true,
  },
  {
    id: "net",
    label: "Online services",
    description: "Online, mirrors only or offline; each outside service, its mirror and what was sent",
    page: OnlineServices,
    desktopOnly: true,
    pcOnly: true,
  },
  {
    id: "plugins",
    label: "Plugins",
    description: "Programs that add to MCS: add their folder, set them up, run them",
    page: PluginsSettings,
    desktopOnly: true,
    pcOnly: true,
  },
  { id: "settings", label: "Settings", description: "MCS settings: units, map and terrain data, theme", page: SystemSettings },
];

/** The web planner has Settings only (units, positions, theme). The web demo lists every page so
 *  they are seen, the desktop-only ones marked and not opened. */
const PAGES = PLANNER ? ALL_PAGES.filter((p) => !p.desktopOnly) : ALL_PAGES;
const unavailable = (p: SystemPage) => (WEB && !!p.desktopOnly) || (REMOTE && !!p.pcOnly);

export function SystemView() {
  const openable = PAGES.filter((p) => !unavailable(p));
  const [current, setCurrent] = useSetting<string>("system.page", openable[0].id);
  const page = openable.find((p) => p.id === current) ?? openable[0];
  const Page = page.page;
  return (
    <div className="layout-screen">
      <nav className="layout-nav">
        <div className="layout-nav-title">System</div>
        {PAGES.map((p) => {
          const off = unavailable(p);
          return (
            <button
              key={p.id}
              className={`layout-nav-item ${p.id === page.id ? "active" : ""}`}
              disabled={off}
              title={off ? (REMOTE ? ON_THE_PC : NOT_IN_DEMO_TITLE) : undefined}
              onClick={() => setCurrent(p.id)}
            >
              <span className="layout-nav-label">{p.label}</span>
              <span className="layout-nav-desc">{p.description}</span>
              {off &&
                (REMOTE ? (
                  <span className="not-in-demo" title={ON_THE_PC}>
                    On the MCS PC
                  </span>
                ) : (
                  <NotInDemoTag />
                ))}
            </button>
          );
        })}
      </nav>
      <section className="layout-body">
        <PanelErrorBoundary name={page.label} key={page.id}>
          <Page />
        </PanelErrorBoundary>
      </section>
    </div>
  );
}
