// UI profiles: what goes into one, and what an import does, including with profiles made by a
// newer or older MCS (parts, settings, panels, HUD elements, tiles, logic actions it doesn't know).
// Two "computers" are two fresh module sets over a cleared storage.
import { beforeEach, describe, expect, it } from "vitest";
import { act, cond, control, rule, startApp, type App } from "../test/harness";

type ProfileModule = typeof import("./profile");
let app: App;
let P: ProfileModule;

const put = (key: string, v: unknown) => localStorage.setItem(`mcs.${key}`, JSON.stringify(v));
const get = (key: string) => {
  const raw = localStorage.getItem(`mcs.${key}`);
  return raw === null ? undefined : JSON.parse(raw);
};

/** A fresh MCS on this storage (modules read their settings on load). */
async function boot(logic?: NonNullable<Parameters<typeof startApp>[0]>["logic"]) {
  app = await startApp({ logic });
  P = await import("./profile");
}

/** Apply every part of `profile` (or the chosen ones); returns the plan. */
async function importAll(profile: unknown, only?: string[]) {
  const p = P.parseProfile(JSON.stringify(profile));
  const plan = P.planImport(p, new Set(only ?? p.parts.map((x) => x.id)));
  let reloaded = false;
  await P.applyImport(plan, p.name, () => (reloaded = true));
  expect(reloaded).toBe(true);
  return plan;
}

const layout = (...ids: string[]) => ({ grid: {}, panels: Object.fromEntries(ids.map((id) => [id, { id, contentComponent: id.split("~")[0] }])) });

beforeEach(async () => {
  await boot();
});

