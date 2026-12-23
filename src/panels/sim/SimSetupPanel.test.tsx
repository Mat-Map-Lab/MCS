import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";

describe("Simulator: parameter file", () => {
  it("goes to the simulator trimmed, says saved values stay unless reset, and ✕ clears it", async () => {
    const app = await startApp({ reply: (cmd) => (cmd === "sitl_frames" ? [] : cmd === "terrain_elevations" ? [null] : undefined) });
    const { SimSetupPanel } = await import("./SimSetupPanel");
    render(<SimSetupPanel />);
    const field = await screen.findByPlaceholderText("The physics model's defaults only");
    const hint = /Values already saved on the simulated vehicle stay/;
    expect(screen.queryByText(hint)).toBeNull();

    fireEvent.change(field, { target: { value: "  C:\\Models\\Extra 300\\Extra 300.parm " } });
    expect(await screen.findByText(hint)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: "Reset parameters" }));
    await waitFor(() => expect(screen.queryByText(hint)).toBeNull());

    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() =>
      expect(app.commands().find((c) => c.cmd === "sitl_start")?.args.options).toMatchObject({
        paramsFile: "C:\\Models\\Extra 300\\Extra 300.parm",
        wipe: true,
      }),
    );

    fireEvent.click(screen.getByTitle("Use the physics model's defaults only"));
    await waitFor(() => expect(field).toHaveValue(""));
  });
});
