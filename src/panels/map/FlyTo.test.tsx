// Component test: the DATA map's "Fly To Here" / "Fly To Here Alt" send the clicked point to the
// vehicle (fly_to: Rust switches to Guided, then sends the guided target), at the current
// altitude or at the one typed, in the frame chosen (starting as the Waypoints tab's).
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { VehicleState } from "../../core/types";
import { startApp, vehicle, type App } from "../../test/harness";

let app: App;
const POINT = { lat: -35.3632621, lon: 149.1652374 };

async function start(v: VehicleState | null, settings: Record<string, unknown> = {}) {
  // Rust's fly_to answers with the Guided mode number (ArduPlane: 15).
  app = await startApp({ reply: (cmd) => (cmd === "fly_to" ? 15 : undefined) });
  const { setSetting } = await import("../../core/settings");
  for (const [k, val] of Object.entries(settings)) setSetting(k, val);
  if (v) await app.sendTelemetry(v);
  return import("./FlyTo");
}

const flyTos = () =>
  app
    .commands()
    .filter((c) => c.cmd === "fly_to")
    .map((c) => c.args);

beforeEach(() => {
  vi.useRealTimers();
});

describe("Fly To Here (map right-click menu)", () => {
  it("asks once more, then flies to the point at the current altitude, relative to home", async () => {
    const { FlyToMenuItems } = await start(vehicle({ altRel: 123.4 }));
    const done = vi.fn();
    render(
      <div className="context-menu">
        <FlyToMenuItems point={POINT} onAskAlt={() => {}} done={done} />
      </div>,
    );
    const btn = screen.getByRole("menuitem", { name: /Fly To Here$/ });
    await waitFor(() => expect(btn).not.toBeDisabled());
    fireEvent.click(btn);
    expect(flyTos()).toEqual([]); // first click only asks
    expect(btn).toHaveTextContent("Fly here? Click again");
    fireEvent.click(btn);
    await waitFor(() => expect(flyTos()).toEqual([{ sysid: 1, lat: POINT.lat, lon: POINT.lon, alt: 123.4, frame: 3 }]));
    expect(done).toHaveBeenCalled();
    // The map's green pin: the point, until the vehicle leaves Guided mode 15.
    const { guidedTargetStore } = await import("./guidedTarget");
    await waitFor(() => expect(guidedTargetStore.get().get(1)).toMatchObject({ ...POINT, alt: 123.4, frame: 3, mode: 15 }));
  });

  it("is off without a connected ArduPilot vehicle", async () => {
    const { FlyToMenuItems } = await start(vehicle({ firmware: "Px4" }));
    render(<FlyToMenuItems point={POINT} onAskAlt={() => {}} done={() => {}} />);
    await waitFor(() =>
      expect(screen.getByRole("menuitem", { name: /Fly To Here$/ })).toHaveAttribute("title", "Fly To Here works with ArduPilot vehicles only for now"),
    );
    expect(screen.getByRole("menuitem", { name: /Fly To Here$/ })).toBeDisabled();
    expect(screen.getByRole("menuitem", { name: "Fly To Here Alt…" })).toBeDisabled();
  });

  it("Fly To Here Alt opens the altitude window", async () => {
    const { FlyToMenuItems } = await start(vehicle());
    const onAskAlt = vi.fn();
    const done = vi.fn();
    render(<FlyToMenuItems point={POINT} onAskAlt={onAskAlt} done={done} />);
    await waitFor(() => expect(screen.getByRole("menuitem", { name: "Fly To Here Alt…" })).not.toBeDisabled());
    fireEvent.click(screen.getByRole("menuitem", { name: "Fly To Here Alt…" }));
    expect(onAskAlt).toHaveBeenCalled();
    expect(done).toHaveBeenCalled();
    expect(flyTos()).toEqual([]);
  });
});

describe("Fly To Here Alt (the altitude window)", () => {
  it("starts in the Waypoints tab's frame with the current altitude; Enter flies at the typed one", async () => {
    const { FlyToAltDialog } = await start(vehicle({ altMsl: 612, altRel: 30 }), { "plan.defaultFrame": 0 });
    const onClose = vi.fn();
    render(<FlyToAltDialog point={POINT} doc={document} onClose={onClose} />);
    expect(screen.getByLabelText("Altitude frame")).toHaveValue("0");
    await waitFor(() => expect(screen.getByLabelText("Altitude")).toHaveValue("612"));
    expect(screen.getByLabelText("Altitude")).toHaveFocus();
    fireEvent.change(screen.getByLabelText("Altitude"), { target: { value: "650" } });
    fireEvent.keyDown(screen.getByLabelText("Altitude"), { key: "Enter" });
    await waitFor(() => expect(flyTos()).toEqual([{ sysid: 1, lat: POINT.lat, lon: POINT.lon, alt: 650, frame: 0 }]));
    expect(onClose).toHaveBeenCalled();
  });

  it("takes the altitude in the user's units, in the frame picked", async () => {
    const { FlyToAltDialog } = await start(vehicle({ altRel: 30.48 }), { "units.v2": { alt: "ft" } });
    render(<FlyToAltDialog point={POINT} doc={document} onClose={() => {}} />);
    expect(screen.getByLabelText("Altitude frame")).toHaveValue("3"); // default: Relative
    await waitFor(() => expect(screen.getByLabelText("Altitude")).toHaveValue("100")); // 30.48 m = 100 ft
    expect(screen.getByText("ft")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Altitude frame"), { target: { value: "10" } });
    expect(screen.getByLabelText("Altitude")).toHaveValue(""); // height above terrain isn't known here
    expect(screen.getByRole("button", { name: "Fly" })).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Altitude"), { target: { value: "250" } });
    fireEvent.click(screen.getByRole("button", { name: "Fly" }));
    await waitFor(() => expect(flyTos()).toHaveLength(1));
    expect(flyTos()[0].frame).toBe(10);
    expect(flyTos()[0].alt as number).toBeCloseTo(76.2, 5); // 250 ft
  });

  it("Esc or Cancel closes it without sending anything", async () => {
    const { FlyToAltDialog } = await start(vehicle());
    const onClose = vi.fn();
    render(<FlyToAltDialog point={POINT} doc={document} onClose={onClose} />);
    fireEvent.keyDown(screen.getByLabelText("Altitude"), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalledTimes(2);
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(flyTos()).toEqual([]);
  });

  it("a failure is reported in Messages", async () => {
    app = await startApp({
      reply: (cmd) => (cmd === "fly_to" ? Promise.reject("the vehicle didn't switch to Guided (still in FBWA); no point was sent") : undefined),
    });
    await app.sendTelemetry(vehicle());
    const { flyTo } = await import("./FlyTo");
    const { messagesStore } = await import("../../core/telemetry");
    const { guidedTargetStore } = await import("./guidedTarget");
    await flyTo(vehicle(), POINT, 100, 3);
    expect(guidedTargetStore.get().size).toBe(0); // no pin for a point that wasn't sent
    expect(messagesStore.get()[0]?.text).toMatch(/^Fly to -35\.3632621, 149\.1652374 at 100 m \(Relative\) failed: .*didn't switch to Guided/);
  });
});