describe("every setting has a place", () => {
  it("each setting key in the code is in a profile part, a panel's settings, or listed as never in profiles", () => {
    const sources = import.meta.glob(["/src/**/*.{ts,tsx}", "!/src/**/*.test.{ts,tsx}", "!/src/test/**"], {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const keys = new Set<string>();
    for (const text of Object.values(sources)) {
      for (const m of text.matchAll(
        /\b(?:getSetting|useSetting|setSetting|usePanelSetting|usePanelKey|isSettingSaved|subscribeSetting)(?:<[^>()]*>)?\(\s*"([^"]+)"/g,
      ))
        keys.add(m[1]);
      for (const m of text.matchAll(/\bconst [A-Z_]*KEY\s*=\s*"([^"]+)"/g)) if (m[1].includes(".") && !m[1].startsWith("mcs.")) keys.add(m[1]);
    }
    expect(keys.size).toBeGreaterThan(30); // the scan works
    const placed = new Set([...P.CATEGORIES.flatMap((c) => c.keys), ...Object.values(P.PANEL_SETTING_KEYS).flat(), ...P.NOT_IN_PROFILES]);
    // A new setting: add it to a category in profile.ts (or PANEL_SETTING_KEYS / NOT_IN_PROFILES).
    expect([...keys].filter((k) => !placed.has(k)).sort()).toEqual([]);
  });

  it("stored setting names never change: users' settings and exported profiles keep working", () => {
    // Every key MCS has stored a setting under (or a panel's setting, as "<key>@<panel>"), as
    // spelled on users' computers and in their profile files. Never rename or respell one (not
    // even to American English: `params.favourites` stays). A new setting: add its key here.
    // Retiring one: read the old key once into its replacement, then move it to RETIRED below.
    const STORED = [
      "actions.altFrame",
      "actions.bank.hideUsed",
      "actions.grid.v2",
      "actions.presets.v1",
      "adsb.display.v1",
      "antennaLos.v1",
      "confirm.styles.v1",
      "conn.autoReconnect",
      "conn.baud",
      "conn.gcsSysid",
      "conn.host",
      "conn.port",
      "conn.pullParams",
      "conn.tcpPort",
      "conn.udpPort",
      "controls.selected",
      "coords.format.v1",
      "data.dir",
      "debug.inspector.gcs",
      "debug.log.level",
      "linkStats.span",
      "linkStats.trend",
      "linkStats.view",
      "logReview.drawer",
      "logReview.lastDir",
      "logReview.levels",
      "logReview.messages",
      "logReview.mission",
      "logReview.recent",
      "logReview.split",
      "logReview.view",
      "dronecan.checkUpdates",
      "dronecan.options.v1",
      "dronecan.port",
      "dronecan.tab",
      "firmware.bootloaderSource",
      "firmware.release",
      "firmware.source",
      "firmware.vehicle",
      "hud.background",
      "hud.aoaZones.v1",
      "hud.videoCrop",
      "hud.altSource.v1",
      "hud.horizon.v1",
      "hud.layout.v1",
      "hud.preset.active",
      "hud.presets.v1",
      "hud.speedBands.v1",
      "hud.speedSource.v1",
      "hud.targets.v1",
      "hud.userItems.v1",
      "imu.apCheck",
      "imu.rate",
      "imu.view",
      "imu.window",
      "joystick.setups.v3",
      "layout.hud.grid",
      "layout.hud.preview",
      "layout.hud.shape",
      "layout.hud.snap",
      "layout.item",
      "logic.controls.v1",
      "logic.rules.v1",
      "logic.selected",
      "map.commercialTiles",
      "map.customServers.v1",
      "map.follow",
      "map.hidden",
      "map3d.antennaLos",
      "map3d.camera",
      "map3d.exaggeration",
      "map3d.expectedPath",
      "map3d.fog",
      "map3d.ground",
      "map3d.hidden",
      "map3d.hud",
      "map3d.overlay",
      "map3d.terrainRadius",
      "map3d.type",
      "map3d.waypoints",
      "map.kindSource",
      "map.online",
      "map.overlay",
      "map.overlays",
      "map.sectional",
      "map.trackLength",
      "map.type",
      "map.view",
      "net.migrated.v1",
      "params.favourites",
      "params.groupTab",
      "params.groups",
      "params.treeWidth",
      "pidTuning.section",
      "plan.clearance",
      "plan.clickAdds",
      "plan.colWidths",
      "plan.columns",
      "plan.columns.fence",
      "plan.columns.overlay",
      "plan.columns.rally",
      "plan.defaultAlt",
      "plan.defaultFenceRadius",
      "plan.defaultFrame",
      "plan.defaultWpRadius",
      "plan.family",
      "plan.fenceTool",
      "plan.file",
      "plan.graph",
      "plan.hidden",
      "plan.hiddenCols",
      "plan.lastHome",
      "plan.mode",
      "plan.rawParams",
      "plan.tool",
      "plan.surveys.v1",
      "plan.view",
      "plugin.panel.id",
      "omniMap.3d",
      "omniMap.flightHidden",
      "omniMap.follow",
      "omniMap.mode",
      "omniMap.planHidden",
      "omniMap.reviewHidden",
      "omniMap.type",
      "omniMap.view",
      "profiles.presets.v1",
      "quick.colors",
      "relay.config.v1",
      "rtk.positions.v1",
      "rtk.settings.v1",
      "quick.columns",
      "quick.fields",
      "quick.rows",
      "quick.textScale",
      "screens.v1",
      "setup.accel.autoContinue",
      "setup.battery.cells.v1",
      "setup.compass.autosave",
      "setup.radio.stickMode",
      "setup.servoEquidistant",
      "setup.servoStepIdx",
      "setup.servoSteps.v1",
      "sim.options",
      "sim.view",
      "speech.alerts.v1",
      "speech.voice.v1",
      "synthVision.exaggeration",
      "synthVision.fog",
      "synthVision.ground",
      "synthVision.hidden",
      "synthVision.overlay",
      "synthVision.terrainRadius",
      "synthVision.type",
      "synthVision.waypoints",
      "system.keepAwake",
      "system.page",
      "terrain.memoryMb",
      "terrain.source",
      "theme.current.v1",
      "theme.presets.v1",
      "tlog.dir",
      "tlog.pauseLogic",
      "tlog.record",
      "tlog.smoothPlayback",
      "tuning.rate",
      "tuning.series.v1",
      "tuning.window",
      "ui.language.v1",
      "ui.locked",
      "units",
      "units.v2",
      "vehicle.page",
      "video.panel.v1",
      "video.streams.v1",
      "vehicleTuning.collapsed",
      "vehicleTuning.graph.loop",
      "vehicleTuning.graph.open",
      "vehicleTuning.graph.rate",
      "vehicleTuning.graph.window",
      "vehicleTuning.moreTerms",
      "vehicleTuning.rollPitchTogether",
    ];
    // The Mission table's column choice: columns now show when some item uses them. REVIEW's
    // drawer and its splitter: its panels are now dockable (their places are its layout). PLAN
    // surveys and map overlays: now part of the plan, kept in its .mission file (read once into
    // it: mission/planAutosave.ts). The page LAYOUT showed: LAYOUT is part of SETTINGS now. The 3D
    // Flight Map's Antenna LOS antenna: the plan's ground stations now (read once into it, as the
    // surveys).
    // PLAN's add tool and its fence shape: one tool setting now.
    const RETIRED: string[] = [
      "plan.columns",
      "plan.columns.fence",
      "plan.columns.overlay",
      "plan.columns.rally",
      "plan.hiddenCols",
      "logReview.drawer",
      "logReview.split",
      "map.overlays",
      "plan.surveys.v1",
      "layout.item",
      // PLAN's one add tool for the list shown: every tool is on the map now (plan.tool, read
      // from these once: plan/PlanMode.tsx legacyTool).
      "plan.clickAdds",
      "plan.fenceTool",
      "antennaLos.v1",
      // The classic maps' settings (Flight Map, Planner Map, Start Position): every map is a Map tab
      // now, with its own (user decision: not carried over).
      "map.follow",
      "map.hidden",
      "map.view",
      "plan.hidden",
      // The 3D Flight Map's own map type: the 3D view takes its Map tab's.
      "map3d.type",
      "plan.view",
      "sim.view",
      // REVIEW's own map: a Map tab in Review mode (Log Map) now, with its own view.
      "logReview.view",
    ];
    const placed = new Set([...P.CATEGORIES.flatMap((c) => c.keys), ...Object.values(P.PANEL_SETTING_KEYS).flat(), ...P.NOT_IN_PROFILES]);
    expect([...placed].filter((k) => !STORED.includes(k)).sort(), "new keys: add them to STORED").toEqual([]);
    expect(
      STORED.filter((k) => !placed.has(k) && !RETIRED.includes(k)),
      "keys gone: users lose these settings",
    ).toEqual([]);
  });
});

describe("export and import", () => {
  it("a camera's login is never exported; which stream a panel and a HUD show is", async () => {
    put("layout.flightData.v3", layout("hud", "video", "video~b2"));
    put("video.streams.v1", [{ id: "s1", name: "Nose", kind: "rtsp", rtsp: { url: "rtsp://10.0.0.2/main", username: "me", password: "SECRET" } }]);
    put("video.panel.v1@video~b2", { stream: "s1", on: true });
    put("hud.background", "video:s1");
    await boot();
    const text = P.profileToText(P.buildProfile("Mine", new Set(P.partChoices().map((c) => c.id))));
    expect(text).toContain("video~b2"); // the panel itself is
    expect(text).not.toContain("video.streams");
    expect(text).not.toContain("SECRET");

    localStorage.clear();
    await boot();
    expect((await importAll(JSON.parse(text))).warnings).toEqual([]);
    expect(get("video.panel.v1@video~b2")).toEqual({ stream: "s1", on: true });
    expect(get("hud.background")).toBe("video:s1");
  });

  it("an older MCS's Synthetic Vision panels come in as HUDs with that background", async () => {
    await boot();
    const settings = { "layout.flightData.v3": layout("hud", "synthVision", "synthVision~a1"), "synthVision.fog@synthVision~a1": true };
    const plan = await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "x",
      parts: [{ id: "screen:data", label: "FLY", screen: { id: "data", label: "FLY", kind: "workspace", builtIn: true, template: "data" }, settings }],
    });
    expect(plan.warnings).toEqual([]);
    expect(get("layout.flightData.v3")).toEqual(layout("hud", "hud~synthVision-flightData", "hud~a1"));
    expect(get("hud.background@hud~synthVision-flightData")).toBe("synthetic");
    expect(get("hud.background@hud~a1")).toBe("synthetic");
    expect(get("synthVision.fog@hud~a1")).toBe(true);
    expect(get("hud.background")).toBeUndefined();
  });

  it("carries screens, panel settings, categories and logic functions to another computer", async () => {
    put("hud.layout.v1", { roll: { x: 0.5, y: 0.1, scale: 2, hidden: false } });
    put("units.v2", { speed: "kts", alt: "ft" });
    put("layout.flightData.v3", layout("hud", "quick", "quick~a1"));
    put("layout.flightData.hudAspect", 0.4);
    put("quick.fields", ["alt", "speed"]);
    put("quick.fields@quick~a1", ["batt"]);
    put("screens.v1", [
      { id: "data", label: "FLY", icon: "✈", kind: "workspace", builtIn: true, template: "data" },
      { id: "s1", label: "MINE", icon: "★", kind: "workspace", template: "empty" },
    ]);
    put("layout.s1.v2", layout("messages"));
    put("conn.port", "COM7");
    const r = rule({ name: "Low battery", conditions: [cond("armed", "is", [true])], actions: [act("rtl", {})] });
    await boot({ rules: [r] });

    const choices = P.partChoices();
    expect(choices.filter((c) => c.group === "Screens").map((c) => c.label)).toEqual([
      "FLY screen",
      "MISSION screen",
      "REVIEW screen",
      "SIMULATE screen",
      "MINE screen",
    ]);
    expect(choices.find((c) => c.id === "connection")?.defaultOn).toBe(false); // machine-specific

    const chosen = choices.filter((c) => c.defaultOn).map((c) => c.id);
    const profile = JSON.parse(P.profileToText(P.buildProfile("Mine", new Set(chosen), { version: "1.2.3" })));
    expect(profile.format).toBe("mcs-ui-profile");
    const data = profile.parts.find((p: { id: string }) => p.id === "screen:data");
    expect(data.settings).toEqual({
      "layout.flightData.v3": layout("hud", "quick", "quick~a1"),
      "layout.flightData.hudAspect": 0.4,
      "quick.fields": ["alt", "speed"],
      "quick.fields@quick~a1": ["batt"],
    });
    expect(profile.parts.some((p: { id: string }) => p.id === "connection")).toBe(false);

    // The other computer: nothing saved, no logic functions.
    localStorage.clear();
    await boot();
    const plan = await importAll(profile);
    expect(plan.warnings).toEqual([]);
    expect(get("hud.layout.v1")).toEqual({ roll: { x: 0.5, y: 0.1, scale: 2, hidden: false } });
    expect(get("units.v2")).toEqual({ speed: "kts", alt: "ft" });
    expect(get("quick.fields@quick~a1")).toEqual(["batt"]);
    expect(get("layout.s1.v2")).toEqual(layout("messages"));
    // The screen list as the first computer showed it (built-ins it hadn't saved slot in after
    // the built-in before them, so MINE ends up last there too).
    expect(get("screens.v1").map((s: { id: string; label: string }) => `${s.id}:${s.label}`)).toEqual([
      "data:FLY",
      "plan:MISSION",
      "logReview:REVIEW",
      "sim:SIMULATE",
      "vehicle:VEHICLE",
      "system:SETTINGS",
      "s1:MINE",
    ]);
    const sent = app.commands().filter((c) => c.cmd === "logic_set_rules");
    expect((sent[sent.length - 1].args.rules as { name: string; id: string }[]).map((x) => [x.name, x.id])).toEqual([["Low battery", r.id]]);
  });

  it("round trips the speed tape mode, and distinguishes an older profile from a saved default", async () => {
    const key = "hud.speedSource.v1";
    put(key, "reported");
    await boot();
    const saved = P.buildProfile("Reported speed", new Set(["hud"]));
    expect(saved.parts[0]?.settings?.[key]).toBe("reported");

    put(key, "synthetic");
    await boot();
    await importAll(saved);
    expect(get(key)).toBe("reported");

    const withoutMode = {
      format: "mcs-ui-profile",
      version: 1,
      name: "HUD",
      parts: [{ id: "hud", label: "HUD layout", settings: {}, knows: ["hud.layout.v1"] }],
    };
    await boot();
    await importAll(withoutMode);
    expect(get(key)).toBe("reported");

    await boot();
    await importAll({ ...withoutMode, parts: [{ ...withoutMode.parts[0], knows: ["hud.layout.v1", key] }] });
    await boot();
    const { getSpeedTapeSource } = await import("../panels/hud/tapeStyle");
    expect(getSpeedTapeSource()).toBe("autopilot");
  });

  it("only touches the chosen parts; a chosen part's settings the profile lacks go back to defaults", async () => {
    put("hud.aoaZones.v1", { green: 0, yellow: 9, red: 13 });
    put("theme.current.v1", { name: "Mine" });
    await boot();
    const profile = {
      format: "mcs-ui-profile",
      version: 1,
      name: "x",
      parts: [
        { id: "hud", label: "HUD layout", settings: { "hud.layout.v1": {} }, knows: ["hud.layout.v1", "hud.aoaZones.v1"] },
        { id: "theme", label: "Theme", settings: { "theme.current.v1": { name: "Theirs" } } },
      ],
    };
    await importAll(profile, ["hud"]);
    expect(get("hud.aoaZones.v1")).toBeUndefined(); // the profile's HUD had default zones
    expect(get("theme.current.v1")).toEqual({ name: "Mine" }); // not chosen
  });

  it("HUD user items: the profile's by id, and the ones made here are kept", async () => {
    const item = (id: string, text: string) => ({ id, text });
    put("hud.userItems.v1", [item("user:a", "mine"), item("user:b", "only here")]);
    await boot();
    const hud = (settings: object) => ({
      format: "mcs-ui-profile",
      version: 1,
      name: "x",
      parts: [{ id: "hud", label: "HUD layout", settings, knows: ["hud.layout.v1", "hud.userItems.v1"] }],
    });
    await importAll(hud({ "hud.userItems.v1": [item("user:a", "theirs"), item("user:c", "new")] }), ["hud"]);
    const merged = [item("user:a", "theirs"), item("user:c", "new"), item("user:b", "only here")];
    expect(get("hud.userItems.v1")).toEqual(merged);
    await importAll(hud({}), ["hud"]);
    await importAll(hud({ "hud.userItems.v1": null }), ["hud"]);
    expect(get("hud.userItems.v1")).toEqual(merged);
  });

  it("a profile at the default HUD layout resets it, but not the place of items made here", async () => {
    const mine = { x: 0.2, y: 0.3, scale: 1, visible: true };
    for (const knowsItems of [{ "hud.layout.v1": ["roll", "user:theirs"] }, undefined]) {
      put("hud.layout.v1", { roll: { x: 0.1, y: 0.1, scale: 2 }, "user:b": mine });
      put("hud.userItems.v1", [{ id: "user:b", text: "only here" }]);
      await boot();
      await importAll(
        {
          format: "mcs-ui-profile",
          version: 1,
          name: "x",
          parts: [{ id: "hud", label: "HUD layout", settings: {}, knows: ["hud.layout.v1"], ...(knowsItems ? { knowsItems } : {}) }],
        },
        ["hud"],
      );
      expect(get("hud.layout.v1")).toEqual({ "user:b": mine });
    }
  });

  it("replaces a screen's layout and forgets the copies it had", async () => {
    put("layout.flightData.v3", layout("hud", "quick~old"));
    put("quick.fields@quick~old", ["x"]);
    await boot();
    await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "x",
      parts: [
        {
          id: "screen:data",
          label: "DATA screen",
          screen: { id: "data", label: "DATA", icon: "✈", kind: "workspace", builtIn: true },
          settings: { "layout.flightData.v3": layout("map") },
        },
      ],
    });
    expect(get("layout.flightData.v3")).toEqual(layout("map"));
    expect(get("quick.fields@quick~old")).toBeUndefined();
  });
});

