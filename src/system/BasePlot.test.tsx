// The RTK page's base plot: the base's survey fixes are kept (once each), time mode's fixed
// position isn't a sample, and a new survey-in starts the plot over.
import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { BaseFix, RtkStatus } from "../core/types";
import { BasePlot, recordBaseFix, resetBaseHistory } from "./BasePlot";

const fix = (itowMs: number, over: Partial<BaseFix> = {}): BaseFix => ({
  itowMs,
  fixType: "fix3d",
  fixOk: true,
  satellites: 31,
  lat: 39.4937868 + itowMs * 1e-9,
  lon: -76.1571128,
  heightM: -11.668,
  hAccM: 1.25,
  ...over,
});

const status = (baseFix: BaseFix | null, surveyInStarts = 1): RtkStatus =>
  ({
    state: "connected",
    source: "base GPS on COM77 at 115200",
    canConfigure: true,
    surveyInStarts,
    baseFix,
  }) as RtkStatus;

const positions = () => screen.queryByText(/\d+ positions?/)?.textContent;

afterEach(resetBaseHistory);

describe("BasePlot", () => {
  it("plots each survey fix once, not time mode's fixed position", () => {
    recordBaseFix(status(fix(1000)));
    recordBaseFix(status(fix(1000)));
    recordBaseFix(status(fix(2000)));
    recordBaseFix(status(fix(3000, { fixType: "timeOnly" })));
    recordBaseFix(status(fix(4000, { fixOk: false })));
    const { unmount } = render(<BasePlot status={status(fix(4000, { fixOk: false }))} />);
    expect(positions()).toBe("2 positions");
    expect(screen.getByText(/31 satellites, horizontal accuracy ±1.25 m/)).toBeInTheDocument();
    unmount();
  });

  it("starts over on a new survey-in", () => {
    recordBaseFix(status(fix(1000)));
    recordBaseFix(status(fix(2000)));
    render(<BasePlot status={status(fix(3000), 2)} />);
    expect(positions()).toBe("1 position");
  });

  it("says when the base sends no fixes, and hides for a source that isn't a base", () => {
    const { unmount } = render(<BasePlot status={status(null)} />);
    expect(screen.getByText("No fixes from the base yet.")).toBeInTheDocument();
    unmount();
    const { container } = render(<BasePlot status={{ ...status(fix(1)), canConfigure: false }} />);
    expect(container).toBeEmptyDOMElement();
  });
});
