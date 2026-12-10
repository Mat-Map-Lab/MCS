// The web demo's live graphs: samples from the first time they are asked for, an IMU to spot.
import { describe, expect, it } from "vitest";
import { compare } from "../panels/tuning/imu";
import { DemoGraphs, DemoSensors } from "./graphs";
import { DemoPlane } from "./vehicle";

describe("demo graphs", () => {
  it("answers with what is new since the last time", () => {
    const plane = new DemoPlane(() => {});
    const sensors = new DemoSensors();
    const graphs = new DemoGraphs();
    const ids = ["pitch", "navPitch", "imu1GyroX", "imu2GyroX", "imu3GyroX", "nothing"];
    const ask = (now: number, after: number) => graphs.read(now, { sysid: 1, ids, after, hz: null });
    expect(ask(0, 0).series.every((s) => !s.t.length)).toBe(true);
    for (let i = 1; i <= 50; i++) {
      plane.step(0.1);
      const v = plane.snapshot();
      graphs.record(i * 100, { ...v.readouts, ...sensors.values(plane, v, 0.1) });
    }
    const all = ask(5000, 0);
    expect(all.series.map((s) => s.t.length)).toEqual([50, 50, 50, 50, 50, 0]);
    expect(ask(5000, all.next).series[0].t).toEqual([]);
    expect(compare(all.series.slice(2, 5), 5000).odd).toBe(2);
    graphs.clear();
    expect(ask(5000, 0).epoch).not.toBe(all.epoch);
  });
});