describe("MCS defaults (built in)", () => {
  it("puts screens, layouts and settings back to default; keeps your screens, logic, saved presets and This computer settings", async () => {
    // A theme saved by an older MCS (its "MCS Default" colors as they were then).
    put("theme.current.v1", { name: "MCS Default", scheme: "dark", fontSize: 13, colors: { "connect-bg": "#2b3a1c" } });
    put("theme.presets.v1", [{ name: "Mine", scheme: "dark", fontSize: 13, colors: {} }]);
    put("layout.flightData.v3", layout("hud", "quick~old"));
    put("quick.fields@quick~old", ["x"]);
    put("quick.fields", ["alt"]);
    put("units.v2", { speed: "kts" });
    put("params.groups", [{ name: "G", params: ["X"] }]);
    put("conn.port", "COM7");
    put("screens.v1", [
      { id: "plan", label: "MY PLAN", icon: "⌖", kind: "workspace", builtIn: true },
      { id: "data", label: "DATA", icon: "✈", kind: "workspace", builtIn: true, hidden: true },
      { id: "s1", label: "MINE", icon: "◫", kind: "workspace", template: "empty" },
    ]);
    await boot({ rules: [rule({ name: "Mine", conditions: [cond("armed", "is", [true])], actions: [act("rtl", {})] })] });
    const plan = await importAll(P.defaultsProfile());
    expect(plan.warnings).toEqual([]);
    expect(get("theme.current.v1")).toBeUndefined();
    expect(get("layout.flightData.v3")).toBeUndefined();
    expect(get("quick.fields@quick~old")).toBeUndefined();
    expect(get("quick.fields")).toBeUndefined();
    expect(get("units.v2")).toBeUndefined();
    // Kept: saved by name, or this computer's.
    expect(get("theme.presets.v1")).toHaveLength(1);
    expect(get("params.groups")).toHaveLength(1);
    expect(get("conn.port")).toBe("COM7");
    const screens = get("screens.v1") as { id: string; label: string; hidden?: boolean }[];
    expect(screens[0]).toMatchObject({ id: "data", label: "FLIGHT", hidden: false });
    expect(screens.find((s) => s.id === "plan")?.label).toBe("MISSION");
    expect(screens.some((s) => s.id === "s1")).toBe(true);
    expect(app.engine.rulesStore.get().map((r) => r.name)).toEqual(["Mine"]);
  });

  it("a screen list from before LAYOUT was part of SETTINGS comes in whole, with no warning", async () => {
    await boot();
    const p = P.defaultsProfile();
    const part = p.parts.find((x) => x.id === "screenList")!;
    part.settings = {
      "screens.v1": [
        { id: "system", label: "SYSTEM", icon: "☰", kind: "page", builtIn: true, hidden: true },
        { id: "layout", label: "LAYOUT", icon: "▦", kind: "page", builtIn: true },
        { id: "data", label: "DATA", icon: "✈", kind: "workspace", builtIn: true },
      ],
    };
    expect((await importAll(p)).warnings).toEqual([]);
    const screens = get("screens.v1") as { id: string; label: string; hidden?: boolean }[];
    // Shown, as LAYOUT was: its pages are there now.
    expect(screens[0]).toMatchObject({ id: "system", label: "SETTINGS", hidden: false });
    expect(screens.some((s) => s.id === "layout")).toBe(false);
  });
});

