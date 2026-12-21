// The one right-click menu every panel uses: `ContextMenu` (the box), `MenuItem` (an entry) and
// `SubMenu` (an entry with ▸ whose flyout opens beside it).
//
// - Drawn on the body of its window (`doc`): a panel kept rendered sits in dockview's transformed
//   layer, where a `position: fixed` menu would be placed from the layer's corner, not the
//   window's; a popped-out panel has its own document.
// - Closes on Escape, a press outside every menu (a text field's Cut / Copy / Paste menu counts as
//   inside), leaving the window, or `container` hidden (its panel's tab put behind another).
// - Stays on screen: moved left / up from the pointer near the window's edges; a flyout opens
//   left of its entry near the right edge, and moves up near the bottom.
// - Keys: ↓ / ↑ (Home / End) go through the entries, from wherever the focus is; → or Enter opens
//   a submenu, ← or Escape closes it; Enter / Space click. The focus goes back where it was when
//   the menu closes.
import {
  type ButtonHTMLAttributes,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

/** Space kept between a menu and the window's edges (px). */
const MARGIN = 4;

/** Where a `w` × `h` box opened at (`x`, `y`) goes to stay in a `winW` × `winH` window: moved
 *  left / up as far as it needs; one larger than the window keeps its top-left corner on it. */
export function keepInWindow(x: number, y: number, w: number, h: number, winW: number, winH: number) {
  return { left: Math.max(MARGIN, Math.min(x, winW - w - MARGIN)), top: Math.max(MARGIN, Math.min(y, winH - h - MARGIN)) };
}

/** Where a `w` × `h` flyout of the entry at `item` goes: right of it, or left of it when it would
 *  pass the window's right edge; level with it (its first entry beside the item), moved up near
 *  the bottom. */
export function flyoutAt(item: { left: number; right: number; top: number }, w: number, h: number, winW: number, winH: number) {
  const left = item.right + w + MARGIN <= winW ? item.right : Math.max(MARGIN, item.left - w);
  return { left, top: Math.max(MARGIN, Math.min(item.top - 5, winH - h - MARGIN)) };
}

/** The entries the arrow keys go through: every enabled button of this menu, not its flyouts'. */
function entriesOf(menu: HTMLElement): HTMLElement[] {
  return [...menu.querySelectorAll<HTMLElement>('button:not(:disabled), [role^="menuitem"]:not(button):not([aria-disabled="true"])')].filter(
    (el) => el.closest('[role="menu"]') === menu,
  );
}

const TYPING = "input, textarea, select";

/** ↓ / ↑ / Home / End in `menu` from `from` (an entry of it, or none: from its start / end). */
function step(menu: HTMLElement, key: string, from: Element | null): boolean {
  const items = entriesOf(menu);
  if (!items.length) return false;
  const at = from ? items.indexOf(from as HTMLElement) : -1;
  const n = items.length;
  const next = key === "Home" ? 0 : key === "End" ? n - 1 : key === "ArrowDown" ? (at + 1) % n : key === "ArrowUp" ? (at < 0 ? n - 1 : (at - 1 + n) % n) : -1;
  if (next < 0) return false;
  items[next].focus();
  return true;
}

export function ContextMenu(props: {
  /** Where it opens (client pixels of its window). */
  x: number;
  y: number;
  onClose: () => void;
  /** The element it belongs to: its window is the menu's (unless `doc` is given), and it
   *  closes when that element is hidden (zero size). */
  container?: HTMLElement | null;
  /** The document to draw it in (default: `container`'s, else the main window's). */
  doc?: Document;
  className?: string;
  /** Extra style (a width); `left` / `top` come from `x` / `y`. */
  style?: CSSProperties;
  "aria-label"?: string;
  children: ReactNode;
}) {
  const doc = props.doc ?? props.container?.ownerDocument ?? document;
  const win = doc.defaultView ?? window;
  const ref = useRef<HTMLDivElement>(null);
  const onClose = useRef(props.onClose);
  onClose.current = props.onClose;
  /** Where the focus was when the menu opened (it goes back there on closing). */
  const returnTo = useRef<Element | null>(null);

  // Kept on screen, from where it opened (not from where it was last moved to); again whenever
  // its content changes size.
  const place = () => {
    const el = ref.current;
    if (!el) return;
    const p = keepInWindow(props.x, props.y, el.offsetWidth, el.offsetHeight, win.innerWidth, win.innerHeight);
    el.style.left = `${p.left}px`;
    el.style.top = `${p.top}px`;
  };
  const placeRef = useRef(place);
  placeRef.current = place;
  useLayoutEffect(place);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => placeRef.current());
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useLayoutEffect(() => {
    const active = doc.activeElement;
    returnTo.current = active && active !== doc.body ? active : null;
    return () => {
      // Before the menu leaves the page: a dialog opened by its entry takes the focus after this.
      const back = returnTo.current as HTMLElement | null;
      if (back?.isConnected && ref.current?.contains(doc.activeElement)) back.focus?.({ preventScroll: true });
    };
  }, [doc]);

  useEffect(() => {
    const close = () => onClose.current();
    const onDown = (e: MouseEvent) => {
      if (!(e.target as Element | null)?.closest?.(".context-menu")) close();
    };
    // Ahead of the page's own keys (the map's arrows): the menu's while it is open.
    const onKey = (e: KeyboardEvent) => {
      const menu = ref.current;
      if (!menu) return;
      const active = doc.activeElement;
      const inMenu = !!active && menu.contains(active);
      if (e.key === "Escape") {
        // In a flyout: SubMenu closes just that.
        if (!inMenu || active!.closest('[role="menu"]') === menu) close();
      } else if (!inMenu && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
        // From outside (the map, a table's field): into the menu, at its first / last entry.
        if (step(menu, e.key, null)) {
          e.preventDefault();
          e.stopPropagation();
        }
      }
    };
    const container = props.container;
    const ro = new ResizeObserver(() => {
      if (container && (container.clientWidth === 0 || container.clientHeight === 0)) close();
    });
    if (container) ro.observe(container);
    win.addEventListener("mousedown", onDown, true);
    win.addEventListener("keydown", onKey, true);
    win.addEventListener("blur", close);
    return () => {
      win.removeEventListener("mousedown", onDown, true);
      win.removeEventListener("keydown", onKey, true);
      win.removeEventListener("blur", close);
      ro.disconnect();
    };
  }, [win, doc, props.container]);

  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest(TYPING)) return;
    const menu = target.closest<HTMLElement>('[role="menu"]');
    if (menu && step(menu, e.key, target)) {
      e.preventDefault();
      e.stopPropagation();
    }
  };

  return createPortal(
    <div
      ref={ref}
      role="menu"
      aria-label={props["aria-label"]}
      className={`context-menu${props.className ? ` ${props.className}` : ""}`}
      style={{ ...props.style, left: props.x, top: props.y }}
      onKeyDown={onKeyDown}
      // No browser menu over this one; a text field in it keeps its Cut / Copy / Paste.
      onContextMenu={(e) => {
        if (!(e.target as HTMLElement).closest(TYPING)) e.preventDefault();
      }}
    >
      {props.children}
    </div>,
    doc.body,
  );
}

