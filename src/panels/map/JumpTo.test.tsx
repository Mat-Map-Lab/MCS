// Component test: the maps' "Jump to…" window (DATA Flight Map and PLAN Planner Map share it).
// A position in any format jumps without asking anybody; anything else is looked up as a place
// (place_search) only while the maps are Online.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Place } from "../../core/generated";
import { startApp, type App } from "../../test/harness";

let app: App;

const CHICAGO: Place = { name: "Chicago, Cook County, Illinois, United States", lat: 41.8755616, lon: -87.6244212, bounds: [41.644335, -87.940114, 42.02306, -87.52409] };
const CHICAGO_OH: Place = { name: "Chicago, Ohio, United States", lat: 41.0, lon: -82.0, bounds: null };

async function open(opts: { online?: boolean; places?: Place[] | string } = {}) {
  cleanup();
  app = await startApp({
    reply: (cmd) => {
      if (cmd !== "place_search") return undefined;
      if (typeof opts.places === "string") throw opts.places;
      return opts.places ?? [];
    },
  });
  const { setSetting } = await import("../../core/settings");
  setSetting("map.online", opts.online ?? true);
  const { JumpToDialog } = await import("./JumpTo");
  const onJump = vi.fn();
  const onClose = vi.fn();
  render(<JumpToDialog doc={document} onJump={onJump} onClose={onClose} />);
  const box = screen.getByRole("textbox", { name: "Coordinates or place" });
  const type = (text: string) => {
    fireEvent.change(box, { target: { value: text } });
    fireEvent.keyDown(box, { key: "Enter" });
  };
  return { onJump, onClose, type, box, JumpToDialog };
}

const searches = () => app.commands().filter((c) => c.cmd === "place_search").map((c) => c.args.query);

describe("Jump to (map right-click menu)", () => {
  it.each([
    ["decimal degrees", "41.858, -87.6085", 41.858, -87.6085],
    ["degrees, minutes, seconds", `41°51'28.8"N 87°36'30.6"W`, 41.858, -87.6085],
    ["UTM", "16T 449493 4634189", 41.858, -87.6085],
    ["MGRS", "16TDM4949334189", 41.858, -87.6085],
  ])("jumps to a position in %s without searching", async (_name, text, lat, lon) => {
    const { onJump, onClose, type } = await open({ online: true });
    type(text);
    expect(onJump).toHaveBeenCalledTimes(1);
    const t = onJump.mock.calls[0][0];
    expect(t.lat).toBeCloseTo(lat, 3);
    expect(t.lon).toBeCloseTo(lon, 3);
    expect(onClose).toHaveBeenCalled();
    expect(searches()).toEqual([]);
  });

  it("looks a place up while Online and lists what it found", async () => {
    const { onJump, onClose, type } = await open({ places: [CHICAGO, CHICAGO_OH] });
    type("Chicago");
    await waitFor(() => expect(screen.getByRole("option", { name: CHICAGO_OH.name })).toBeInTheDocument());
    expect(searches()).toEqual(["Chicago"]);
    expect(screen.getByText(/© OpenStreetMap contributors/)).toBeInTheDocument();
    expect(onJump).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("option", { name: CHICAGO.name }));
    expect(onJump).toHaveBeenCalledWith(CHICAGO);
    expect(onClose).toHaveBeenCalled();
  });

  it("jumps at once when one place is found", async () => {
    const { onJump } = await open({ places: [CHICAGO] });
    fireEvent.click(screen.getByRole("button", { name: "Go" })); // nothing typed: nothing happens
    expect(searches()).toEqual([]);
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "Chicago IL" } });
    fireEvent.click(screen.getByRole("button", { name: "Go" }));
    await waitFor(() => expect(onJump).toHaveBeenCalledWith(CHICAGO));
  });

  it("says when nothing is found, or the search failed", async () => {
    const { type } = await open({ places: [] });
    type("Nowhere at all");
    await waitFor(() => expect(screen.getByText("Nothing found for “Nowhere at all”.")).toBeInTheDocument());
    const failing = await open({ places: "The place search service couldn't be reached (no internet?)" });
    failing.type("Chicago");
    await waitFor(() => expect(screen.getByText(/couldn't be reached/)).toBeInTheDocument());
    expect(failing.onJump).not.toHaveBeenCalled();
  });

  it("drops a search's answer once the text is changed", async () => {
    const { onJump, type, box } = await open({ places: [CHICAGO] });
    type("Chicago");
    fireEvent.change(box, { target: { value: "Paris" } }); // before Chicago's answer arrives
    await new Promise((r) => setTimeout(r, 50));
    expect(searches()).toEqual(["Chicago"]);
    expect(onJump).not.toHaveBeenCalled();
  });

  it("ignores the Enter that confirms an input method's candidate", async () => {
    const { onJump, box } = await open();
    fireEvent.change(box, { target: { value: "41.858, -87.6085" } });
    fireEvent.keyDown(box, { key: "Enter", isComposing: true });
    expect(onJump).not.toHaveBeenCalled();
    fireEvent.keyDown(box, { key: "Enter" });
    expect(onJump).toHaveBeenCalled();
  });

  it("offline, reads positions only and asks nobody", async () => {
    const { onJump, type } = await open({ online: false, places: [CHICAGO] });
    expect(screen.queryByText(/OpenStreetMap/)).toBeNull();
    type("Chicago");
    expect(screen.getByText(/looked up only while the map is Online/)).toBeInTheDocument();
    expect(searches()).toEqual([]);
    expect(onJump).not.toHaveBeenCalled();
    type("41.858 -87.6085");
    expect(onJump).toHaveBeenCalledWith({ lat: 41.858, lon: -87.6085 });
  });

  it("opens again with what was typed last; Esc closes", async () => {
    const { type, JumpToDialog } = await open();
    type("41.858, -87.6085");
    cleanup();
    const onClose = vi.fn();
    render(<JumpToDialog doc={document} onJump={() => {}} onClose={onClose} />);
    const box = screen.getByRole("textbox", { name: "Coordinates or place" });
    expect(box).toHaveValue("41.858, -87.6085");
    fireEvent.keyDown(box, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});

describe("jumpMap", () => {
  const fakeMap = (zoom: number) => ({ getZoom: () => zoom, easeTo: vi.fn(), fitBounds: vi.fn() });

  it("shows a place's area, and centers a position no farther out than level 15", async () => {
    const { jumpMap, JUMP_ZOOM } = await import("./JumpTo");
    const m = fakeMap(5);
    jumpMap(m as never, CHICAGO);
    expect(m.fitBounds).toHaveBeenCalledWith([[-87.940114, 41.644335], [-87.52409, 42.02306]], expect.objectContaining({ maxZoom: 17 }));
    jumpMap(m as never, { lat: 1, lon: 2 });
    expect(m.easeTo).toHaveBeenCalledWith(expect.objectContaining({ center: [2, 1], zoom: JUMP_ZOOM }));
    const close = fakeMap(18);
    jumpMap(close as never, { lat: 1, lon: 2, bounds: null });
    expect(close.easeTo).toHaveBeenCalledWith(expect.objectContaining({ zoom: 18 }));
  });
});
