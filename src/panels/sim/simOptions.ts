// SIMULATE options shared by its panels (Simulator, the maps' start flag): saved under
// `sim.options`, so every panel (and every screen showing one) edits the same values.
import { useEffect } from "react";
import { t } from "@lingui/core/macro";
import { getSetting, setSetting, useSetting } from "../../core/settings";
import { wrapLon } from "../../mission/greatCircle";
import type { SitlChannel, SitlOptions, SitlVehicle } from "../../core/types";

// Labels are getters: `t` runs where they are shown, in the language of the moment. QuadPlane is
// ArduPilot's name for it.
export const VEHICLES: { id: SitlVehicle; label: string; icon: "plane" | "vtol" | "copter" | "heli" | "rover" | "boat" }[] = [
  {
    id: "plane",
    get label() {
      return t({ message: "Plane", context: "ArduPilot vehicle type" });
    },
    icon: "plane",
  },
  { id: "quadPlane", label: "QuadPlane", icon: "vtol" },
  {
    id: "copter",
    get label() {
      return t({ message: "Copter", context: "ArduPilot vehicle type" });
    },
    icon: "copter",
  },
  {
    id: "heli",
    get label() {
      return t({ message: "Heli", context: "ArduPilot vehicle type: helicopter" });
    },
    icon: "heli",
  },
  {
    id: "rover",
    get label() {
      return t({ message: "Rover", context: "ArduPilot vehicle type" });
    },
    icon: "rover",
  },
  {
    id: "boat",
    get label() {
      return t({ message: "Boat", context: "ArduPilot vehicle type" });
    },
    icon: "boat",
  },
];

export const CHANNELS: { id: SitlChannel; label: string }[] = [
  {
    id: "stable",
    get label() {
      return t`Stable (latest release)`;
    },
  },
  {
    id: "beta",
    get label() {
      return t({ message: "Beta", context: "ArduPilot release channel" });
    },
  },
  {
    id: "latest",
    get label() {
      return t`Latest (development)`;
    },
  },
];

export type SimOptions = Omit<SitlOptions, "update">;

export const SIM_OPTIONS_KEY = "sim.options";

// Default start location: the former Meigs Field, Chicago (ArduPilot's own default is Canberra
// Model Aircraft Club; options still saved with that exact spot are moved here, see below).
export const MEIGS_FIELD = { lat: 41.85943, lon: -87.608687, alt: 181 }; // alt: field elevation (593 ft)
const OLD_DEFAULT_HOME = { lat: -35.363261, lon: 149.16523 };
const DEFAULTS: SimOptions = {
  vehicle: "plane",
  channel: "stable",
  homeLat: MEIGS_FIELD.lat,
  homeLon: MEIGS_FIELD.lon,
  homeAlt: MEIGS_FIELD.alt,
  heading: 0,
  speedup: 1,
  wipe: false,
  customBinary: null,
  paramsFile: null,
  extraArgs: "",
  frame: null,
};

/** What the RealFlight button adds: SITL flies RealFlight's physics through its RealFlight Link
 *  (FlightAxis), on this PC until the user types another PC's IP address. */
export const REALFLIGHT_ARGS = "--model flightaxis:127.0.0.1";

// A `-M` / `--model` argument (as Rust's `model_arg` reads them): -Mx, -M x, --model x, --model=x.
const MODEL_ARG = /(?:^|\s)(?:--model(?:=|\s+)|-M\s*)("[^"]*"|\S+)/g;

/** The RealFlight PC's address when the extra arguments fly RealFlight's physics, else null. */
export function realFlightHost(extraArgs: string): string | null {
  const models = [...extraArgs.matchAll(MODEL_ARG)];
  const model = models.at(-1)?.[1].replace(/"/g, "");
  const m = model?.match(/^flightaxis(?::(.+))?$/);
  return m ? (m[1] ?? "127.0.0.1") : null;
}

/** The extra arguments with RealFlight's model in place of any other model; unchanged when
 *  they already use RealFlight (keeping the address typed). */
export function withRealFlight(extraArgs: string): string {
  if (realFlightHost(extraArgs) !== null) return extraArgs;
  const rest = extraArgs.replace(MODEL_ARG, " ").replace(/\s+/g, " ").trim();
  return rest ? `${rest} ${REALFLIGHT_ARGS}` : REALFLIGHT_ARGS;
}

let migrated = false;

/** The saved options and a `set(patch)` that merges into the latest saved value (safe from map
 *  event handlers created once). */
export function useSimOptions(): [SimOptions, (patch: Partial<SimOptions>) => void] {
  const [opts] = useSetting<SimOptions>(SIM_OPTIONS_KEY, DEFAULTS);
  // Options saved while the default was Canberra (never moved by the user): use the new default.
  useEffect(() => {
    if (migrated) return;
    migrated = true;
    const o = getSetting<SimOptions>(SIM_OPTIONS_KEY, DEFAULTS);
    if (Math.abs(o.homeLat - OLD_DEFAULT_HOME.lat) < 1e-6 && Math.abs(o.homeLon - OLD_DEFAULT_HOME.lon) < 1e-6) {
      setSetting(SIM_OPTIONS_KEY, { ...o, homeLat: MEIGS_FIELD.lat, homeLon: MEIGS_FIELD.lon, homeAlt: MEIGS_FIELD.alt });
    }
  }, []);
  return [opts, setSimOptions];
}

/** The options as saved now (not a render's). */
export const getSimOptions = () => getSetting<SimOptions>(SIM_OPTIONS_KEY, DEFAULTS);

export function setSimOptions(patch: Partial<SimOptions>) {
  setSetting(SIM_OPTIONS_KEY, { ...getSimOptions(), ...patch });
}

/** Moves the start: a new spot takes its ground altitude from terrain. */
export function setSimStart(lat: number, lon: number) {
  setSimOptions({ homeLat: lat, homeLon: wrapLon(lon), homeAlt: null });
}
