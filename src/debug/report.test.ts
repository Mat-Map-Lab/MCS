// Issue reports: what goes in the text, and the GitHub link when the report is too long for one.
import { describe, expect, it } from "vitest";
import type { LogLine } from "../core/types";
import { MAX_URL, type ReportInput, newIssueUrl, reportText } from "./report";

const line = (seq: number, text: string): LogLine => ({ seq, timeMs: 0, level: "warn", target: "mcs_map::tiles", text });

const base: ReportInput = {
  summary: "Map goes blank",
  whatHappened: "Zoomed in and the map went gray.",
  steps: "",
  version: "0.1.0",
  commit: "abcdef1234567",
  dirty: false,
  platform: "windows x86_64",
  vehicle: "not connected",
  log: [line(1, "tile 12/1/2 failed")],
  crashLog: "thread 'x' panicked at y",
  network: "network: Online\n  OpenStreetMap: 12 sent, 0 failed, 0 held back",
};

describe("reportText", () => {
  it("has the description, system facts, log and crash log", () => {
    const t = reportText(base);
    expect(t).toContain("Zoomed in and the map went gray.");
    expect(t).toContain("MCS 0.1.0 (commit abcdef1)");
    expect(t).toContain("Platform: windows x86_64");
    expect(t).toContain("WARN  mcs_map::tiles: tile 12/1/2 failed");
    expect(t).toContain("thread 'x' panicked at y");
    expect(t).toContain("### Network\n```\nnetwork: Online\n  OpenStreetMap: 12 sent");
    expect(t).not.toContain("Steps to reproduce"); // left empty
  });

  it("can't be broken out of its code blocks by a log line", () => {
    const t = reportText({ ...base, network: undefined, log: [line(1, "```\n# not a heading")], crashLog: null });
    expect(t.match(/```/g)).toHaveLength(2);
  });
});

describe("newIssueUrl", () => {
  it("puts the whole report in the link when it fits", () => {
    const { url, full } = newIssueUrl("https://github.com/o/r", base);
    expect(full).toBe(true);
    expect(url.startsWith("https://github.com/o/r/issues/new?title=Map%20goes%20blank&body=")).toBe(true);
    expect(decodeURIComponent(url.split("&body=")[1])).toBe(reportText(base));
  });

  it("leaves the logs out (to be pasted) when the link would be too long", () => {
    const log = Array.from({ length: 200 }, (_, i) => line(i, `a long log line number ${i} `.repeat(4)));
    const { url, full } = newIssueUrl("https://github.com/o/r", { ...base, log });
    expect(full).toBe(false);
    expect(url.length).toBeLessThanOrEqual(MAX_URL);
    const body = decodeURIComponent(url.split("&body=")[1]);
    expect(body).toContain("Zoomed in and the map went gray.");
    expect(body).not.toContain("a long log line");
    expect(body).toContain("paste it here");
  });
});
