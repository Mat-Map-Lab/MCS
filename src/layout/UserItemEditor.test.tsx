// Component test: LAYOUT > AHRS / HUD > user items (add, edit, source picker, presets, delete) and
// the sources they ask Rust for.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, vehicle } from "../test/harness";

beforeEach(() => localStorage.clear());

async function open() {
  const app = await startApp({ reply: (cmd) => (cmd === "named_values" ? ["tank"] : undefined) });
  const editor = await import("./UserItemEditor");
  const items = await import("../panels/hud/userItems");
  const hud = await import("../panels/hud/hudWidgets");
  const presets = await import("./presetStore");
  const { METRIC } = await import("../core/units");
  return { app, editor, items, hud, presets, METRIC };
}

describe("HUD user items", () => {
  it("text, source, decimals, unit; the value where {value} is", async () => {
    const { app, editor, items, METRIC } = await open();
    await app.sendTelemetry(vehicle());
    const id = items.addUserItem();
    render(<editor.UserItemEditor id={id} />);
    const item = () => items.getUserItems()[0];

    fireEvent.click(screen.getByRole("button", { name: /None \(text only\)/ }));
    fireEvent.change(screen.getByLabelText("Find a source"), { target: { value: "gps 2 sat" } });
    fireEvent.click(await screen.findByRole("button", { name: "GPS 2 satellites" }));
    expect(item()).toMatchObject({ source: "gps2Sats", text: "GPS 2 satellites" });
    const v = vehicle({ sources: { gps2Sats: 17 } });
    expect(items.itemText(item(), v, METRIC)).toBe("GPS 2 satellites 17");
    expect(items.itemText(item(), vehicle(), METRIC)).toBe("GPS 2 satellites --");

    fireEvent.change(screen.getByLabelText("Text"), { target: { value: "[{value} sats]" } });
    fireEvent.change(screen.getByLabelText("Decimals"), { target: { value: "1" } });
    expect(items.itemText(item(), v, METRIC)).toBe("[17.0 sats]");

    items.changeUserItem(id, { source: "altRel", text: "Alt", decimals: null });
    expect(items.itemText(item(), v, METRIC)).toBe("Alt 100.0 m");
    expect(items.itemText(item(), v, { ...METRIC, alt: "ft" })).toMatch(/^Alt 328\S* ft$/);
    items.changeUserItem(id, { showUnit: false });
    expect(items.itemText(item(), v, METRIC)).toBe("Alt 100.0");
  });

  it("values the vehicle sends by name: heard ones are listed, others can be typed", async () => {
    const { app, editor, items } = await open();
    await app.sendTelemetry(vehicle());
    const id = items.addUserItem();
    render(<editor.UserItemEditor id={id} />);
    fireEvent.click(screen.getByRole("button", { name: /text only/ }));
    fireEvent.click(await screen.findByRole("button", { name: "tank" }));
    expect(items.getUserItems()[0]).toMatchObject({ source: "named:tank", text: "tank" });
    fireEvent.click(screen.getByRole("button", { name: /tank/ }));
    fireEvent.change(screen.getByLabelText("Named value"), { target: { value: "rangeL" } });
    fireEvent.click(screen.getByRole("button", { name: "Use" }));
    expect(items.getUserItems()[0].source).toBe("named:rangeL");
  });

  it("another vehicle or link: its own named values, and a late answer for the last one is ignored", async () => {
    const answers: ((names: string[]) => void)[] = [];
    const app = await startApp({ reply: (cmd) => (cmd === "named_values" ? new Promise((r) => answers.push(r)) : undefined) });
    const editor = await import("./UserItemEditor");
    const items = await import("../panels/hud/userItems");
    await app.sendTelemetry(vehicle());
    render(<editor.UserItemEditor id={items.addUserItem()} />);
    fireEvent.click(screen.getByRole("button", { name: /text only/ }));
    await act(() => app.sendTelemetry(vehicle({ airspeed: 5 }))); // same vehicle: not asked again
    expect(answers).toHaveLength(1);
    await act(() => app.sendTelemetry(vehicle({ sysid: 2 })));
    expect(answers).toHaveLength(2);
    await act(async () => answers[1](["two"]));
    await act(async () => answers[0](["one"]));
    expect(screen.getByRole("button", { name: "two" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "one" })).toBeNull();
    await act(() => app.emit("link-status", { ...app.telemetry.linkStore.get(), link: 2 }));
    expect(answers).toHaveLength(3);
    expect(screen.queryByRole("button", { name: "two" })).toBeNull();
  });

  it("Rust is asked for the extra sources in use, only when they change", async () => {
    const { app, items } = await open();
    const asked = () => app.calls.filter((c) => c.cmd === "watch_sources").map((c) => c.args.ids);
    items.startSourceWatch();
    expect(asked()).toEqual([]); // none in use: nothing to say at startup
    const id = items.addUserItem();
    items.changeUserItem(id, { source: "altRel" }); // a readout: always sent
    expect(asked()).toEqual([]);
    items.changeUserItem(id, { source: "esc3Rpm" });
    items.changeUserItem(id, { text: "ESC" });
    expect(asked()).toEqual([["esc3Rpm"]]);
    items.deleteUserItem(id);
    expect(asked()).toEqual([["esc3Rpm"], []]);
  });

  it("an item saved with a renamed source shows it by its new id (ch3percent → rcin3Percent)", async () => {
    const { items } = await open();
    const { setSetting } = await import("../core/settings");
    setSetting(items.USER_ITEMS_KEY, [{ ...items.NEW_ITEM, id: "user:old", source: "ch3percent" }]);
    expect(items.getUserItems()[0].source).toBe("rcin3Percent");
    const { cleanLines } = await import("../panels/tuning/series");
    expect(cleanLines([{ id: "ch3percent", color: 2 }])).toEqual([{ id: "rcin3Percent", color: 2 }]);
  });

  it("a source's parameters are read by name, once per connection, only while it is shown", async () => {
    const { app, items } = await open();
    const read = () => app.calls.filter((c) => c.cmd === "param_read").map((c) => c.args.name);
    items.startSourceWatch();
    await app.sendTelemetry(vehicle());
    const id = items.addUserItem();
    items.changeUserItem(id, { source: "gps2Sats" });
    await waitFor(() => expect(items.extraSourcesStore.get()).not.toBeNull());
    expect(read()).toEqual([]);
    items.changeUserItem(id, { source: "rcin3Percent" });
    const names = ["RC3_MIN", "RC3_MAX", "RC3_REVERSED", "RC3_REV"];
    await waitFor(() => expect(read()).toEqual(names));
    await app.sendTelemetry(vehicle());
    await new Promise((r) => setTimeout(r, 50));
    expect(read()).toEqual(names);
    await app.sendTelemetry(vehicle({ connected: false }));
    await app.sendTelemetry(vehicle());
    await waitFor(() => expect(read()).toEqual([...names, ...names]));
    // Another link with no drop seen between: Rust has forgotten the values.
    await app.emit("link-status", { ...app.telemetry.linkStore.get(), link: 2 });
    await app.sendTelemetry(vehicle());
    await waitFor(() => expect(read()).toEqual([...names, ...names, ...names]));
  });

  it("presets keep user items' places; ones made later are hidden, never deleted", async () => {
    const { items, hud, presets } = await open();
    const place = (id: string, x: number) => hud.setHudLayout({ ...hud.getHudLayout(), [id]: { x, y: 0.6, scale: 1, visible: true } });
    const a = items.addUserItem();
    place(a, 0.25);
    presets.saveCurrentAsPreset(1);
    const b = items.addUserItem();
    place(b, 0.5);
    expect(presets.matchingPresets()).toEqual([]);
    presets.loadPreset("1");
    expect(hud.getHudLayout()).toMatchObject({ [a]: { x: 0.25, visible: true }, [b]: { visible: false } });
    expect(presets.matchingPresets()).toEqual(["1"]);
    presets.loadPreset("default");
    expect(hud.getHudLayout()[a].visible).toBe(false);
    expect(items.getUserItems().map((i) => i.id)).toEqual([a, b]);
  });

  it("a damaged setting doesn't break the HUD", async () => {
    const { items, hud } = await open();
    localStorage.setItem(
      "mcs.hud.userItems.v1",
      JSON.stringify([null, { id: "mode" }, { id: "user:a", color: "red", decimals: 99, text: 5 }, { id: "user:a" }]),
    );
    expect(items.getUserItems()).toEqual([{ ...items.NEW_ITEM, id: "user:a" }]);
    expect(hud.hudWidgets().filter((w) => w.id === "user:a")).toHaveLength(1);
  });
});

