// Component test: SYSTEM > Settings > Spoken alerts saves each choice (lengths in SI, typed in the
// chosen unit) and greys out the details while alerts are off, as they are until turned on.
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

describe("spoken alerts setting", () => {
  it("saves the choices", async () => {
    localStorage.clear();
    const { setUnit } = await import("../core/units");
    setUnit("alt", "ft");
    const { getSpokenAlerts } = await import("../core/spokenAlerts");
    const { SpokenAlertsSetting } = await import("./SpokenAlertsSetting");
    render(<SpokenAlertsSetting />);
    const master = screen.getByRole("checkbox", { name: /Read out vehicle alerts/ });
    expect(master).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: /Armed \/ disarmed/ })).toBeDisabled();
    fireEvent.click(master);
    expect(getSpokenAlerts().enabled).toBe(true);

    fireEvent.click(screen.getByRole("checkbox", { name: /Waypoint reached/ }));
    fireEvent.change(screen.getByRole("combobox", { name: /Vehicle messages/ }), { target: { value: "4" } });
    fireEvent.change(screen.getByRole("spinbutton", { name: "Low battery volts" }), { target: { value: "10.5" } });
    const alt = screen.getByRole("textbox", { name: /Altitude callout every/ });
    expect(screen.getByRole("textbox", { name: /Distance callout every/ })).not.toBe(alt);
    fireEvent.focus(alt);
    fireEvent.change(alt, { target: { value: "100" } });
    fireEvent.blur(alt);
    const s = getSpokenAlerts();
    expect(s).toMatchObject({ enabled: true, waypoint: true, messages: 4, batteryVoltage: 10.5 });
    expect(s.altStep).toBeCloseTo(30.48);

    fireEvent.click(master);
    expect(getSpokenAlerts().enabled).toBe(false);
    expect(screen.getByRole("checkbox", { name: /Armed \/ disarmed/ })).toBeDisabled();
  });

  it("shows a broken saved rate (an imported profile's null) as normal", async () => {
    localStorage.clear();
    const { setSetting } = await import("../core/settings");
    const { VOICE_KEY, getVoiceSetting } = await import("../core/speech");
    setSetting(VOICE_KEY, { voice: "", rate: null });
    const { SpokenAlertsSetting } = await import("./SpokenAlertsSetting");
    render(<SpokenAlertsSetting />);
    expect(screen.getByText("1.0×")).toBeInTheDocument();
    expect(getVoiceSetting().rate).toBe(1);
  });
});
