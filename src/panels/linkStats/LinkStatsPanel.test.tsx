// Component test: the Link Stats panel polls Rust (mocked) once a second, shows Mission Planner's
// totals, the link's health, the radio's report and a trend per copy; Reset asks Rust to start over.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, type App } from "../../test/harness";
import type { LinkSecond, LinkStatsSnapshot } from "../../core/types";
import { bytesText, health, trendSeries } from "./LinkStatsPanel";

let app: App;
let Panel: typeof import("./LinkStatsPanel").LinkStatsPanel;

const second = (over: Partial<LinkSecond> = {}): LinkSecond => ({
  rxBytes: 1500,
  rxPackets: 50,
  lost: 0,
  txBytes: 30,
  txPackets: 1,
  maxGapMs: 60,
  radio: null,
  ...over,
});

const snap = (over: Partial<LinkStatsSnapshot> = {}): LinkStatsSnapshot => ({
  epoch: 7,
  closed: false,
  countedMs: 125_000,
  rxBytes: 32_250,
  rxPackets: 1068,
  lost: 13,
  txBytes: 815,
  txPackets: 40,
  rxBytesPerSec: 1560,
  rxPacketsPerSec: 51,
  txBytesPerSec: 23,
  txPacketsPerSec: 1,
  quality: 98,
  qualityTotal: 98.8,
  maxGapMs: 248,
  silenceMs: 20,
  radio: null,
  senders: [{ sysid: 1, compid: 1, mavType: "QUADROTOR", packets: 1060, lost: 13, quality: 98, packetsPerSec: 50 }],
  history: [second(), second({ lost: 5, rxPackets: 45 }), second()],
  ...over,
});

let answer: LinkStatsSnapshot;

beforeEach(async () => {
  vi.useFakeTimers();
  localStorage.clear();
  answer = snap();
  app = await startApp({ reply: (cmd) => (cmd === "link_stats" ? answer : undefined) });
  Panel = (await import("./LinkStatsPanel")).LinkStatsPanel;
});

const settle = (ms = 0) => reactAct(() => vi.advanceTimersByTimeAsync(ms));

