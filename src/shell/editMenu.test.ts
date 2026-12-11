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
