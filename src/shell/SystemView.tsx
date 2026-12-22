// SETTINGS screen: this program on this PC, never the vehicle's own setup (that is VEHICLE,
// VehicleView): your buttons and logic functions, how the HUD and the Actions tab look, sharing
// the link, plugins and settings. Pages are entries in ALL, shown by SetupScreen.
import { lazyRetry } from "../core/lazyRetry";
import { PLANNER, WEB } from "../core/platform";
import { useSetting } from "../core/settings";
import { ConfirmationsEditor } from "../layout/ConfirmationsEditor"; // Buttons & Switches uses it too
import { ButtonsSwitches } from "../system/ButtonsSwitches";
import { GcsRelay } from "../system/GcsRelay";
import { LogicFunctions } from "../system/LogicFunctions";
import { OnlineServices } from "../system/OnlineServices";
import { PluginsSettings } from "../system/PluginsSettings";
import { SystemSettings } from "../system/SystemSettings";
import { type SetupGroup, type SetupPage, SetupScreen } from "./SetupScreen";
import "../layout/layout.css";

// The editors of how things look: loaded when first opened.
const loading = <div className="panel-empty">Loading…</div>;
const HudLayoutEditor = lazyRetry(() => import("../layout/HudLayoutEditor").then((m) => m.HudLayoutEditor), loading).component;
const ActionsLayoutEditor = lazyRetry(() => import("../layout/ActionsLayoutEditor").then((m) => m.ActionsLayoutEditor), loading).component;
const ProfilesEditor = lazyRetry(() => import("../layout/ProfilesEditor").then((m) => m.ProfilesEditor), loading).component;
const AdsbEditor = lazyRetry(() => import("../layout/AdsbEditor").then((m) => m.AdsbEditor), loading).component;
const RtkInject = lazyRetry(() => import("../system/RtkInject").then((m) => m.RtkInject), loading).component;

interface McsPage extends SetupPage {
  /** Not in the web planner. "pc": it runs on the PC (logic engine, relay, network, plugins), so
   *  the web demo lists it, marked and not opened; "vehicle": about flying, the demo has it. */
  needs?: "pc" | "vehicle";
}

const ALL: { label: string; pages: McsPage[] }[] = [
  {
    label: "Controls",
    pages: [
      {
        id: "controls",
        label: "Buttons & Switches",
        description: "Your own buttons and switches: modes, commands, reboot…",
        page: ButtonsSwitches,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "logic",
        label: "Logic Functions",
        description: "When … then …: HUD text, speech, sounds, commands",
        keywords: "automation rules conditions",
        page: LogicFunctions,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "actions",
        label: "Actions tab",
        description: "The tab's button grid (lockable); how its buttons confirm",
        keywords: "layout tiles presets",
        page: () => <ActionsLayoutEditor />,
        ownTitle: true,
        needs: "vehicle",
      },
      {
        id: "confirm",
        label: "Confirmations",
        description: "How every risky button asks: click twice, hold, window…",
        page: ConfirmationsEditor,
        ownTitle: true,
        needs: "vehicle",
      },
    ],
  },
  {
    label: "Display",
    pages: [
      {
        id: "hud",
        label: "AHRS / HUD",
        description: "Move, resize, show or hide the HUD's elements",
        keywords: "layout horizon tapes airspeed altitude user items",
        page: () => <HudLayoutEditor />,
        needs: "vehicle",
      },
      {
        id: "adsb",
        label: "ADS-B traffic",
        description: "Aircraft on the Flight Map: on / off, icons, range, altitude, types",
        page: () => <AdsbEditor />,
        ownTitle: true,
        needs: "vehicle",
      },
    ],
  },
  {
    label: "Connections",
    pages: [
      {
        id: "relay",
        label: "GCS Relay",
        description: "Share the vehicle link with other ground stations, with or without control",
        keywords: "forward udp tcp serial",
        page: GcsRelay,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "rtk",
        label: "RTK / GPS Inject",
        description: "Corrections for the vehicle's RTK GPS: a base GPS (survey-in), an NTRIP caster, TCP or UDP",
        keywords: "rtcm ntrip base station survey in gps inject dgps caster mountpoint u-blox f9p m8p",
        page: () => <RtkInject />,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "net",
        label: "Online services",
        description: "Online, mirrors only or offline; each outside service, its mirror and what was sent",
        keywords: "internet network proxy tile servers maps terrain downloads parameter dictionaries",
        page: OnlineServices,
        ownTitle: true,
        needs: "pc",
      },
    ],
  },
  {
    label: "Program",
    pages: [
      {
        id: "settings",
        label: "General",
        description: "Units, map and terrain data, connection, logs, spoken alerts, theme",
        keywords:
          "settings colors position format coordinates utm mgrs gcs id data folder telemetry logs recording spoken alerts voice speech sleep reconnect caution distance",
        page: SystemSettings,
        ownTitle: true,
      },
      {
        id: "profiles",
        label: "Profiles",
        description: "Save, load, import and export your whole setup (or parts of it)",
        keywords: "backup presets share",
        page: () => <ProfilesEditor />,
        ownTitle: true,
        needs: "vehicle",
      },
      {
        id: "plugins",
        label: "Plugins",
        description: "Programs that add to MCS: add their folder, set them up, run them",
        keywords: "extensions python",
        page: PluginsSettings,
        needs: "pc",
      },
    ],
  },
];

/** The web planner has Settings only (units, positions, theme). The web demo lists every page so
 *  they are seen, the ones that need the PC marked and not opened. */
const GROUPS: SetupGroup[] = ALL.map((g) => ({
  label: g.label,
  pages: g.pages.filter((p) => !PLANNER || !p.needs).map((p) => (WEB && p.needs === "pc" ? { ...p, closed: true, notInDemo: true } : p)),
})).filter((g) => g.pages.length);

export function SystemView() {
  const [current, setCurrent] = useSetting<string>("system.page", WEB ? "settings" : "controls");
  return (
    <SetupScreen
      kind="mcs"
      title="Settings"
      subject={WEB ? "This program, not the vehicle" : "This program on this PC, not the vehicle"}
      groups={GROUPS}
      current={current}
      onSelect={setCurrent}
    />
  );
}
