// The Flight Map's right-click menu (FlightMenu.tsx), shared by its 2D map and 3D view.
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, vehicle, type App } from "../../test/harness";

let app: App;
beforeEach(async () => {
  app = await startApp();
  await app.sendTelemetry(vehicle());
});

async function open(onEditPlan?: () => void) {
  const { FlightMenu } = await import("./FlightMenu");
  const on = { alt: vi.fn(), jump: vi.fn(), close: vi.fn() };
  render(
    <FlightMenu
      menu={{ x: 0, y: 0, lat: 41.86, lon: -87.6 }}
      container={null}
      measure={null}
      measuring={{ measuring: false, shown: false }}
      onAskAlt={on.alt}
      onJump={on.jump}
      onEditPlan={onEditPlan}
      onClose={on.close}
    />,
  );
  return on;
}

describe("the Flight Map's menu", () => {
  it("Edit plan switches the map and closes; it isn't offered without a way to", async () => {
    const edit = vi.fn();
    const on = await open(edit);
    fireEvent.click(screen.getByRole("menuitem", { name: "Edit plan" }));
    expect(edit).toHaveBeenCalledTimes(1);
    expect(on.close).toHaveBeenCalled();
    cleanup();
    await open();
    expect(screen.queryByRole("menuitem", { name: "Edit plan" })).toBeNull();
  });

  it("Clear track empties the track and closes", async () => {
    const { trackStore } = await import("./track");
    const clear = vi.spyOn(trackStore, "clear");
    const on = await open();
    fireEvent.click(screen.getByRole("menuitem", { name: "Clear track" }));
    expect(clear).toHaveBeenCalledTimes(1);
    expect(on.close).toHaveBeenCalled();
  });

  it("offers Fly To Here, its altitude window for the point clicked, and Jump to", async () => {
    const on = await open();
    expect(screen.getByRole("menuitem", { name: /Fly To Here$/ })).toBeTruthy();
    fireEvent.click(await screen.findByRole("menuitem", { name: "Fly To Here Alt…" }));
    expect(on.alt).toHaveBeenCalledWith({ lat: 41.86, lon: -87.6 });
    fireEvent.click(screen.getByRole("menuitem", { name: /Jump to/ }));
    expect(on.jump).toHaveBeenCalled();
  });
});