describe("Link Stats panel", () => {
  it("shows the totals, rates and quality Mission Planner shows", async () => {
    render(<Panel />);
    await settle();
    expect(screen.getByText("Good link")).toBeInTheDocument();
    expect(screen.getByText("32.3 kB")).toBeInTheDocument();
    expect(screen.getByText("248 ms")).toBeInTheDocument();
    expect(screen.getByText("QUADROTOR")).toBeInTheDocument();
    expect(screen.getByLabelText("Link quality")).toHaveTextContent("98%");
  });

  it("polls once a second and says when the link goes silent", async () => {
    render(<Panel />);
    await settle();
    answer = snap({ silenceMs: 4200 });
    await settle(1000);
    expect(screen.getByText("No packets for 4.2 s")).toBeInTheDocument();
  });

  it("shows the radio's report only when there is one", async () => {
    render(<Panel />);
    await settle();
    expect(screen.queryByText("Radio")).toBeNull();
    answer = snap({
      radio: { levels: { rssi: 200, remrssi: 180, noise: 10, remnoise: 20 }, localSnrDb: 100, remoteSnrDb: 84.2, rxerrors: 3, fixed: 1, txbuf: 40, ageMs: 500 },
    });
    await settle(1000);
    expect(screen.getByText("Radio")).toBeInTheDocument();
    expect(screen.getByText("100 / 84 dB")).toBeInTheDocument();
    expect(screen.getByText("40%")).toHaveClass("warn");
  });

  it("keeps the chosen trend, and Reset asks Rust to start over", async () => {
    render(<Panel />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Throughput" }));
    expect(screen.getByLabelText("Throughput trend")).toBeInTheDocument();
    expect(localStorage.getItem("mcs.linkStats.trend")).toContain("throughput");
    fireEvent.click(screen.getByRole("button", { name: "Signal" }));
    expect(screen.getByText(/No telemetry radio report/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    await settle();
    // The counting shown, so a newer link's isn't cleared.
    expect(app.calls.find((c) => c.cmd === "link_stats_reset")?.args).toEqual({ epoch: 7 });
  });

  it("a stored trend, span or layout it doesn't know (an imported profile) reads as the default", async () => {
    localStorage.setItem("mcs.linkStats.trend", JSON.stringify("unknown"));
    localStorage.setItem("mcs.linkStats.span", JSON.stringify(0));
    localStorage.setItem("mcs.linkStats.view", JSON.stringify("tiny"));
    render(<Panel />);
    await settle();
    expect(screen.getByLabelText("Quality trend")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "5 min" })).toHaveClass("active");
    expect(screen.getByRole("tab", { name: "Full" })).toHaveAttribute("aria-selected", "true");
  });

  it("says when the link closed", async () => {
    answer = snap({ closed: true });
    render(<Panel />);
    await settle();
    expect(screen.getByText("Link closed")).toBeInTheDocument();
  });

  it("Compact shows just the main numbers, and is kept", async () => {
    answer = snap({
      radio: { levels: { rssi: 200, remrssi: 180, noise: 10, remnoise: 20 }, localSnrDb: 100, remoteSnrDb: 84.2, rxerrors: 3, fixed: 1, txbuf: 40, ageMs: 500 },
    });
    render(<Panel />);
    await settle();
    expect(screen.getByRole("tab", { name: "Full" })).toHaveAttribute("aria-selected", "true");
    fireEvent.click(screen.getByRole("tab", { name: "Compact" }));
    expect(screen.getByRole("tab", { name: "Compact" })).toHaveAttribute("aria-selected", "true");
    expect(localStorage.getItem("mcs.linkStats.view")).toContain("compact");
    // Mission Planner's numbers, and the radio's margin and buffer.
    expect(screen.getByText("1.56 kB")).toBeInTheDocument();
    expect(screen.getByText("23 B")).toBeInTheDocument();
    expect(screen.getByText("13")).toHaveClass("warn");
    expect(screen.getByText("248 ms")).toBeInTheDocument();
    expect(screen.getByText("100 / 84 dB")).toBeInTheDocument();
    // Not the totals, trends or senders.
    expect(screen.queryByText("32.3 kB")).toBeNull();
    expect(screen.queryByRole("button", { name: "Throughput" })).toBeNull();
    expect(screen.queryByText("QUADROTOR")).toBeNull();
    expect(screen.getByRole("button", { name: "Reset" })).toBeInTheDocument();
  });
});

describe("link stats helpers", () => {
  it("reads health from recent quality and silence", () => {
    expect(health(snap({ rxPackets: 0 })).level).toBe("none");
    expect(health(snap({ quality: 90 })).level).toBe("fair");
    expect(health(snap({ quality: 50 })).level).toBe("poor");
  });

  it("formats bytes", () => {
    expect([bytesText(815), bytesText(1560), bytesText(32_250), bytesText(2_500_000)]).toEqual(["815 B", "1.56 kB", "32.3 kB", "2.50 MB"]);
  });

  it("draws quality per second, a silent second as a break", () => {
    const { series } = trendSeries("quality", [second({ rxPackets: 45, lost: 5 }), second({ rxPackets: 0, lost: 0 })], ["a", "b"]);
    const received = series.find((s) => s.label === "Received")!;
    expect(received.values).toEqual([90, null]);
  });

  it("draws signal under the noise below 0 dB (no fixed floor)", () => {
    const r = trendSeries("signal", [second({ radio: { rssi: 10, remrssi: 10, noise: 20, remnoise: 20 } })], ["a", "b"]);
    expect(r.min).toBeUndefined();
    expect(r.series[0].values[0]).toBeLessThan(0);
  });
});