describe("LAYOUT > AHRS / HUD", () => {
  it("moves an element between lists as its X position changes and opens settings on its new side", async () => {
    await open();
    const { HudLayoutEditor } = await import("./HudLayoutEditor");
    const nothing = new Proxy({}, { get: () => () => nothing, set: () => true });
    const canvas = vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(nothing as never);
    try {
      const { container } = render(<HudLayoutEditor />);
      const left = container.querySelector(".hud-editor-side.left") as HTMLElement;
      const right = container.querySelector(".hud-editor-side.right") as HTMLElement;
      const center = container.querySelector(".hud-center-bar") as HTMLElement;
      const label = "Airspeed source";
      fireEvent.click(within(left).getByText(label, { exact: true }));

      const setX = (column: HTMLElement, position: string) => {
        const detail = column.querySelector(".hud-element-detail") as HTMLElement;
        const input = within(detail).getByRole("textbox", { name: /X/ });
        fireEvent.change(input, { target: { value: position } });
        fireEvent.blur(input);
      };
      setX(left, "50");
      expect(within(left).queryByRole("checkbox", { name: label })).toBeNull();
      fireEvent.click(within(center).getByText(label, { exact: true }));
      setX(right, "80");
      expect(within(center).queryByRole("checkbox", { name: label })).toBeNull();
      expect(within(right).getByRole("checkbox", { name: label })).toBeChecked();
      expect(right.querySelector(".detail-title")).toHaveTextContent(label);
    } finally {
      canvas.mockRestore();
    }
  });

  it("adds an item, shows its settings, and deletes it", async () => {
    const { items, hud } = await open();
    const { HudLayoutEditor } = await import("./HudLayoutEditor");
    // jsdom has no canvas: the preview draws into nothing.
    const nothing = new Proxy({}, { get: () => () => nothing, set: () => true });
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(nothing as never);
    render(<HudLayoutEditor />);
    fireEvent.click(screen.getByRole("button", { name: "Add user item" }));
    const [item] = items.getUserItems();
    expect(hud.getHudLayout()[item.id]).toMatchObject({ visible: true });
    fireEvent.change(screen.getByLabelText("Text"), { target: { value: "Payload" } });
    // Selecting one element after another: the list scrolls to it (a promise in newer WebView2s).
    Element.prototype.scrollIntoView = vi.fn(() => Promise.resolve()) as never;
    fireEvent.click(screen.getByText("Clock"));
    fireEvent.click(screen.getByRole("button", { name: "Add user item" }));
    expect(screen.getByLabelText("Text")).toHaveValue("");
    const second = items.getUserItems()[1].id;
    items.deleteUserItem(second);
    fireEvent.click(screen.getByText("Payload"));
    expect(screen.getByLabelText("Text")).toHaveValue("Payload");
    expect(Element.prototype.scrollIntoView).toHaveBeenCalled();
    // Each element is listed on its side of the HUD: the clock right, the new item (in the
    // middle) under the HUD, the speed tape left; settings show in the column on that side.
    const left = document.querySelector(".hud-editor-side.left") as HTMLElement;
    const right = document.querySelector(".hud-editor-side.right") as HTMLElement;
    const center = document.querySelector(".hud-center-bar") as HTMLElement;
    expect(right).toHaveTextContent("Clock");
    expect(center).toHaveTextContent("Payload");
    expect(right.querySelector(".hud-element-detail")).toHaveTextContent("Payload"); // the middle: right column
    expect(left).toHaveTextContent("Speed tape");
    expect(left).not.toHaveTextContent("Clock");
    fireEvent.click(within(left).getAllByText("Speed tape")[0]);
    expect(left.querySelector(".hud-element-detail .detail-title")).toHaveTextContent("Speed tape");
    expect(right.querySelector(".hud-element-detail")).toBeNull();
    fireEvent.click(within(center).getByText("Payload"));
    // Locked: items are neither added nor deleted, and an open question goes.
    const { uiLockStore } = await import("../shell/uiLock");
    fireEvent.click(screen.getByRole("button", { name: "Delete item" }));
    act(() => uiLockStore.set(true));
    expect(screen.queryByRole("button", { name: /Delete it\?/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Delete item" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Add user item" })).toBeDisabled();
    act(() => uiLockStore.set(false));
    // Selecting another item takes the question back.
    let other = "";
    act(() => {
      other = items.addUserItem();
      items.changeUserItem(other, { text: "Other" });
    });
    fireEvent.click(screen.getByRole("button", { name: "Delete item" }));
    expect(screen.getByRole("button", { name: /Delete it\?/ })).toBeInTheDocument();
    fireEvent.click(screen.getByText("Other"));
    expect(screen.queryByRole("button", { name: /Delete it\?/ })).toBeNull();
    act(() => items.deleteUserItem(other));
    fireEvent.click(screen.getAllByText("Payload")[0]);
    fireEvent.click(screen.getByRole("button", { name: "Delete item" }));
    expect(items.getUserItems()).toHaveLength(1); // asks first
    await act(() => new Promise((r) => setTimeout(r, 400)));
    fireEvent.click(screen.getByText("Delete it?"));
    await waitFor(() => expect(items.getUserItems()).toEqual([]));
    expect(hud.getHudLayout()[item.id]).toBeUndefined();
  });
});