describe("parameter dictionary", () => {
  const file = { firmware: "ArduPlane", version: "4.5.7", date: "2026-11-30", data: "H4sI" };

  it("are offered for files only, unticked, and carried when chosen", async () => {
    app = await startApp({ reply: (cmd) => (cmd === "param_docs_export" ? [file] : undefined) });
    P = await import("./profile");
    expect(P.partChoices().some((c) => c.id === "paramDocs")).toBe(false); // presets
    expect(P.partChoices(true).find((c) => c.id === "paramDocs")).toMatchObject({ defaultOn: false, group: "This computer" });
    const plain = P.buildProfile("x", new Set(["units"]));
    expect(await P.withParamDocs(plain, new Set(["units"]))).toBe(plain); // not chosen: not asked for
    expect(app.commands().some((c) => c.cmd === "param_docs_export")).toBe(false);
    const full = await P.withParamDocs(P.buildProfile("x", new Set(["units", "paramDocs"])), new Set(["units", "paramDocs"]));
    expect(full.parts.map((p) => p.id)).toEqual(["units", "paramDocs"]);
    expect(full.parts[1].paramDocs).toEqual([file]);
  });

  it("an import adds the files (malformed entries left out) and says how many were new", async () => {
    app = await startApp({ reply: (cmd) => (cmd === "param_docs_import" ? 1 : undefined) });
    P = await import("./profile");
    const plan = await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "x",
      parts: [
        // (the label an earlier build gave the part: the applied list uses this version's)
        { id: "paramDocs", label: "Parameter descriptions (for offline use)", paramDocs: [file, { firmware: 3 }, null] },
      ],
    });
    expect(plan.warnings).toEqual([]);
    const sent = app.commands().filter((c) => c.cmd === "param_docs_import");
    expect(sent.map((c) => c.args.files)).toEqual([[file]]);
    expect(JSON.parse(sessionStorage.getItem("mcs.profile.applied") ?? "{}").applied).toEqual([
      "Parameter dictionary (for offline use): 1 new or newer dictionary",
    ]);
  });
});

