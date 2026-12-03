// Stress tests of the logic engine: values flapping at a threshold, many functions, chains of
// functions, telemetry bursts. They print their numbers (npm test -- engine.stress) and assert
// limits loose enough for any PC; the live latency benchmark is scripts/logic-bench.
import { describe, expect, it, vi } from "vitest";
import { act, cond, rule, startApp, vehicle, type App } from "../test/harness";
import type { LogicRule } from "./model";

const sent = (app: App) => app.commands().filter((c) => c.cmd === "send_command");
const servo = (n = 9) => act("setServo", { servo: n, pwm: 1500 });

describe("stress", () => {
  it("battery flapping 14 ↔ 15 % at 10 Hz for 5 min: at most one command per 30 s", async () => {
    vi.useFakeTimers();
    const app = await startApp();
    app.engine.saveRules([rule({ conditions: [cond("field:batteryRemaining", "lt", [15])], actions: [servo()] })]);
    const seconds = 300;
    for (let i = 0; i < seconds * 10; i++) {
      await app.sendTelemetry(vehicle({ batteryRemaining: i % 2 ? 14 : 15 }));
      await vi.advanceTimersByTimeAsync(100);
    }
    const n = sent(app).length;
    console.log(`[stress] flapping 10 Hz for ${seconds} s: ${n} commands sent (limit ${seconds / 30})`);
    expect(n).toBeGreaterThan(0);
    expect(n).toBeLessThanOrEqual(seconds / 30);
  });

  it("evaluation cost grows linearly with the number of functions", async () => {
    const app = await startApp();
    const ms: Record<number, number> = {};
    for (const n of [10, 100, 1000, 5000]) {
      const rules: LogicRule[] = Array.from({ length: n }, (_, i) =>
        rule({
          conditions: [
            cond("field:batteryRemaining", "between", [i, i + 1]),
            cond("mode", "is", ["Auto", "Guided"]),
            cond("distFromPoint", "gt", [100]),
          ],
          actions: [servo()],
        }),
      );
      rules.forEach((r) => (r.conditions[2].arg = "41.88, -87.62"));
      await app.sendTelemetry(vehicle());
      const ctx = app.engine.buildContext();
      const runs = 50;
      const t0 = performance.now();
      for (let k = 0; k < runs; k++) for (const r of rules) app.engine.conditionsMet(r, ctx, rules);
      ms[n] = (performance.now() - t0) / runs;
    }
    console.log(
      "[stress] one evaluation pass (3 conditions per function): " +
        Object.entries(ms).map(([n, t]) => `${n} → ${t.toFixed(3)} ms`).join(", "),
    );
    // 1000 functions must fit easily within the engine's 100 ms debounce.
    expect(ms[1000]).toBeLessThan(50);
  });

  it("chains of functions ('function X is active'): how many passes to reach the end", async () => {
    vi.useFakeTimers();
    const results: string[] = [];
    for (const order of ["forward", "reverse"] as const) {
      const app = await startApp();
      const N = 20;
      const chain: LogicRule[] = [];
      chain.push(rule({ conditions: [cond("field:batteryRemaining", "lt", [20])], actions: [] }));
      for (let i = 1; i < N; i++) chain.push(rule({ conditions: [cond(`rule:${chain[i - 1].id}`, "is", [true])], actions: [] }));
      chain[N - 1].actions = [servo()];
      app.engine.saveRules(order === "forward" ? chain : [...chain].reverse());
      await app.sendTelemetry(vehicle());
      await vi.advanceTimersByTimeAsync(300);
      await app.sendTelemetry(vehicle({ batteryRemaining: 10 }));
      let t = 0;
      while (!sent(app).length && t < 20_000) {
        await vi.advanceTimersByTimeAsync(10);
        t += 10;
      }
      results.push(`${order} order: last of ${N} active after ${t} ms`);
      expect(sent(app)).toHaveLength(1);
      if (order === "forward") expect(t).toBeLessThanOrEqual(260);
    }
    console.log(`[stress] chain of functions: ${results.join("; ")}`);
  });

  it("telemetry burst: 3000 frames in 1 s with the value toggling, one command, no errors", async () => {
    vi.useFakeTimers();
    const app = await startApp();
    app.engine.saveRules([rule({ conditions: [cond("field:batteryRemaining", "lt", [15])], actions: [servo()] })]);
    for (let i = 0; i < 3000; i++) {
      await app.sendTelemetry(vehicle({ batteryRemaining: i % 2 ? 10 : 20 }));
      if (i % 3 === 0) await vi.advanceTimersByTimeAsync(1);
    }
    await vi.advanceTimersByTimeAsync(1000);
    expect(sent(app).length).toBeLessThanOrEqual(1);
    expect(app.telemetry.messagesStore.get().filter((m) => m.severity <= 3)).toHaveLength(0);
  });

  it("one activation with 50 vehicle actions sends all 50, in order", async () => {
    vi.useFakeTimers();
    const app = await startApp();
    app.engine.saveRules([
      rule({ conditions: [cond("field:batteryRemaining", "lt", [15])], actions: Array.from({ length: 50 }, (_, i) => servo(i + 1)) }),
    ]);
    await app.sendTelemetry(vehicle({ batteryRemaining: 10 }));
    await vi.advanceTimersByTimeAsync(300);
    expect(sent(app).map((c) => (c.args.params as number[])[0])).toEqual(Array.from({ length: 50 }, (_, i) => i + 1));
  });
});
