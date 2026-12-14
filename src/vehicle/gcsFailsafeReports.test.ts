// The vehicles' GCS failsafe reports: each firmware's texts, the newest wins, kept per vehicle and
// per link (an earlier link's report never speaks for a vehicle reusing its system id), and apart
// from the message log (clearing it keeps them).
import { describe, expect, it } from "vitest";
import { startApp } from "../test/harness";

describe("GCS failsafe reports", () => {
  it("reads each firmware's on / cleared texts; the newest wins; per vehicle and per link", async () => {
    const app = await startApp();
    const r = await import("./gcsFailsafeReports");
    const on = (text: string, sysid = 1) => {
      r.noteStatusText(sysid, text, 1);
      return r.gcsFailsafeReport(sysid, r.gcsFailsafeStore.get(), 1)?.on;
    };
    for (const t of ["GCS Failsafe On: RTL", "GCS Failsafe On: switched to RTL", "GCS Failsafe", "GCS Failsafe - Disarming", "GCS + Battery Failsafe - Continuing Landing", "MYGCS: heartbeat lost"]) {
      expect(on("GCS Failsafe Cleared")).toBe(false);
      expect(on(t), t).toBe(true);
    }
    expect(on("GCS Failsafe Off")).toBe(false); // Plane 4.5
    expect(on("PreArm: RC not calibrated")).toBe(false); // other texts change nothing
    expect(on("RC Short Failsafe On")).toBe(false);
    expect(on("GCS Failsafe", 2)).toBe(true);
    expect(r.gcsFailsafeReport(1, r.gcsFailsafeStore.get(), 1)?.on).toBe(false);
    // Another link: no report until that link brings one.
    expect(r.gcsFailsafeReport(2, r.gcsFailsafeStore.get(), 2)).toBeUndefined();

    // From the vehicle's status-text event, on the current link; clearing the message log keeps it.
    await r.startGcsFailsafeReports();
    await app.emit("status-text", { sysid: 3, severity: 4, text: "GCS Failsafe On: RTL", time: 0 });
    app.telemetry.messagesStore.set([]);
    expect(r.gcsFailsafeReport(3)?.text).toBe("GCS Failsafe On: RTL");
  });
});