describe("Actions tab presets", () => {
  const grid = (text: string) => ({ cols: 2, rows: 1, locked: false, tiles: [{ key: "h", type: "heading", x: 0, y: 0, w: 2, h: 1, text }] });
  const presets = { mainName: "Plane & copter", presets: [{ id: "pRover", name: "Rover", vehicles: ["rover", "boat"], grid: grid("Rover grid") }] };

  it("go to another computer with Main, and the tab uses them there", async () => {
    put("actions.grid.v2", { ...grid("Main grid"), locked: true });
    put("actions.presets.v1", presets);
    await boot();
    const profile = JSON.parse(P.profileToText(P.buildProfile("Mine", new Set(["actions"]))));
    const part = profile.parts.find((p: { id: string }) => p.id === "actions");
    expect(part.settings["actions.presets.v1"]).toEqual(presets);
    expect(part.knows).toContain("actions.presets.v1");

    // The other computer: a preset of its own, replaced by the profile's.
    localStorage.clear();
    put("actions.presets.v1", { mainName: "Main", presets: [{ id: "pSub", name: "Sub", vehicles: ["sub"], grid: grid("Sub grid") }] });
    await boot();
    expect((await importAll(profile)).warnings).toEqual([]);
    expect(get("actions.presets.v1")).toEqual(presets);
    await boot(); // the reload after applying
    const g = await import("../panels/actions/actionsGrid");
    expect(g.presetFor("rover")).toBe("pRover");
    expect(g.presetFor("sub")).toBe(g.MAIN);
    expect(g.getPresetGrid("pRover").tiles[0].text).toBe("Rover grid");
    expect(g.getPresetGrid("pRover").locked).toBe(true); // the one lock, Main's
    expect(g.presetName(g.MAIN)).toBe("Plane & copter");
  });

  it("a newer MCS's tiles in a preset are named; an older profile keeps the presets here; one without any clears them", async () => {
    put("actions.presets.v1", presets);
    await boot();
    // Newer: a tile type this version doesn't have, inside a preset.
    const newer = {
      ...presets,
      presets: [{ ...presets.presets[0], grid: { cols: 2, rows: 1, locked: false, tiles: [{ key: "t", type: "teleport", x: 0, y: 0, w: 1, h: 1 }] } }],
    };
    let plan = await importAll({
      format: "mcs-ui-profile",
      version: 3,
      name: "future",
      parts: [{ id: "actions", label: "Actions tab", settings: { "actions.presets.v1": newer } }],
    });
    expect(plan.warnings).toEqual([`Actions tab: 1 Actions tile not in this version ("teleport") left out.`]);

    // Older (before presets): its Main comes in, the presets here stay.
    put("actions.presets.v1", presets);
    await boot();
    plan = await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "old",
      parts: [{ id: "actions", label: "Actions tab", settings: { "actions.grid.v2": grid("Old main") }, knows: ["actions.grid.v2", "actions.altFrame"] }],
    });
    expect(plan.warnings).toEqual([]);
    expect(get("actions.grid.v2").tiles[0].text).toBe("Old main");
    expect(get("actions.presets.v1")).toEqual(presets);

    // Made where there were no presets (it knew the setting): none here either.
    await boot();
    await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "none",
      parts: [
        {
          id: "actions",
          label: "Actions tab",
          settings: { "actions.grid.v2": grid("Only main") },
          knows: ["actions.grid.v2", "actions.presets.v1", "actions.altFrame"],
        },
      ],
    });
    expect(get("actions.presets.v1")).toBeUndefined();
  });
});

