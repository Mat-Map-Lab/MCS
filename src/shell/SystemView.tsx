// SETTINGS screen: this program on this PC, never the vehicle's own setup (that is VEHICLE,
// VehicleView): your buttons and logic functions, how the HUD and the Actions tab look, sharing
// the link, plugins and settings. Pages are entries in ALL, shown by SetupScreen.
import { useMemo } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
const loading = (
  <div className="panel-empty">
    <Trans>Loading…</Trans>
  </div>
);
const HudLayoutEditor = lazyRetry(() => import("../layout/HudLayoutEditor").then((m) => m.HudLayoutEditor), loading).component;
const ActionsLayoutEditor = lazyRetry(() => import("../layout/ActionsLayoutEditor").then((m) => m.ActionsLayoutEditor), loading).component;
const ProfilesEditor = lazyRetry(() => import("../layout/ProfilesEditor").then((m) => m.ProfilesEditor), loading).component;
const AdsbEditor = lazyRetry(() => import("../layout/AdsbEditor").then((m) => m.AdsbEditor), loading).component;
const VideoStreams = lazyRetry(() => import("../system/VideoStreams").then((m) => m.VideoStreams), loading).component;
const RtkInject = lazyRetry(() => import("../system/RtkInject").then((m) => m.RtkInject), loading).component;

interface McsPage extends SetupPage {
  /** Not in the web planner. "pc": it runs on the PC (logic engine, relay, network, plugins), so
   *  the web demo lists it, marked and not opened; "vehicle": about flying, the demo has it. */
  needs?: "pc" | "vehicle";
}

// A function: `t` runs when the screen is drawn, in the language of the moment.
const all = (): { label: string; pages: McsPage[] }[] => [
  {
    label: t`Controls`,
    pages: [
      {
        id: "controls",
        label: t`Buttons & Switches`,
        description: t`Your own buttons and switches: modes, commands, reboot…`,
        page: ButtonsSwitches,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "logic",
        label: t`Logic Functions`,
        description: t`When … then …: HUD text, speech, sounds, commands`,
        keywords: t({ message: "automation rules conditions", comment: "search words for Find (not shown)" }),
        page: LogicFunctions,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "actions",
        label: t`Actions tab`,
        description: t`The tab's button grid (lockable); how its buttons confirm`,
        keywords: t({ message: "layout tiles presets", comment: "search words for Find (not shown)" }),
        page: () => <ActionsLayoutEditor />,
        ownTitle: true,
        needs: "vehicle",
      },
      {
        id: "confirm",
        label: t`Confirmations`,
        description: t`How every risky button asks: click twice, hold, window…`,
        page: ConfirmationsEditor,
        ownTitle: true,
        needs: "vehicle",
      },
    ],
  },
  {
    label: t`Display`,
    pages: [
      {
        id: "hud",
        label: t`AHRS / HUD`,
        description: t`Move, resize, show or hide the HUD's elements`,
        keywords: t({ message: "layout horizon tapes airspeed altitude user items", comment: "search words for Find (not shown)" }),
        page: () => <HudLayoutEditor />,
        needs: "vehicle",
      },
      {
        id: "adsb",
        label: t`ADS-B traffic`,
        description: t`Aircraft on the Flight Map: on / off, icons, range, altitude, types`,
        page: () => <AdsbEditor />,
        ownTitle: true,
        needs: "vehicle",
      },
    ],
  },
  {
    label: t`Connections`,
    pages: [
      {
        id: "relay",
        label: t`GCS Relay`,
        description: t`Share the vehicle link with other ground stations, with or without control`,
        keywords: t({ message: "forward udp tcp serial", comment: "search words for Find (not shown)" }),
        page: GcsRelay,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "rtk",
        label: t`RTK / GPS Inject`,
        description: t`Corrections for the vehicle's RTK GPS: a base GPS (survey-in), an NTRIP caster, TCP or UDP`,
        keywords: t({
          message: "rtcm ntrip base station survey in gps inject dgps caster mountpoint u-blox f9p m8p",
          comment: "search words for Find (not shown)",
        }),
        page: () => <RtkInject />,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "video",
        label: t`Video streams`,
        description: t`Cameras, web and UDP streams and capture devices for the Video panel and the HUD`,
        keywords: t({ message: "rtsp camera webcam hdmi capture hls mjpeg webrtc udp rtp gstreamer fpv gimbal", comment: "search words for Find (not shown)" }),
        page: () => <VideoStreams />,
        ownTitle: true,
        needs: "pc",
      },
      {
        id: "net",
        label: t`Online services`,
        description: t`Online, mirrors only or offline; each outside service, its mirror and what was sent`,
        keywords: t({
          message: "internet network proxy tile servers maps terrain downloads parameter dictionaries",
          comment: "search words for Find (not shown)",
        }),
        page: OnlineServices,
        ownTitle: true,
        needs: "pc",
      },
    ],
  },
  {
    label: t`Program`,
    pages: [
      {
        id: "settings",
        label: t`General`,
        description: t`Units, map and terrain data, connection, logs, spoken alerts, theme`,
        keywords: t({
          message:
            "settings colors position format coordinates utm mgrs gcs id data folder telemetry logs recording spoken alerts voice speech sleep reconnect caution distance",
          comment: "search words for Find (not shown)",
        }),
        page: SystemSettings,
        ownTitle: true,
      },
      {
        id: "profiles",
        label: t`Profiles`,
        description: t`Save, load, import and export your whole setup (or parts of it)`,
        keywords: t({ message: "backup presets share", comment: "search words for Find (not shown)" }),
        page: () => <ProfilesEditor />,
        ownTitle: true,
        needs: "vehicle",
      },
      {
        id: "plugins",
        label: t`Plugins`,
        description: t`Programs that add to MCS: add their folder, set them up, run them`,
        keywords: t({ message: "extensions python", comment: "search words for Find (not shown)" }),
        page: PluginsSettings,
        needs: "pc",
      },
    ],
  },
];

/** The web planner has Settings only (units, positions, theme). The web demo lists every page so
 *  they are seen, the ones that need the PC marked and not opened. */
const groups = (): SetupGroup[] =>
  all()
    .map((g) => ({
      label: g.label,
      pages: g.pages.filter((p) => !PLANNER || !p.needs).map((p) => (WEB && p.needs === "pc" ? { ...p, closed: true, notInDemo: true } : p)),
    }))
    .filter((g) => g.pages.length);

export function SystemView() {
  const [current, setCurrent] = useSetting<string>("system.page", WEB ? "settings" : "controls");
  // Built once per language (main.tsx LocaleRoot draws the UI again on a change).
  const pageGroups = useMemo(groups, []);
  return (
    <SetupScreen
      kind="mcs"
      title={t`Settings`}
      subject={WEB ? t`This program, not the vehicle` : t`This program on this PC, not the vehicle`}
      groups={pageGroups}
      current={current}
      onSelect={setCurrent}
    />
  );
}
