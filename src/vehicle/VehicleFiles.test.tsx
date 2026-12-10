// Component test: VEHICLE > MAVFTP browses the vehicle's folders and runs each file action through
// its command (download, upload, view, new folder, rename, delete, CRC32), shows transfer
// progress, and asks before a transfer while the vehicle is armed.
import { act as reactAct, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { FtpEntry } from "../core/types";
import { startApp, vehicle } from "../test/harness";
import { crumbs, formatDuration, formatSize, joinLocal, joinPath, localNameProblem, nameProblem, parentPath, sortEntries, transferRate } from "./ftpStore";

const settle = () => reactAct(() => new Promise((r) => setTimeout(r, 0)));

describe("paths and sizes", () => {
  it("joins, goes up and splits paths as the vehicle names them", () => {
    expect(joinPath("/", "APM")).toBe("/APM");
    expect(joinPath("/APM", "LOGS")).toBe("/APM/LOGS");
    expect(parentPath("/APM/LOGS")).toBe("/APM");
    expect(parentPath("/APM")).toBe("/");
    expect(parentPath("@SYS")).toBe("/");
    expect(parentPath("/")).toBeNull();
    expect(crumbs("/APM/LOGS")).toEqual([["/", "/"], ["APM", "/APM"], ["LOGS", "/APM/LOGS"]]);
    expect(crumbs("@SYS")).toEqual([["/", "/"], ["@SYS", "@SYS"]]);
  });
  it("shows sizes as a file manager does", () => {
    expect(formatSize(512)).toBe("512 B");
    expect(formatSize(1536)).toBe("1.5 KB");
    expect(formatSize(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(formatSize(300 * 1024)).toBe("300 KB");
  });
  it("joins paths on this PC with the separator they use", () => {
    expect(joinLocal("C:\\logs", "1.BIN")).toBe("C:\\logs\\1.BIN");
    expect(joinLocal("C:/logs/", "1.BIN")).toBe("C:/logs/1.BIN");
  });
  it("tells speed and time left once a transfer has run a second", () => {
    const t = { path: "/f", direction: "download" as const, done: 10 * 1024, total: 30 * 1024, started: 0, batch: null };
    expect(transferRate(t, 500)).toBeNull();
    expect(transferRate(t, 2000)).toBe("5.0 KB/s · 0:04 left");
    expect(formatDuration(3725)).toBe("1:02:05");
  });
  it("sorts folders first, names as people read them", () => {
    const list = [file("b10", 5), dir("z"), file("b9", 50), dir("a")];
    expect(sortEntries(list, "name", false).map((e) => e.name)).toEqual(["a", "z", "b9", "b10"]);
    expect(sortEntries(list, "size", true).map((e) => e.name)).toEqual(["a", "z", "b9", "b10"]);
  });
  it("refuses names the vehicle can't store", () => {
    expect(nameProblem("")).toBeTruthy();
    expect(nameProblem("a/b")).toBeTruthy();
    expect(nameProblem("..")).toBeTruthy();
    expect(nameProblem("scripts")).toBeNull();
  });
  it("refuses vehicle names a file on this PC can't have", () => {
    for (const bad of ["..", ".", "a\\b", "a/b", "c:x", "x.", "CON", "lpt1.txt", ""]) expect(localNameProblem(bad), bad).toBeTruthy();
    expect(localNameProblem("00000001.BIN")).toBeNull();
    expect(localNameProblem("LASTLOG.TXT")).toBeNull();
  });
});

/** A vehicle's folders by path. */
type Fs = Record<string, FtpEntry[]>;
const file = (name: string, size: number): FtpEntry => ({ name, kind: "file", size });
const dir = (name: string): FtpEntry => ({ name, kind: "dir", size: 0 });

async function open(opts: { armed?: boolean; answer?: boolean; connected?: boolean; armInDialog?: boolean; hold?: string } = {}) {
  /** Listings of `opts.hold` wait for these. */
  const held: (() => void)[] = [];
  const fs: Fs = {
    "/": [dir("APM"), dir("@SYS")],
    "/APM": [dir("LOGS"), file("notes.txt", 12)],
    "/APM/LOGS": [file("00000001.BIN", 3 * 1024 * 1024), file("00000002.BIN", 2048), dir("old")],
    "/APM/LOGS/old": [file("00000000.BIN", 10)],
    "@SYS": [file("uarts.txt", 0)],
  };
  const asked: string[] = [];
  const app = await startApp({
    reply: (cmd, a) => {
      if (cmd === "ftp_list") {
        const list = fs[a.path as string];
        if (!list) throw `list ${a.path}: not found`;
        const copy = list.map((e) => ({ ...e })); // a new list each time, as from Rust
        return a.path === opts.hold ? new Promise((r) => held.push(() => r(copy))) : copy;
      }
      if (cmd === "ftp_create_dir") {
        const p = a.path as string;
        fs[p] = [];
        fs["/APM"].push(dir(p.split("/").pop()!));
        return null;
      }
      if (cmd === "ftp_rename") {
        const e = fs["/APM"].find((x) => joinPath("/APM", x.name) === a.from)!;
        e.name = (a.to as string).split("/").pop()!;
        return null;
      }
      if (cmd === "ftp_remove") {
        if (a.path === "/APM/LOGS") throw "delete folder /APM/LOGS: failed";
        fs["/APM"] = fs["/APM"].filter((x) => joinPath("/APM", x.name) !== a.path);
        return null;
      }
      if (cmd === "ftp_upload") {
        fs["/APM"].push(file("hello.lua", 9));
        return null;
      }
      if (cmd === "ftp_download") return String(a.dest).includes("kept") ? null : 12;
      if (cmd === "ftp_read_text") return "hello vehicle";
      if (cmd === "ftp_crc") return 0x2dfd2d88;
      if (cmd === "plugin:dialog|save") return opts.armInDialog ? app.sendTelemetry(vehicle({ armed: true })).then(() => "C:/out/notes.txt") : "C:/out/notes.txt";
      if (cmd === "plugin:dialog|open") return (a.options as { directory?: boolean }).directory ? "C:\\out" : ["C:/in/hello.lua"];
      if (cmd === "plugin:dialog|message") {
        asked.push(String(a.message));
        return (opts.answer ?? true) ? "Yes" : "No";
      }
      return undefined;
    },
  });
  if (opts.connected !== false) await app.sendTelemetry(vehicle({ armed: !!opts.armed }));
  const { VehicleFiles } = await import("./VehicleFiles");
  render(<VehicleFiles />);
  await settle();
  return { app, fs, asked, held };
}

const rows = () => [...document.querySelectorAll(".ftp-table tbody tr td.ftp-name")].map((td) => td.textContent?.replace(/^📁|^📄/, ""));
const row = (name: string) => [...document.querySelectorAll(".ftp-table tbody tr")].find((tr) => tr.querySelector(".ftp-name")?.textContent?.endsWith(name))!;
const ftpCalls = (app: Awaited<ReturnType<typeof startApp>>, cmd: string) => app.commands().filter((c) => c.cmd === cmd).map((c) => c.args);

describe("VEHICLE > MAVFTP", () => {
  it("asks for nothing without a vehicle", async () => {
    const { app } = await open({ connected: false });
    expect(screen.getByText("Connect a vehicle to see its files.")).toBeTruthy();
    expect(ftpCalls(app, "ftp_list")).toEqual([]);
  });

  it("lists the root of the vehicle's autopilot and opens folders", async () => {
    const { app } = await open();
    expect(ftpCalls(app, "ftp_list")).toEqual([{ sysid: 1, compid: null, link: 1, path: "/" }]);
    expect(rows()).toEqual(["@SYS", "APM"]);
    fireEvent.doubleClick(row("APM"));
    await settle();
    expect(rows()).toEqual(["..", "LOGS", "notes.txt"]);
    expect(row("notes.txt").textContent).toContain("12 B");
    fireEvent.doubleClick(row("LOGS"));
    await settle();
    expect(row("00000001.BIN").textContent).toContain("3.0 MB");
    // Sort by size (largest first on the second click), filter by name.
    fireEvent.click(screen.getByText("Size"));
    fireEvent.click(screen.getByText("Size ▴"));
    expect(rows()).toEqual(["..", "old", "00000001.BIN", "00000002.BIN"]);
    fireEvent.change(document.querySelector(".ftp-filter")!, { target: { value: "02" } });
    expect(rows()).toEqual(["00000002.BIN"]);
    expect(document.querySelector(".param-status")?.textContent).toContain("1 shown");
    // The path line: each folder above is a link.
    fireEvent.click(screen.getByText("APM", { selector: ".ftp-crumbs a" }));
    await settle();
    expect(rows()).toEqual(["..", "LOGS", "notes.txt"]);
    fireEvent.click(screen.getByText("↑ Up"));
    await settle();
    expect(rows()).toEqual(["@SYS", "APM"]);
    // A typed path; a missing one says so.
    const input = document.querySelector<HTMLInputElement>(".ftp-path input")!;
    fireEvent.change(input, { target: { value: "/nowhere" } });
    fireEvent.submit(input.form!);
    await settle();
    expect(screen.getByText(/list \/nowhere: not found/)).toBeTruthy();
  });

  it("downloads, views and checks a file, showing progress while it runs", async () => {
    const { app } = await open();
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.mouseDown(row("notes.txt"));
    fireEvent.click(screen.getByText("⇩ Download…"));
    await settle();
    expect(ftpCalls(app, "ftp_download")).toEqual([{ sysid: 1, compid: null, link: 1, path: "/APM/notes.txt", dest: "C:/out/notes.txt", replace: true, within: null }]);
    expect(document.body.textContent).toContain("Downloaded notes.txt (12 B)");

    fireEvent.click(screen.getByText("View"));
    await settle();
    expect(document.querySelector(".ftp-view-text")?.textContent).toBe("hello vehicle");

    fireEvent.click(screen.getByText("CRC32"));
    await settle();
    expect(document.body.textContent).toContain("CRC32 of notes.txt: 2DFD2D88");
  });

  it("shows a transfer's progress from ftp-progress", async () => {
    let finish: (v: number) => void = () => {};
    const app = await startApp({
      reply: (cmd) => {
        if (cmd === "ftp_list") return [file("big.bin", 2048)];
        if (cmd === "plugin:dialog|save") return "C:/out/big.bin";
        if (cmd === "ftp_download") return new Promise<number>((r) => (finish = r));
        return undefined;
      },
    });
    await app.sendTelemetry(vehicle());
    const { VehicleFiles } = await import("./VehicleFiles");
    render(<VehicleFiles />);
    await settle();
    fireEvent.mouseDown(row("big.bin"));
    fireEvent.click(screen.getByText("⇩ Download…"));
    await settle();
    await app.emit("ftp-progress", { path: "/big.bin", direction: "download", done: 1024, total: 2048 });
    await settle();
    expect(document.querySelector(".param-status")?.textContent).toContain("Reading /big.bin… 1.0 KB of 2.0 KB");
    fireEvent.click(screen.getByText("Cancel"));
    await settle();
    expect(app.commands().some((c) => c.cmd === "ftp_cancel")).toBe(true);
    finish(2048);
    await settle();
    expect(document.querySelector(".param-status")?.textContent).not.toContain("Reading");
  });

  it("uploads into the folder shown, asking before it replaces a file", async () => {
    const { app, asked } = await open();
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.click(screen.getByText("⇧ Upload…"));
    await settle();
    expect(asked).toEqual([]);
    expect(ftpCalls(app, "ftp_upload")).toEqual([{ sysid: 1, compid: null, link: 1, source: "C:/in/hello.lua", path: "/APM/hello.lua" }]);
    expect(rows()).toContain("hello.lua");
    fireEvent.click(screen.getByText("⇧ Upload…"));
    await settle();
    expect(asked).toEqual(["Replace hello.lua in /APM on the vehicle?"]);
  });

  it("creates, renames and deletes", async () => {
    const { app } = await open();
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.click(screen.getByText("+ New folder"));
    const name = document.querySelector<HTMLInputElement>(".ftp-name-input")!;
    fireEvent.change(name, { target: { value: "scripts" } });
    fireEvent.keyDown(name, { key: "Enter" });
    await settle();
    expect(ftpCalls(app, "ftp_create_dir")).toEqual([{ sysid: 1, compid: null, link: 1, path: "/APM/scripts" }]);
    expect(rows()).toContain("scripts");

    fireEvent.mouseDown(row("notes.txt"));
    fireEvent.keyDown(document.querySelector(".ftp-scroll")!, { key: "F2" });
    const rn = document.querySelector<HTMLInputElement>(".ftp-name-input")!;
    expect(rn.value).toBe("notes.txt");
    fireEvent.change(rn, { target: { value: "readme.txt" } });
    fireEvent.keyDown(rn, { key: "Enter" });
    await settle();
    expect(ftpCalls(app, "ftp_rename")).toEqual([{ sysid: 1, compid: null, link: 1, from: "/APM/notes.txt", to: "/APM/readme.txt" }]);

    fireEvent.mouseDown(row("readme.txt"));
    fireEvent.click(screen.getByText("Delete"));
    expect(ftpCalls(app, "ftp_remove")).toEqual([]); // click twice (confirmation)
    fireEvent.click(screen.getByText("Delete it?"));
    await settle();
    expect(ftpCalls(app, "ftp_remove")).toEqual([{ sysid: 1, compid: null, link: 1, path: "/APM/readme.txt", kind: "file" }]);
    expect(rows()).not.toContain("readme.txt");
  });

  it("asks before a transfer while the vehicle is armed", async () => {
    const { app, asked } = await open({ armed: true, answer: false });
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.mouseDown(row("notes.txt"));
    fireEvent.click(screen.getByText("⇩ Download…"));
    await settle();
    expect(asked[0]).toMatch(/ARMED/);
    expect(ftpCalls(app, "ftp_download")).toEqual([]);
  });

  it("asks when the vehicle arms while the file dialog is open", async () => {
    const { app, asked } = await open({ armInDialog: true, answer: false });
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.mouseDown(row("notes.txt"));
    fireEvent.click(screen.getByText("⇩ Download…"));
    await settle();
    await settle();
    expect(asked[0]).toMatch(/ARMED/);
    expect(ftpCalls(app, "ftp_download")).toEqual([]);
  });

  it("shows no rows of the last folder while the next one is read", async () => {
    const { app, held } = await open({ hold: "/APM" });
    fireEvent.doubleClick(row("APM"));
    await settle();
    expect(rows()).not.toContain("APM");
    expect(rows()).not.toContain("@SYS");
    expect(screen.getByText("Delete").closest("button")?.disabled).toBe(true);
    held.forEach((r) => r());
    await settle();
    expect(rows()).toEqual(["..", "LOGS", "notes.txt"]);
    expect(ftpCalls(app, "ftp_remove")).toEqual([]);
  });

  it("drops a listing from another link and reads the folder again on the new one", async () => {
    const { app, held } = await open({ hold: "/" });
    held.forEach((r) => r());
    await settle();
    expect(rows()).toEqual(["@SYS", "APM"]);
    // Reconnected: another vehicle may answer with the same ids.
    await reactAct(() => app.emit("link-status", { link: 2, connected: true, description: "mock", error: null, playback: false, reconnecting: false }));
    await settle();
    expect(rows()).toEqual([]);
    expect(ftpCalls(app, "ftp_list").at(-1)).toEqual({ sysid: 1, compid: null, link: 2, path: "/" });
    held.forEach((r) => r());
    await settle();
    expect(rows()).toEqual(["@SYS", "APM"]);
  });

  it("starts a Delete confirmation over when the selection changes", async () => {
    const { app } = await open();
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.mouseDown(row("notes.txt"));
    fireEvent.click(screen.getByText("Delete"));
    const deleteButton = () => screen.getByText("Delete").closest("button")!;
    expect(deleteButton().className).toContain("confirm");
    fireEvent.mouseDown(row("LOGS"));
    expect(deleteButton().className).not.toContain("confirm");
    fireEvent.click(screen.getByText("Delete"));
    await settle();
    expect(ftpCalls(app, "ftp_remove")).toEqual([]);
  });

  it("has a right-click menu for a file, for several, and for the folder", async () => {
    const { app } = await open();
    fireEvent.doubleClick(row("APM"));
    await settle();
    const menuItems = () => [...document.querySelectorAll(".ftp-menu button")].map((b) => b.textContent);

    fireEvent.contextMenu(row("notes.txt"));
    expect(row("notes.txt").className).toBe("selected");
    expect(document.querySelector(".ftp-menu .menu-coords")?.textContent).toBe("notes.txt");
    expect(menuItems()).toEqual(["View as text", "Download…", "Rename", "Copy path", "CRC32", "Delete"]);
    fireEvent.click(screen.getByText("Rename", { selector: ".ftp-menu button" }));
    expect(document.querySelector(".ftp-menu")).toBeNull();
    expect(document.querySelector<HTMLInputElement>(".ftp-name-input")?.value).toBe("notes.txt");
    fireEvent.keyDown(document.querySelector(".ftp-name-input")!, { key: "Escape" });

    fireEvent.contextMenu(row("LOGS"));
    expect(menuItems()).toEqual(["Open", "Download with folder contents…", "Rename", "Copy path", "Delete"]);
    fireEvent.click(screen.getByText("Open"));
    await settle();
    expect(ftpCalls(app, "ftp_list").at(-1)).toEqual({ sysid: 1, compid: null, link: 1, path: "/APM/LOGS" });
    fireEvent.click(screen.getByText("↑ Up"));
    await settle();

    // Empty space: the folder's menu.
    fireEvent.contextMenu(document.querySelector(".ftp-scroll")!);
    expect(document.querySelector(".ftp-menu .menu-coords")?.textContent).toBe("/APM");
    expect(menuItems()).toEqual(["Upload files here…", "New folder", "Select all", "Copy folder path", "Refresh"]);
    fireEvent.click(screen.getByText("Select all"));
    expect(document.querySelector(".param-status")?.textContent).toContain("2 selected, 12 B");

    // Several selected: the menu acts on all of them.
    fireEvent.contextMenu(row("notes.txt"));
    expect(document.querySelector(".ftp-menu .menu-coords")?.textContent).toBe("2 selected, 12 B");
    fireEvent.click(screen.getByText("Delete 2 items"));
    fireEvent.click(screen.getByText("Delete 2 items? Click again"));
    await settle();
    expect(ftpCalls(app, "ftp_remove").map((c) => c.path)).toEqual(["/APM/LOGS", "/APM/notes.txt"]);
    expect(document.body.textContent).toContain("Not deleted:\nLOGS: not empty");
    expect(rows()).toEqual(["..", "LOGS"]);
  });

  it("selects with Ctrl and Shift and downloads folders with what is in them", async () => {
    const { app } = await open();
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.doubleClick(row("LOGS"));
    await settle();
    fireEvent.mouseDown(row("old"));
    fireEvent.mouseDown(row("00000002.BIN"), { shiftKey: true });
    expect(document.querySelectorAll(".ftp-table tr.selected").length).toBe(3);
    fireEvent.mouseDown(row("00000001.BIN"), { ctrlKey: true });
    expect(document.querySelectorAll(".ftp-table tr.selected").length).toBe(2);
    fireEvent.click(screen.getByText("⇩ Download…"));
    await settle();
    await settle();
    expect(ftpCalls(app, "ftp_list").at(-1)).toEqual({ sysid: 1, compid: null, link: 1, path: "/APM/LOGS/old" });
    expect(ftpCalls(app, "ftp_download").map((c) => [c.path, c.dest, c.replace, c.within])).toEqual([
      ["/APM/LOGS/old/00000000.BIN", "C:\\out\\old\\00000000.BIN", false, "C:\\out"],
      ["/APM/LOGS/00000002.BIN", "C:\\out\\00000002.BIN", false, "C:\\out"],
    ]);
    expect(document.body.textContent).toContain("Downloaded 2 files (24 B)");
  });

  it("keeps files already on this PC and refuses names it can't have in a folder download", async () => {
    const { app, fs } = await open();
    fs["/APM/LOGS/old"] = [file("kept.BIN", 10), file("..", 5), file("a:b", 5), file("new.BIN", 7)];
    fireEvent.doubleClick(row("APM"));
    await settle();
    fireEvent.doubleClick(row("LOGS"));
    await settle();
    fireEvent.mouseDown(row("old"));
    fireEvent.click(screen.getByText("⇩ Download…"));
    await settle();
    await settle();
    expect(ftpCalls(app, "ftp_download").map((c) => c.dest)).toEqual(["C:\\out\\old\\kept.BIN", "C:\\out\\old\\new.BIN"]);
    const text = document.body.textContent ?? "";
    expect(text).toContain("Downloaded 1 file (12 B); 1 already there, kept; 2 failed");
    expect(text).toContain("/APM/LOGS/old/a:b: not a name a file on this PC can have");
  });
});