describe("your buttons / switches on the Actions tab", () => {
  const withTile = { cols: 1, rows: 1, locked: false, tiles: [{ key: "c", type: "control", control: "cam", x: 0, y: 0, w: 1, h: 1 }] };
  const cam = control("cam", "Camera", "button", { confirm: "none", actions: [{ id: "a", kind: "command", when: "start", params: { command: 203, p5: 1 } }] });

  it("travel with the Logic functions part, not the Actions tab part: Actions tab alone brings the tile without its button", async () => {
    put("actions.grid.v2", withTile);
    await boot({ controls: [cam] });
    const actionsOnly = JSON.parse(P.profileToText(P.buildProfile("Mine", new Set(["actions"]))));
    expect(actionsOnly.parts.map((p: { id: string }) => p.id)).toEqual(["actions"]);
    const both = JSON.parse(P.profileToText(P.buildProfile("Mine", new Set(["actions", "logic"]))));

    // Where the button is already here (the same computer): nothing to warn about.
    expect(P.planImport(P.parseProfile(JSON.stringify(actionsOnly)), new Set(["actions"])).warnings).toEqual([]);

    // Another computer, Actions tab only: the tile comes, the button doesn't ("Deleted button"), and
    // the import says so first.
    localStorage.clear();
    await boot();
    expect((await importAll(actionsOnly)).warnings).toEqual([
      `Actions tab: 1 button / switch on it isn't in this profile (made without "Logic functions"): it shows as "Deleted button".`,
    ]);
    await boot();
    const { controlsStore } = await import("../logic/engine");
    const { tileName } = await import("../panels/actions/actionTiles");
    const g = await import("../panels/actions/actionsGrid");
    expect(controlsStore.get()).toEqual([]);
    expect(tileName(g.getGrid().tiles[0])).toBe("Deleted button");

    // A profile that has it, with only the Actions tab ticked: it names the button and says what to tick.
    localStorage.clear();
    await boot();
    expect(P.planImport(P.parseProfile(JSON.stringify(both)), new Set(["actions"])).warnings).toEqual([
      `Actions tab: 1 button / switch ("Camera") comes with "Logic functions": tick it too, or it shows as "Deleted button".`,
    ]);

    // With Logic functions too: the same button (same id), so the tile is it.
    expect((await importAll(both)).warnings).toEqual([]);
    expect(
      app
        .commands()
        .filter((c) => c.cmd === "logic_set_controls")
        .slice(-1)[0].args.controls,
    ).toEqual([cam]);
  });
});

