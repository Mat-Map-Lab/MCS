// The right-click menu of an editable field (text inputs, textareas, contenteditable): Cut, Copy,
// Paste, Select all. The desktop app turns WebView2's own right-click menu off (lib.rs,
// no_default_context_menu), so this is the only menu a field has, unless the field (or a panel
// around it) opens its own: a `contextmenu` handler that calls preventDefault() wins. Plain DOM, no
// React: installed on the main window and every pop-out (windowing.ts) before anything is drawn.

/** Input types that hold text the user types (a checkbox or a range has no Cut / Paste). */
const TEXT_INPUTS = new Set(["text", "search", "url", "tel", "email", "password", "number", ""]);

type Field = HTMLInputElement | HTMLTextAreaElement | HTMLElement;

/** The editable field the event is on, if any (not a disabled one). */
export function editableField(target: EventTarget | null): Field | null {
  const el = target as HTMLElement | null;
  if (!el || typeof el.closest !== "function") return null;
  const tag = el.tagName;
  if (tag === "INPUT") {
    const input = el as HTMLInputElement;
    return TEXT_INPUTS.has(input.type) && !input.disabled ? input : null;
  }
  if (tag === "TEXTAREA") return (el as HTMLTextAreaElement).disabled ? null : (el as HTMLTextAreaElement);
  const editable = el.closest<HTMLElement>("[contenteditable]");
  return editable?.isContentEditable ? editable : null;
}

function isTextControl(f: Field): f is HTMLInputElement | HTMLTextAreaElement {
  return f.tagName === "INPUT" || f.tagName === "TEXTAREA";
}

function readOnly(f: Field): boolean {
  return isTextControl(f) ? f.readOnly : false;
}

function hasSelection(f: Field): boolean {
  if (isTextControl(f)) {
    // A number input has no selection API (null): offer Cut / Copy, the browser copies what's selected.
    const { selectionStart: a, selectionEnd: b } = f;
    return a === null || b === null || a !== b;
  }
  const sel = f.ownerDocument.getSelection();
  return !!sel && !sel.isCollapsed && f.contains(sel.anchorNode);
}

export interface EditAction {
  label: "Cut" | "Copy" | "Paste" | "Select all";
  enabled: boolean;
  /** Run it (the field gets the focus, and the selection it had when the menu opened, back first). */
  run: () => void;
}

/** Cut / Copy / Paste / Select all for `field`, enabled to match it: the edit menu's items, and
 *  the first items of a field's own right-click menu (the waypoint table's position cells). Read
 *  when the menu opens: the selection then is what Cut and Copy act on. */
export function editActions(field: Field): EditAction[] {
  const doc = field.ownerDocument;
  const win = doc.defaultView ?? window;
  const ro = readOnly(field);
  const selected = hasSelection(field);
  const secret = field.tagName === "INPUT" && (field as HTMLInputElement).type === "password";
  // The selection now: focusing the field again can select all of it (NumCell does), and Cut and
  // Copy must act on what was selected when the menu opened.
  const range = isTextControl(field) ? [field.selectionStart, field.selectionEnd] as const : null;
  const act = (label: EditAction["label"], enabled: boolean, f: () => void | Promise<void>): EditAction => ({
    label,
    enabled,
    run: () => {
      field.focus();
      if (range && isTextControl(field) && range[0] !== null && range[1] !== null) {
        try {
          field.setSelectionRange(range[0], range[1]);
        } catch {
          // a number input has no selection API
        }
      }
      void Promise.resolve(f()).catch((e) => console.error(`${label} failed`, e));
    },
  });
  return [
    act("Cut", selected && !ro && !secret, () => void doc.execCommand("cut")),
    act("Copy", selected && !secret, () => void doc.execCommand("copy")),
    act("Paste", !ro, async () => {
      const text = await win.navigator.clipboard.readText();
      // insertText, not a value change: the field's undo (Ctrl+Z) and React's onChange both see it.
      // Only into this field: the focus may have moved while the clipboard was read.
      if (text && doc.activeElement === field) doc.execCommand("insertText", false, text);
    }),
    act("Select all", true, () => {
      if (isTextControl(field)) field.select();
      else doc.getSelection()?.selectAllChildren(field);
    }),
  ];
}