/** One entry: a button (any button props) with the menuitem role. */
export function MenuItem({ children, ...rest }: ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button type="button" role="menuitem" {...rest}>
      {children}
    </button>
  );
}

/** An entry with a submenu: `label` and ▸; its entries (`children`) open beside it on hover, a
 *  click, → or Enter. */
export function SubMenu(props: { label: ReactNode; title?: string; disabled?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  /** Opened from the keyboard: its first entry takes the focus. */
  const focusFirst = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const fly = useRef<HTMLDivElement>(null);

  const show = (keys: boolean) => {
    focusFirst.current = keys;
    setOpen(true);
  };
  const hide = () => {
    setOpen(false);
    trigger.current?.focus();
  };

  // Beside the entry, kept on screen; again whenever its entries change size.
  useLayoutEffect(() => {
    const el = fly.current;
    const item = trigger.current;
    if (!open || !el || !item) return;
    const win = el.ownerDocument.defaultView ?? window;
    const placeIt = () => {
      const p = flyoutAt(item.getBoundingClientRect(), el.offsetWidth, el.offsetHeight, win.innerWidth, win.innerHeight);
      el.style.left = `${p.left}px`;
      el.style.top = `${p.top}px`;
    };
    placeIt();
    if (focusFirst.current) {
      focusFirst.current = false;
      step(el, "Home", null);
    }
    const ro = new ResizeObserver(placeIt);
    ro.observe(el);
    return () => ro.disconnect();
  }, [open]);

  const onKeyDown = (e: ReactKeyboardEvent) => {
    const inFlyout = !!fly.current?.contains(e.target as Node);
    if (!inFlyout && e.target === trigger.current && e.key === "ArrowRight") show(true);
    else if (inFlyout && (e.key === "ArrowLeft" || e.key === "Escape")) hide();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  return (
    <div className="menu-sub" onMouseEnter={() => !props.disabled && show(false)} onMouseLeave={() => setOpen(false)} onKeyDown={onKeyDown}>
      <button
        ref={trigger}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={open}
        disabled={props.disabled}
        title={props.title}
        // A click from the keyboard (Enter / Space) has no pointer: its first entry takes the focus.
        onClick={(e) => show(e.detail === 0)}
      >
        {props.label} <span className="menu-sub-arrow">▸</span>
      </button>
      {open && (
        <div className="context-menu menu-flyout" role="menu" ref={fly}>
          {props.children}
        </div>
      )}
    </div>
  );
}