describe("profiles from another version", () => {
  it("a newer MCS's parts, settings, panels, HUD elements, tiles and buttons: the rest comes in, each is named", async () => {
    const plan = await importAll({
      format: "mcs-ui-profile",
      version: 3,
      name: "future",
      app: { version: "9.0.0" },
      parts: [
        { id: "radar", label: "Weather radar", settings: { "radar.colors": [1] } },
        {
          id: "hud",
          label: "HUD layout",
          settings: { "hud.layout.v1": { roll: { x: 0.5, y: 0.5, scale: 1, hidden: true }, warpGauge: {} }, "hud.sparkles": true },
        },
        {
          id: "actions",
          label: "Actions tab",
          settings: {
            "actions.grid.v2": {
              cols: 2,
              rows: 1,
              locked: false,
              tiles: [
                { key: "a", type: "arm", x: 0, y: 0, w: 1, h: 1 },
                { key: "b", type: "teleport", x: 1, y: 0, w: 1, h: 1 },
              ],
            },
          },
        },
        {
          id: "confirm",
          label: "Confirmations",
          settings: { "confirm.styles.v1": { arm: { mode: "hold", holdMs: 2000 }, launchMissiles: { mode: "dialog", holdMs: 0 } } },
        },
        { id: "units", label: "Units", settings: { "units.v2": { speed: "machs", alt: "ft" } } },
        {
          id: "screen:data",
          label: "DATA screen",
          screen: { id: "data", label: "DATA", icon: "✈", kind: "workspace", builtIn: true },
          settings: { "layout.flightData.v3": layout("hud", "radarPanel"), "radar.zoom@radarPanel~1": 3 },
        },
        {
          id: "screen:cockpit",
          label: "COCKPIT screen",
          screen: { id: "cockpit", label: "COCKPIT", icon: "◆", kind: "workspace", builtIn: true },
          settings: {},
        },
      ],
    });
    expect(plan.warnings).toEqual([
      `"Weather radar" isn't in this version of MCS (it was made by MCS 9.0.0), so it was left out.`,
      `HUD layout: 1 HUD element not in this version ("warpGauge") left out.`,
      `HUD layout: setting "hud.sparkles" isn't in this version; left out.`,
      `Actions tab: 1 Actions tile not in this version ("teleport") left out.`,
      `Confirmations: 1 button not in this version ("launchMissiles") left out.`,
      `Units: speed in "machs" isn't in this version; yours is kept.`,
      `DATA screen: 1 panel not in this version ("radarPanel") is left out of it.`,
      `"COCKPIT screen" isn't in this version of MCS (it was made by MCS 9.0.0), so it was left out.`,
    ]);
    // What this version knows still came in.
    expect(get("hud.layout.v1").roll.hidden).toBe(true);
    expect(get("confirm.styles.v1").arm.mode).toBe("hold");
    expect(get("radar.colors")).toBeUndefined();
    expect(get("screens.v1").some((s: { id: string }) => s.id === "cockpit")).toBe(false);
  });

  it("a setting in another format version is not read and the current one is kept", async () => {
    put("actions.grid.v2", { cols: 3, rows: 3, locked: true, tiles: [] });
    put("layout.plan.v6", layout("omniMap"));
    await boot();
    const plan = await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "old",
      parts: [
        { id: "actions", label: "Actions tab", settings: { "actions.grid.v1": { cols: 4, rows: 4, tiles: [] } } },
        {
          id: "screen:plan",
          label: "PLAN screen",
          screen: { id: "plan", label: "PLAN", icon: "⌖", kind: "workspace", builtIn: true },
          settings: { "layout.plan.v5": layout("waypoints") },
        },
      ],
    });
    expect(plan.warnings).toEqual([
      `Actions tab: "actions.grid.v1" was saved in an older format this version can't read; yours is kept.`,
      `PLAN screen: its layout was saved in an older format this version can't read; the screen keeps its current layout.`,
    ]);
    expect(get("actions.grid.v2").cols).toBe(3);
    expect(get("layout.plan.v6")).toEqual(layout("omniMap"));
    expect(get("layout.plan.v5")).toBeUndefined();
  });

  it("a profile lists what its MCS knew, so absent = at its default there", async () => {
    put("layout.flightData.v3", layout("hud", "quick", "quick~a1"));
    await boot();
    const profile = P.buildProfile("Mine", new Set(["screen:data", "hud", "units"]));
    const part = (id: string) => profile.parts.find((p) => p.id === id)!;
    expect(part("screen:data").knows).toEqual([
      "layout.flightData.v3",
      "layout.flightData.hudAspect",
      "layout.flightData.introduced",
      ...P.PANEL_SETTING_KEYS.hud,
      "quick.fields",
      "quick.columns",
      "quick.rows",
      "quick.colors",
      "quick.textScale",
      "quick.fields@quick~a1",
      "quick.columns@quick~a1",
      "quick.rows@quick~a1",
      "quick.colors@quick~a1",
      "quick.textScale@quick~a1",
    ]);
    expect(part("hud").knows).toContain("hud.aoaZones.v1");
    expect(part("hud").knowsItems?.["hud.layout.v1"]).toContain("roll");
    expect(part("units").knowsItems?.["units.v2"]).toEqual(["speed", "alt", "dist", "short", "vspeed"]);
  });

  it("an older MCS's profile merges: settings and items newer than it keep their values here", async () => {
    // This computer: a customized DATA screen, HUD, units and confirmations.
    put("layout.flightData.v3", layout("hud", "quick"));
    put("quick.fields", ["alt"]);
    put("quick.colors", { alt: "red" }); // pretend Quick colors are newer than the profile
    put("hud.layout.v1", { roll: { x: 0.1, y: 0.1, scale: 1 }, battery: { x: 0.9, y: 0.9, scale: 2 }, aoa: { x: 0.2, y: 0.2, scale: 1 } });
    put("hud.aoaZones.v1", { green: 0, yellow: 9, red: 13 }); // pretend newer than the profile
    put("units.v2", { speed: "kts", alt: "ft", vspeed: "ft/min" });
    put("confirm.styles.v1", { arm: { mode: "hold", holdMs: 2000 }, safety: { mode: "none", holdMs: 0 } });
    await boot();
    const plan = await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "old",
      app: { version: "0.0.1" },
      parts: [
        {
          id: "screen:data",
          label: "DATA screen",
          screen: { id: "data", label: "DATA", icon: "✈", kind: "workspace", builtIn: true },
          settings: { "layout.flightData.v3": layout("hud", "quick", "messages"), "quick.fields": ["speed"] },
          knows: ["layout.flightData.v3", "layout.flightData.hudAspect", "layout.flightData.introduced", "quick.fields", "quick.columns", "quick.rows"],
        },
        // That MCS knew the roll and aoa elements, not battery; it had aoa at its default place.
        {
          id: "hud",
          label: "HUD layout",
          settings: { "hud.layout.v1": { roll: { x: 0.5, y: 0.5, scale: 3 } } },
          knows: ["hud.layout.v1"],
          knowsItems: { "hud.layout.v1": ["roll", "aoa"] },
        },
        // It knew speed and alt (alt in a unit this version doesn't have), not vspeed.
        {
          id: "units",
          label: "Units",
          settings: { "units.v2": { speed: "mph", alt: "furlongs" } },
          knows: ["units.v2"],
          knowsItems: { "units.v2": ["speed", "alt"] },
        },
        // Written before profiles listed what they knew: merged item by item.
        { id: "confirm", label: "Confirmations", settings: { "confirm.styles.v1": { arm: { mode: "dialog", holdMs: 0 } } } },
      ],
    });
    expect(plan.warnings).toEqual([`Units: alt in "furlongs" isn't in this version; yours is kept.`]);
    // DATA: the profile's layout and Quick fields; the Quick colors it didn't know stay.
    expect(get("layout.flightData.v3")).toEqual(layout("hud", "quick", "messages"));
    expect(get("quick.fields")).toEqual(["speed"]);
    expect(get("quick.colors")).toEqual({ alt: "red" });
    // HUD: roll from the profile, aoa back to default (it knew it, didn't carry it), battery kept.
    expect(get("hud.layout.v1")).toEqual({ roll: { x: 0.5, y: 0.5, scale: 3 }, battery: { x: 0.9, y: 0.9, scale: 2 } });
    expect(get("hud.aoaZones.v1")).toEqual({ green: 0, yellow: 9, red: 13 });
    // Units: speed from the profile, alt kept (unknown unit there), vspeed kept (newer).
    expect(get("units.v2")).toEqual({ speed: "mph", alt: "ft", vspeed: "ft/min" });
    expect(get("confirm.styles.v1")).toEqual({ arm: { mode: "dialog", holdMs: 0 }, safety: { mode: "none", holdMs: 0 } });
  });

  it("a leftover old-format layout on this computer is not exported, and is ignored beside the current one", async () => {
    // PLAN moved from v5 to v6; computers that used the old one still have layout.plan.v5 saved.
    put("layout.plan.v5", layout("waypoints"));
    put("layout.plan.v6", layout("omniMap", "waypoints"));
    await boot();
    const profile = JSON.parse(P.profileToText(P.buildProfile("Mine", new Set(["screen:plan"]))));
    expect(Object.keys(profile.parts[0].settings)).toEqual(["layout.plan.v6"]);

    // A profile written before this fix carries both: no warning, the current layout comes in.
    put("layout.plan.v6", layout("omniMap"));
    await boot();
    profile.parts[0].settings["layout.plan.v5"] = layout("waypoints");
    const plan = await importAll(profile);
    expect(plan.warnings).toEqual([]);
    expect(get("layout.plan.v6")).toEqual(layout("omniMap", "waypoints"));
    expect(get("layout.plan.v5")).toBeUndefined(); // the leftover is cleaned up
  });

  it("a logic function using an action this version lacks comes in switched off, and is named", async () => {
    const plan = await importAll({
      format: "mcs-ui-profile",
      version: 1,
      name: "x",
      parts: [
        {
          id: "logic",
          label: "Logic functions",
          logic: {
            controls: [],
            rules: [
              rule({ name: "Ok", conditions: [cond("armed", "is", [true])], actions: [act("rtl", {})] }),
              rule({
                name: "Future",
                conditions: [cond("armed", "is", [true])],
                actions: [act("rtl", {}), { id: "z", kind: "deployChute" as never, when: "start", params: {} }],
              }),
            ],
          },
        },
      ],
    });
    expect(plan.warnings).toEqual([`Logic function "Future" uses action "deployChute", not in this version: it comes in switched off, without it.`]);
    const rules = app.engine.rulesStore.get();
    expect(rules.map((r) => [r.name, r.enabled, r.actions.length])).toEqual([
      ["Ok", true, 1],
      ["Future", false, 1],
    ]);
  });

  it("refuses what isn't a profile", () => {
    expect(() => P.parseProfile("{}")).toThrow("isn't an MCS UI profile");
    expect(() => P.parseProfile("nope")).toThrow("not JSON");
    expect(() => P.parseProfile(JSON.stringify({ format: "mcs-logic-functions", rules: [] }))).toThrow("isn't an MCS UI profile");
  });
});

