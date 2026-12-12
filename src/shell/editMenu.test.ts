// A text field's right-click menu (the desktop app has no WebView2 menu): Cut / Copy / Paste /
// Select all on editable fields only, none where a field or panel opens its own menu, and the
// items enabled to match the field (read-only, a selection, a password).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { installEditMenu } from "./editMenu";

function rightClick(target: Element) {
  const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 50, clientY: 60 });
  target.dispatchEvent(e);
  return e;
}
const menu = () => document.querySelector(".edit-menu");
const items = () => [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].map((b) => `${b.textContent}${b.disabled ? " (off)" : ""}`);

describe("edit menu", () => {
  let uninstall: () => void;
  beforeEach(() => {
    uninstall = installEditMenu(window);
  });
  afterEach(() => {
    uninstall();
    document.body.innerHTML = "";
  });

  it("opens on a text input, with Cut and Copy only when text is selected", () => {
    const input = document.createElement("input");
    input.value = "hello";
    document.body.append(input);
    input.setSelectionRange(0, 0);
    expect(rightClick(input).defaultPrevented).toBe(true);
    expect(items()).toEqual(["Cut (off)", "Copy (off)", "Paste", "Select all"]);

    input.setSelectionRange(0, 3);
    rightClick(input); // replaces the open one
    expect(document.querySelectorAll(".edit-menu")).toHaveLength(1);
    expect(items()).toEqual(["Cut", "Copy", "Paste", "Select all"]);
  });

  it("read-only fields can't be cut or pasted into; passwords can't be copied", () => {
    const ro = document.createElement("textarea");
    ro.readOnly = true;
    ro.value = "abc";
    document.body.append(ro);
    ro.setSelectionRange(0, 2);
    rightClick(ro);
    expect(items()).toEqual(["Cut (off)", "Copy", "Paste (off)", "Select all"]);

    const pw = document.createElement("input");
    pw.type = "password";
    pw.value = "secret";
    document.body.append(pw);
    pw.setSelectionRange(0, 6);
    rightClick(pw);
    expect(items()).toEqual(["Cut (off)", "Copy (off)", "Paste", "Select all"]);
  });

  it("Select all selects the field's text and closes the menu", () => {
    const input = document.createElement("input");
    input.value = "hello";
    document.body.append(input);
    rightClick(input);
    [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((b) => b.textContent === "Select all")!.click();
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, 5]);
    expect(menu()).toBeNull();
  });

  it("no menu on what isn't editable, a disabled field, or where a handler opened its own", () => {
    const div = document.createElement("div");
    const box = Object.assign(document.createElement("input"), { type: "checkbox" });
    const off = Object.assign(document.createElement("input"), { disabled: true });
    const own = document.createElement("input");
    own.addEventListener("contextmenu", (e) => e.preventDefault());
    document.body.append(div, box, off, own);
    for (const el of [div, box, off, own]) {
      rightClick(el);
      expect(menu()).toBeNull();
    }
  });

  it("Escape closes only the menu: a dialog around the field doesn't see it", () => {
    const input = document.createElement("input");
    document.body.append(input);
    let dialogSawEscape = false;
    window.addEventListener("keydown", (e) => { if (e.key === "Escape") dialogSawEscape = true; }, { once: true });
    input.focus();
    rightClick(input);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
    expect(menu()).toBeNull();
    expect(dialogSawEscape).toBe(false);
  });

  it("↑ / ↓ pick an enabled item and Enter runs it, without the field's own Enter", () => {
    const input = document.createElement("input");
    input.value = "hello";
    document.body.append(input);
    let fieldEnters = 0;
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") fieldEnters++; });
    input.focus();
    input.setSelectionRange(0, 0);
    rightClick(input);
    const key = (k: string) => input.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
    key("ArrowDown"); // Paste (Cut and Copy are off: nothing selected)
    expect(document.querySelector(".edit-menu button.active")?.textContent).toBe("Paste");
    key("ArrowDown");
    expect(document.querySelector(".edit-menu button.active")?.textContent).toBe("Select all");
    key("Enter");
    expect(menu()).toBeNull();
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, 5]);
    expect(fieldEnters).toBe(0);
  });

  it("an action gets back the selection the field had when the menu opened", () => {
    const input = document.createElement("input");
    input.value = "hello";
    input.addEventListener("focus", () => input.select()); // like NumCell
    document.body.append(input);
    input.focus();
    input.setSelectionRange(1, 3);
    rightClick(input);
    input.blur();
    const copied: [number | null, number | null][] = [];
    const exec = document.execCommand;
    document.execCommand = () => (copied.push([input.selectionStart, input.selectionEnd]), true);
    try {
      [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((b) => b.textContent === "Copy")!.click();
    } finally {
      document.execCommand = exec;
    }
    expect(copied).toEqual([[1, 3]]);
  });

  it("Paste goes only into its own field, not one focused while the clipboard was read", async () => {
    const a = document.createElement("input");
    const b = document.createElement("input");
    document.body.append(a, b);
    let resolve!: (t: string) => void;
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { readText: () => new Promise<string>((r) => (resolve = r)) } });
    const inserted: Element[] = [];
    const exec = document.execCommand;
    document.execCommand = (cmd: string) => (cmd === "insertText" && inserted.push(document.activeElement!), true);
    try {
      a.focus();
      rightClick(a);
      [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((x) => x.textContent === "Paste")!.click();
      b.focus();
      resolve("text");
      await new Promise((r) => setTimeout(r, 0));
      expect(inserted).toEqual([]);
    } finally {
      document.execCommand = exec;
    }
  });

  it("any other key (typing, moving the caret) closes the menu and goes to the field; Shift doesn't", () => {
    const input = document.createElement("input");
    document.body.append(input);
    const fieldKeys: string[] = [];
    input.addEventListener("keydown", (e) => fieldKeys.push(e.key));
    input.focus();
    rightClick(input);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Shift", bubbles: true, cancelable: true }));
    expect(menu()).not.toBeNull();
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true, cancelable: true }));
    expect(menu()).toBeNull();
    expect(fieldKeys).toEqual(["Shift", "ArrowLeft"]);
  });

  it("the selection isn't put back once the text changed (the offsets would point at other text)", () => {
    const input = document.createElement("input");
    input.value = "hello";
    document.body.append(input);
    input.focus();
    input.setSelectionRange(1, 4);
    rightClick(input);
    // Edited while the menu was open (the position cells' menu stays open while typing).
    input.value = "hXo";
    input.setSelectionRange(3, 3);
    const seen: [number | null, number | null][] = [];
    const exec = document.execCommand;
    document.execCommand = () => (seen.push([input.selectionStart, input.selectionEnd]), true);
    try {
      [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((b) => b.textContent === "Cut")!.click();
    } finally {
      document.execCommand = exec;
    }
    expect(seen).toEqual([[3, 3]]);
  });

  it("a contenteditable field's selection is put back too", () => {
    const div = document.createElement("div");
    div.setAttribute("contenteditable", "true");
    Object.defineProperty(div, "isContentEditable", { value: true }); // jsdom doesn't compute it
    div.textContent = "hello world";
    document.body.append(div);
    const sel = document.getSelection()!;
    const r = document.createRange();
    r.setStart(div.firstChild!, 0);
    r.setEnd(div.firstChild!, 5);
    sel.removeAllRanges();
    sel.addRange(r);
    rightClick(div);
    sel.collapse(div.firstChild!, 8); // the caret moved meanwhile
    let copied = "";
    const exec = document.execCommand;
    document.execCommand = () => ((copied = String(document.getSelection())), true);
    try {
      [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((b) => b.textContent === "Copy")!.click();
    } finally {
      document.execCommand = exec;
    }
    expect(copied).toBe("hello");
  });

  it("Paste is dropped if its field lost the focus while the clipboard was read, even if it has it again", async () => {
    const a = document.createElement("input");
    const b = document.createElement("input");
    document.body.append(a, b);
    let resolve!: (t: string) => void;
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { readText: () => new Promise<string>((r) => (resolve = r)) } });
    let inserted = 0;
    const exec = document.execCommand;
    document.execCommand = (cmd: string) => (cmd === "insertText" && inserted++, true);
    try {
      a.focus();
      rightClick(a);
      [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((x) => x.textContent === "Paste")!.click();
      b.focus(); // the cell's edit ends (blur commits it)…
      a.focus(); // …and a new one starts
      resolve("text");
      await new Promise((r) => setTimeout(r, 0));
      expect(inserted).toBe(0);
    } finally {
      document.execCommand = exec;
    }
  });

  it("Paste is dropped if the draft changed with the focus kept (a wheel step committed a value); kept if not", async () => {
    let resolve!: (t: string) => void;
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { readText: () => new Promise<string>((r) => (resolve = r)) } });
    let inserted = 0;
    const exec = document.execCommand;
    document.execCommand = (cmd: string) => (cmd === "insertText" && inserted++, true);
    const paste = async (meanwhile: (input: HTMLInputElement) => void) => {
      const input = document.createElement("input");
      input.value = "47.0000000";
      document.body.append(input);
      input.focus();
      input.setSelectionRange(0, 2);
      rightClick(input);
      [...document.querySelectorAll<HTMLButtonElement>(".edit-menu button")].find((x) => x.textContent === "Paste")!.click();
      meanwhile(input);
      resolve("48");
      await new Promise((r) => setTimeout(r, 0));
    };
    try {
      await paste((input) => {
        input.value = "47.0000090"; // the wheel committed a step; the cell kept the focus
      });
      expect(inserted).toBe(0);
      await paste(() => {});
      expect(inserted).toBe(1);
    } finally {
      document.execCommand = exec;
    }
  });

  it("closes on Escape and on a click elsewhere", () => {
    const input = document.createElement("input");
    document.body.append(input);
    rightClick(input);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(menu()).toBeNull();

    rightClick(input);
    document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    expect(menu()).toBeNull();
  });
});
