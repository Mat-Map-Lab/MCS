// SYSTEM > Settings > This GCS ID: 255 by default, sent to Rust at start and when changed, kept;
// a bad id is refused; the vehicle's SYSID_MYGCS is compared when its parameters are read.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { startApp, vehicle } from "../test/harness";

const settle = () => act(() => new Promise((r) => setTimeout(r, 0)));

describe("This GCS ID", () => {
  it("is 255 by default; a new id reaches Rust and is kept; 0 is refused", async () => {
    localStorage.clear();
    const app = await startApp();
    const { applyGcsSysid } = await import("../core/gcsSysid");
    const { GcsSysidSetting } = await import("./GcsSysidSetting");
    await applyGcsSysid();
    render(<GcsSysidSetting />);
    const input = screen.getByLabelText(/system id/) as HTMLInputElement;
    expect(input.value).toBe("255");
    expect(screen.getByRole("button", { name: "Default" })).toBeDisabled();

    fireEvent.change(input, { target: { value: "0" } });
    fireEvent.blur(input);
    await settle();
    expect(screen.getByText(/whole number from 1 to 255/)).toBeInTheDocument();
    expect(input.value).toBe("255");

    fireEvent.change(input, { target: { value: "200" } });
    fireEvent.blur(input);
    await settle();
    expect(localStorage.getItem("mcs.conn.gcsSysid")).toBe("200");
    await applyGcsSysid();
    expect(app.commands().filter((c) => c.cmd === "set_gcs_sysid").map((c) => c.args.sysid)).toEqual([255, 200, 200]);

    fireEvent.click(screen.getByRole("button", { name: "Default" }));
    await settle();
    expect(localStorage.getItem("mcs.conn.gcsSysid")).toBe("255");
  });

  it("says when the vehicle's SYSID_MYGCS isn't this id", async () => {
    localStorage.clear();
    localStorage.setItem("mcs.conn.gcsSysid", "200");
    const v = vehicle();
    const app = await startApp({
      reply: (cmd) =>
        cmd === "params_download" ? { params: [{ name: "SYSID_MYGCS", value: 255, ptype: 4, default: null }], hasDefaults: false, via: "ftp" } : undefined,
    });
    await app.sendTelemetry(v);
    const ps = await import("../vehicle/paramStore");
    await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
    const { GcsSysidSetting } = await import("./GcsSysidSetting");
    render(<GcsSysidSetting />);
    expect(screen.getByText(/SYSID_MYGCS is 255, not 200/)).toBeInTheDocument();
    expect(screen.queryByText(/SYSID_ENFORCE/)).toBeNull();
  });

  it("with SYSID_ENFORCE on, says the vehicle ignores parameter writes from this id too", async () => {
    localStorage.clear();
    localStorage.setItem("mcs.conn.gcsSysid", "254");
    const v = vehicle();
    const params = [
      { name: "SYSID_MYGCS", value: 255, ptype: 4, default: null },
      { name: "SYSID_ENFORCE", value: 1, ptype: 2, default: null },
    ];
    const app = await startApp({ reply: (cmd) => (cmd === "params_download" ? { params, hasDefaults: false, via: "ftp" } : undefined) });
    await app.sendTelemetry(v);
    const ps = await import("../vehicle/paramStore");
    await ps.refreshParams({ sysid: v.sysid, compid: v.compid });
    const { GcsSysidSetting } = await import("./GcsSysidSetting");
    render(<GcsSysidSetting />);
    expect(screen.getByText(/With SYSID_ENFORCE on it ignores everything this GCS sends, parameter writes too: set this id back to 255/)).toBeInTheDocument();
  });
});