describe("presets", () => {
  it("keeps up to 10 and refuses an 11th", async () => {
    const presets = await import("./presets");
    const profile = P.buildProfile("p", new Set(["units"]));
    for (let i = 0; i < presets.MAX_PRESETS; i++) presets.savePreset(`P${i}`, profile);
    expect(() => presets.savePreset("one more", profile)).toThrow("already 10 presets");
    const first = presets.presetsStore.get()[0];
    presets.savePreset("Renamed by saving over", profile, first.id); // saving over one still works
    expect(presets.presetsStore.get()).toHaveLength(10);
    expect(get("profiles.presets.v1")[0].name).toBe("Renamed by saving over");
  });

  it("says so when storage is full, and keeps the presets it had", async () => {
    const presets = await import("./presets");
    presets.savePreset("small", P.buildProfile("p", new Set(["units"])));
    const setItem = Storage.prototype.setItem;
    Storage.prototype.setItem = () => {
      throw new DOMException("full", "QuotaExceededError");
    };
    try {
      expect(() => presets.savePreset("big", P.buildProfile("p", new Set(["units"])))).toThrow("isn't enough room");
    } finally {
      Storage.prototype.setItem = setItem;
    }
    expect(presets.presetsStore.get().map((p) => p.name)).toEqual(["small"]);
    expect(get("profiles.presets.v1")).toHaveLength(1);
  });
});