/** Open the menu for `field` at (x, y) in its document. Returns a function that closes it. */
export function openEditMenu(field: Field, x: number, y: number): () => void {
  const doc = field.ownerDocument;
  const win = doc.defaultView ?? window;

  const menu = doc.createElement("div");
  menu.className = "context-menu edit-menu";
  menu.setAttribute("role", "menu");
  // Clicking the menu must not take the focus (and the selection) from the field.
  menu.addEventListener("mousedown", (e) => e.preventDefault());
  menu.addEventListener("contextmenu", (e) => e.preventDefault());

  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    menu.remove();
    win.removeEventListener("mousedown", onDown, true);
    win.removeEventListener("keydown", onKey, true);
    win.removeEventListener("blur", close);
    win.removeEventListener("resize", close);
    win.removeEventListener("scroll", close, true);
  };
  const onDown = (e: MouseEvent) => {
    if (!menu.contains(e.target as Node)) close();
  };
  // The focus stays in the field, so the menu takes its keys first (capture on the window): Esc
  // closes only the menu (not a dialog around the field), ↑ / ↓ pick an item, Enter runs it (not
  // the field's Enter, which commits a cell).
  let active = -1;
  const buttons: HTMLButtonElement[] = [];
  const highlight = (i: number) => {
    buttons[active]?.classList.remove("active");
    active = i;
    buttons[active]?.classList.add("active");
  };
  const onKey = (e: KeyboardEvent) => {
    const enabled = buttons.map((b, i) => (b.disabled ? -1 : i)).filter((i) => i >= 0);
    if (e.key === "Escape") {
      close();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (enabled.length) {
        const at = enabled.indexOf(active);
        const next = e.key === "ArrowDown" ? (at + 1) % enabled.length : (at <= 0 ? enabled.length : at) - 1;
        highlight(enabled[next]);
      }
    } else if (e.key === "Enter") {
      if (active < 0) return close(); // nothing picked: the field gets its Enter
      buttons[active].click();
    } else if (e.key === "Tab") {
      return close();
    } else {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  };

  for (const a of editActions(field)) {
    if (a.label === "Select all") menu.append(doc.createElement("hr"));
    const b = doc.createElement("button");
    b.type = "button";
    b.textContent = a.label;
    b.disabled = !a.enabled;
    b.setAttribute("role", "menuitem");
    b.addEventListener("click", () => {
      close();
      a.run();
    });
    b.addEventListener("mousemove", () => {
      if (!b.disabled) highlight(buttons.indexOf(b));
    });
    buttons.push(b);
    menu.append(b);
  }

  menu.style.left = `${x}px`;
  menu.style.top = `${y}px`;
  doc.body.append(menu);
  // Kept inside the window (a field near the right or bottom edge).
  const r = menu.getBoundingClientRect();
  if (r.right > win.innerWidth) menu.style.left = `${Math.max(0, win.innerWidth - r.width - 2)}px`;
  if (r.bottom > win.innerHeight) menu.style.top = `${Math.max(0, win.innerHeight - r.height - 2)}px`;

  win.addEventListener("mousedown", onDown, true);
  win.addEventListener("keydown", onKey, true);
  win.addEventListener("blur", close);
  win.addEventListener("resize", close);
  win.addEventListener("scroll", close, true);
  return close;
}

/** Give every editable field in `win` the Cut / Copy / Paste menu. Returns the uninstaller. */
export function installEditMenu(win: Window): () => void {
  let close: (() => void) | null = null;
  // Bubble phase on the window: the field's and its panel's own handlers have run first.
  const onContextMenu = (e: MouseEvent) => {
    close?.();
    close = null;
    if (e.defaultPrevented) return;
    const field = editableField(e.target);
    if (!field) return;
    e.preventDefault();
    close = openEditMenu(field, e.clientX, e.clientY);
  };
  win.addEventListener("contextmenu", onContextMenu);
  return () => {
    close?.();
    win.removeEventListener("contextmenu", onContextMenu);
  };
}
