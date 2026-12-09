// Component test: SYSTEM > Settings > Parameter dictionary lists the dictionaries on this PC per
// vehicle type, downloads a release, removes one (asking first), and exports / imports the ones
// chosen per vehicle type and version.
import { act as reactAct, fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { DocsCatalog, DocsFile } from "../core/types";
import { startApp } from "../test/harness";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

const FILE: DocsFile = { firmware: "ArduPlane", version: "4.5.7", date: "2026-11-30", data: "H4sI" };
const doc = (firmware: DocsFile["firmware"], version: string | null, date = "2026-11-30"): DocsFile => ({ firmware, version, date, data: "H4sI" });
/** What this PC has (param_docs_export). */
const ON_PC = [doc("ArduCopter", "4.4.4"), FILE, doc("ArduPlane", null), doc("ArduPlane", "4.7.1")];

/** `disk`: files the dialogs and text_file_read / _write see, by path. */
async function open(disk: Map<string, string> = new Map()) {
  const have = new Set(["4.5.7", "4.7.1"]);
  let latest: string | null = "2026-11-30";
  const catalog = (): DocsCatalog[] => [
    {
      firmware: "ArduPlane",
      latestDate: latest,
      releases: ["4.7.1", "4.6.3", "4.5.7"].map((version) => ({ version, cached: have.has(version) })),
      listed: true,
    },
  ];
  const app = await startApp({
    reply: (cmd, a) => {
      if (cmd === "param_docs_catalog") return catalog();
      if (cmd === "param_docs_download") {
        have.add(a.version as string);
        return null;
      }
      if (cmd === "param_docs_export") return ON_PC;
      if (cmd === "param_docs_import") return (a.files as unknown[]).length;
      if (cmd === "plugin:dialog|save") return "C:/out/fleet.mcsdict";
      if (cmd === "plugin:dialog|open") return [...disk.keys()][0] ?? null;
      if (cmd === "text_file_write") {
        disk.set(a.path as string, a.text as string);
        return null;
      }
      if (cmd === "text_file_read") return disk.get(a.path as string);
      if (cmd === "param_docs_remove") {
        if (a.version) have.delete(a.version as string);
        else latest = null;
        return null;
      }
      return undefined;
    },
  });
  const { ParamDocsSettings } = await import("./ParamDocsSettings");
  render(<ParamDocsSettings />);
  await settle();
  return app;
}

/** Versions shown under "Releases on this PC". */
const have = () => [...document.querySelectorAll(".param-docs-have .param-docs-chip")].map((c) => c.firstChild?.textContent);

describe("parameter dictionary settings", () => {
  it("removes one release after asking, and leaves the others", async () => {
    const app = await open();
    expect(have()).toEqual(["4.7.1", "4.5.7"]);
    const chip = [...document.querySelectorAll(".param-docs-have .param-docs-chip")].find((c) => c.textContent?.startsWith("4.5.7"))!;
    const x = within(chip as HTMLElement).getByRole("button");
    fireEvent.click(x);
    await settle();
    expect(app.commands().some((c) => c.cmd === "param_docs_remove")).toBe(false); // asks first
    fireEvent.click(x);
    await settle();
    expect(app.commands().filter((c) => c.cmd === "param_docs_remove").map((c) => c.args)).toEqual([{ firmware: "ArduPlane", version: "4.5.7" }]);
    expect(have()).toEqual(["4.7.1"]);
  });

  it("downloads the picked release and removes the latest copy", async () => {
    const app = await open();
    fireEvent.click(within(document.querySelector(".param-docs-add") as HTMLElement).getByRole("button", { name: "Download" }));
    await settle();
    await settle();
    expect(app.commands().filter((c) => c.cmd === "param_docs_download").map((c) => c.args)).toEqual([{ firmware: "ArduPlane", version: "4.6.3" }]);
    expect(have()).toEqual(["4.7.1", "4.6.3", "4.5.7"]);
    const latest = within(document.querySelector(".param-docs-latest") as HTMLElement).getByTitle(/Remove the Plane latest/);
    fireEvent.click(latest);
    fireEvent.click(latest);
    await settle();
    expect(document.querySelector(".param-docs-latest")!.textContent).toContain("not on this PC");
  });

  it("exports the vehicle types and versions chosen", async () => {
    const disk = new Map<string, string>();
    await open(disk);
    fireEvent.click(screen.getByRole("button", { name: "Export…" }));
    await settle();
    const dialog = screen.getByRole("dialog");
    // Grouped by type in the table's order; the latest first, then newest release first; all ticked.
    expect([...dialog.querySelectorAll(".param-dict-type, .param-dict-choice > span:first-of-type")].map((e) => e.textContent)).toEqual([
      "Plane", "Latest (development)", "4.7.1", "4.5.7", "Copter and Heli", "4.4.4",
    ]);
    expect(within(dialog).getByText("4 selected")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByLabelText("Copter and Heli")); // the whole type off
    fireEvent.click(within(dialog).getByLabelText("4.7.1"));
    expect((within(dialog).getByLabelText("Plane") as HTMLInputElement).indeterminate).toBe(true);
    fireEvent.click(within(dialog).getByRole("button", { name: "Export…" }));
    await settle();
    await settle();
    expect(JSON.parse(disk.get("C:/out/fleet.mcsdict")!)).toMatchObject({ format: "mcs-param-dictionary", files: [doc("ArduPlane", null), FILE] });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText(/Exported 2 dictionaries to/)).toBeInTheDocument();
  });

  it("imports the versions chosen; ones already on this PC can't be chosen", async () => {
    const { dictToText } = await import("./paramDictFile");
    const file = [FILE, doc("ArduPlane", "4.6.3"), doc("ArduPlane", null, "2026-12-03"), doc("ArduCopter", "4.4.4")];
    const app = await open(new Map([["C:/in/fleet.mcsdict", dictToText(file)]]));
    fireEvent.click(screen.getByRole("button", { name: "Import…" }));
    await settle();
    await settle();
    const dialog = screen.getByRole("dialog", { name: "Import parameter dictionaries from fleet.mcsdict" });
    const here = within(dialog).getByLabelText("4.5.7") as HTMLInputElement;
    expect([here.disabled, here.checked]).toEqual([true, false]);
    expect(within(dialog).getByText("already on this PC")).toBeInTheDocument();
    expect(within(dialog).getByText("from 2026-12-03; newer than this PC's (2026-11-30)")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByLabelText("4.6.3"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Import" }));
    await settle();
    await settle();
    expect(app.commands().filter((c) => c.cmd === "param_docs_import").map((c) => c.args.files)).toEqual([[doc("ArduPlane", null, "2026-12-03"), doc("ArduCopter", "4.4.4")]]);
    expect(screen.getByText("Imported 2 dictionaries.")).toBeInTheDocument();
  });
});

describe("dictionary files", () => {
  it("are read from a dictionary file or a UI profile, and anything else is refused", async () => {
    const { parseDictText, dictToText } = await import("./paramDictFile");
    expect(parseDictText(dictToText([FILE, { bad: 1 } as never]))).toEqual([FILE]);
    const profile = { format: "mcs-ui-profile", version: 1, parts: [{ id: "units" }, { id: "paramDocs", paramDocs: [FILE] }] };
    expect(parseDictText(JSON.stringify(profile))).toEqual([FILE]);
    expect(() => parseDictText(JSON.stringify({ ...profile, parts: [] }))).toThrow(/exported without one/);
    expect(() => parseDictText("{}")).toThrow(/isn't a parameter dictionary file/);
    expect(() => parseDictText("nope")).toThrow(/not JSON/);
  });
});
