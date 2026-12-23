// Component test: what a HUD is drawn over, chosen in its tab's settings (hudBackground.ts): the
// horizon, Synthetic Vision or one of the user's video streams; each HUD tab its own.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { type App, startApp } from "../../test/harness";

// jsdom draws nothing: only what the HUD is told is checked.
vi.mock("./HudCanvas", () => ({
  HudCanvas: (p: { overlay?: boolean; noScene?: () => boolean }) => <i data-testid="hud" data-horizon={String(!p.overlay || !!p.noScene?.())} />,
}));

const COPY = "hud~a1";
let app: App;

beforeEach(async () => {
  localStorage.clear();
  vi.spyOn(Element.prototype, "getClientRects").mockImplementation(() => [{}] as unknown as DOMRectList);
  vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  app = await startApp({
    reply: (cmd) => {
      if (cmd === "video_open") return 1;
      if (cmd === "video_take") return new Promise((done) => setTimeout(() => done(new ArrayBuffer(0)), 50));
    },
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

async function addStream() {
  const { saveStream, withDefaults } = await import("../video/source");
  saveStream({ ...withDefaults({ rtsp: { url: "10.0.0.2/main", username: "", password: "", transport: "tcp" } }), id: "s1", name: "Nose" });
}

async function menu(panelId: string) {
  const { HudTabSettings } = await import("./HudTabSettings");
  const done = vi.fn();
  const view = render(<HudTabSettings panelId={panelId} done={done} />);
  return { done, view };
}
const choices = () => screen.getAllByRole("menuitemradio").map((b) => `${b.textContent}${b.getAttribute("aria-checked") === "true" ? " ✓" : ""}`);

describe("a HUD's background", () => {
  it("is chosen in the tab's settings, for that tab only", async () => {
    await addStream();
    const first = await menu(COPY);
    expect(choices()).toEqual(["Horizon ✓", "Synthetic Vision", "Nose"]);
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Nose" }));
    expect(first.done).toHaveBeenCalled();
    first.view.unmount();
    const again = await menu(COPY);
    expect(choices()).toEqual(["Horizon", "Synthetic Vision", "Nose ✓"]);
    again.view.unmount();
    await menu("hud");
    expect(choices()).toEqual(["Horizon ✓", "Synthetic Vision", "Nose"]);
  });

  it("without streams, the menu offers to add one", async () => {
    await menu("hud");
    expect(screen.getByRole("menuitem", { name: "Add a video stream…" })).toBeInTheDocument();
  });

  it("shows the stream, says when there is no picture, and is the horizon once the stream is deleted", async () => {
    await addStream();
    const { setSetting } = await import("../../core/settings");
    const { deleteStream } = await import("../video/source");
    const { HudPanel } = await import("./HudPanel");
    setSetting("hud.background", "video:s1");
    render(<HudPanel />);
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Nose: Connecting…"), { timeout: 5000 });
    await waitFor(() => expect(app.commands().filter((c) => c.cmd === "video_open")).toHaveLength(1));
    expect(screen.getByTestId("hud").dataset.horizon).toBe("true"); // drawn while there is no picture
    const crop = screen.getByRole("button", { name: "Crop to fill" });
    expect(crop).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(crop);
    expect(crop).toHaveAttribute("aria-pressed", "false");
    expect(document.querySelector(".hud-video")).not.toHaveClass("crop");
    act(() => deleteStream("s1"));
    expect(screen.getByTestId("hud")).toBeInTheDocument();
    expect(screen.queryByRole("status")).toBeNull();
    expect(app.commands().filter((c) => c.cmd === "video_close")).toHaveLength(1);
  });
});

describe("Synthetic Vision panels of earlier versions", () => {
  it("become HUD tabs with that background, keeping their settings; the next startup changes nothing", async () => {
    const { getSetting, savedKeys, setSetting } = await import("../../core/settings");
    const { migrateSynthVision } = await import("./hudBackground");
    const layout = (...ids: string[]) => ({
      grid: { views: ids },
      panels: Object.fromEntries(ids.map((id) => [id, { id, contentComponent: id.split("~")[0] }])),
    });
    setSetting("layout.flightData.v3", layout("hud", "synthVision", "synthVision~b2"));
    setSetting("layout.s1.v2", layout("synthVision"));
    setSetting("synthVision.fog", true);
    setSetting("synthVision.ground@synthVision~b2", "satellite");
    migrateSynthVision();
    const after = savedKeys().map((k) => [k, getSetting<unknown>(k, null)]);
    migrateSynthVision();
    expect(savedKeys().map((k) => [k, getSetting<unknown>(k, null)])).toEqual(after);
    expect(getSetting("layout.flightData.v3", null)).toEqual(layout("hud", "hud~synthVision-flightData", "hud~b2"));
    expect(getSetting("layout.s1.v2", null)).toEqual(layout("hud~synthVision-s1"));
    for (const id of ["hud~synthVision-flightData", "hud~b2", "hud~synthVision-s1"]) expect(getSetting(`hud.background@${id}`, null)).toBe("synthetic");
    expect(getSetting("synthVision.ground@hud~b2", null)).toBe("satellite");
    expect(getSetting("synthVision.fog", null)).toBe(true); // a copy without its own starts from it
    expect(savedKeys().filter((k) => k.includes("@synthVision"))).toEqual([]);
    expect(getSetting("hud.background", null)).toBeNull();
  });
});
