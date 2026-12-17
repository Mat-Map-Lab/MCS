// The top menu's screen buttons. They sit in a strip that scrolls sideways when there
// are more than fit (mouse wheel, the ‹ › arrows shown at an edge while more is hidden there, or
// drag near an edge); +,
// the ▾ list of every screen and RESET SCREENS stay outside it, always visible. Drag a screen to reorder. Right-click a screen for its
// menu: rename, icon, duplicate, delete (screens you added) or reset (DATA / PLAN / SIMULATION: only built-in
// screens have a default layout to go back to). The built-in pages
// (VEHICLE, SYSTEM, LAYOUT) are locked for now. "+" at the end adds a screen:
// a copy of the one shown, or one started from the DATA / PLAN / SIMULATION layout or empty.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { removeSettings } from "../core/settings";
import { useStore } from "../core/store";
import { ConfirmButton } from "./ConfirmButton";
import { HOME_SCREEN, screenStore } from "./navigation";
import { useUiLocked } from "./uiLock";
import {
  SCREEN_ICONS,
  type ScreenEntry,
  NEW_SCREEN_TEMPLATES,
  type TemplateId,
  insertScreen,
  moveScreenTo,
  neighborOf,
  setScreenHidden,
  newScreenId,
  removeScreen,
  resetBuiltInScreens,
  screenById,
  screensStore,
  uniqueLabel,
  updateScreen,
  workspaceIdOf,
} from "./screens";
import { cloneLayout, forgetLayout, resetLayout, resetLayouts } from "./Workspace";

type Menu = { x: number; y: number } & ({ kind: "screen"; id: string; rename?: boolean } | { kind: "add" } | { kind: "all" });

/** Add a screen and show it, with its menu open to name it. */
function addScreen(source: { template: TemplateId } | { copyOf: ScreenEntry }): string {
  const id = newScreenId();
  if ("copyOf" in source) {
    const from = source.copyOf;
    cloneLayout(workspaceIdOf(from.id), id);
    insertScreen({ id, label: uniqueLabel(from.label), icon: from.icon, kind: "workspace", template: from.template ?? "empty" }, from.id);
  } else {
    insertScreen({ id, label: uniqueLabel("SCREEN"), icon: "◫", kind: "workspace", template: source.template });
  }
  screenStore.set(id);
  return id;
}

/** LOG REVIEW's own workspace (a page, not a workspace screen): its layout resets with the
 *  built-in screens'. */
const LOG_REVIEW_WORKSPACE = "logReview";

/**
 * ⚙ > Reset all UI: every screen you made deleted (with its layout and panel-copy settings), the
 * built-in screens back to default (shown, names, order) and DATA / PLAN / SIMULATION / LOG REVIEW
 * in their default layouts with every pop-out closed. Units, HUD layout, logic functions, parameter groups and the data
 * folder are not touched.
 */
export function resetAllUi() {
  for (const s of screensStore.get()) if (!s.builtIn) forgetLayout(workspaceIdOf(s.id));
  // Copies on the built-in screens go with their layouts.
  removeSettings((k) => /@[^@]+~[^@]+$/.test(k));
  screenStore.set(HOME_SCREEN);
  screensStore.set(screensStore.get().filter((s) => s.builtIn));
  resetBuiltInScreens();
  resetLayouts([
    ...screensStore
      .get()
      .filter((s) => s.kind === "workspace")
      .map((s) => workspaceIdOf(s.id)),
    LOG_REVIEW_WORKSPACE,
  ]);
}

function hideScreen(id: string) {
  if (screenStore.get() === id) screenStore.set(neighborOf(id));
  setScreenHidden(id, true);
}

function deleteScreen(id: string) {
  const s = screenById(id);
  if (!s || s.builtIn) return;
  if (screenStore.get() === id) screenStore.set(neighborOf(id));
  forgetLayout(workspaceIdOf(id));
  removeScreen(id);
}

export function ScreenMenu() {
  const screens = useStore(screensStore);
  const current = useStore(screenStore);
  const [menu, setMenu] = useState<Menu | null>(null);
  // The layout lock: screens can still be switched (and listed), not changed.
  const locked = useUiLocked();
  useEffect(() => {
    if (locked) setMenu((m) => (m?.kind === "all" ? m : null));
  }, [locked]);
  const navRef = useRef<HTMLElement>(null);
  // Dragging a screen button: which one, and where it would land (before / after a button).
  const [dragging, setDragging] = useState<string | null>(null);
  const [dropAt, setDropAt] = useState<{ id: string; after: boolean } | null>(null);
  const endDrag = () => {
    setDragging(null);
    setDropAt(null);
  };

  // The scrolling strip: whether more screens are hidden off its left / right edge.
  const stripRef = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState({ left: false, right: false });
  const measure = useCallback(() => {
    const el = stripRef.current;
    if (!el) return;
    const left = el.scrollLeft > 1;
    const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
    setMore((m) => (m.left === left && m.right === right ? m : { left, right }));
  }, []);
  useEffect(() => {
    const el = stripRef.current;
    if (!el) return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [measure]);
  useLayoutEffect(measure, [screens, measure]);
  /** Scroll the strip most of its width left (-1) or right (1). */
  const scrollStrip = (dir: -1 | 1) => {
    const el = stripRef.current;
    if (el) el.scrollBy({ left: dir * Math.max(80, el.clientWidth * 0.8), behavior: "smooth" });
  };
  // The screen being shown is always in view, except right after RESET SCREENS, which scrolls
  // the strip all the way left so the built-in screens are what you see.
  const scrollHome = useRef(false);
  useEffect(() => {
    if (scrollHome.current) {
      scrollHome.current = false;
      stripRef.current?.scrollTo({ left: 0 });
      return;
    }
    stripRef.current?.querySelector(`[data-screen="${current}"]`)?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }, [current, screens]);

  useEffect(() => {
    if (!menu) return;
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent && e.key !== "Escape") return;
      if (e instanceof MouseEvent && (e.target as HTMLElement).closest(".screen-menu")) return;
      setMenu(null);
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", close);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", close);
      window.removeEventListener("blur", close);
    };
  }, [menu]);

  /** The menu under a screen's button. */
  const menuAt = (id: string, rename = false) => {
    const el = navRef.current?.querySelector<HTMLElement>(`[data-screen="${id}"]`);
    const r = el?.getBoundingClientRect();
    setMenu({ kind: "screen", id, rename, x: Math.min(r?.left ?? 0, window.innerWidth - 270), y: r?.bottom ?? 60 });
  };

  const add = (source: Parameters<typeof addScreen>[0]) => {
    const id = addScreen(source);
    setMenu(null);
    requestAnimationFrame(() => menuAt(id, true));
  };

  const shown = menu?.kind === "screen" ? screens.find((s) => s.id === menu.id) : undefined;
  const currentScreen = screens.find((s) => s.id === current);

  return (
    <>
      <nav className="menu" ref={navRef}>
        <div className="menu-strip-wrap">
          {more.left && (
            <button className="strip-arrow left" title="More screens" onClick={() => scrollStrip(-1)}>
              ‹
            </button>
          )}
          {more.right && (
            <button className="strip-arrow right" title="More screens" onClick={() => scrollStrip(1)}>
              ›
            </button>
          )}
          <div
            ref={stripRef}
            className="menu-strip"
            onScroll={measure}
            // The wheel scrolls the strip sideways.
            onWheel={(e) => {
              if (e.deltaX === 0 && stripRef.current) stripRef.current.scrollLeft += e.deltaY;
            }}
            // Dragging a screen near an edge scrolls the strip, to drop it on a screen out of view.
            onDragOver={(e) => {
              const el = stripRef.current;
              if (!dragging || !el) return;
              const r = el.getBoundingClientRect();
              if (e.clientX < r.left + 40) el.scrollLeft -= 12;
              else if (e.clientX > r.right - 40) el.scrollLeft += 12;
            }}
          >
            {screens
              .filter((s) => !s.hidden)
              .map((s) => {
                return (
                  <button
                    key={s.id}
                    data-screen={s.id}
                    className={`menu-item ${current === s.id ? "active" : ""}${dragging === s.id ? " dragging" : ""}${
                      dropAt?.id === s.id ? (dropAt.after ? " drop-after" : " drop-before") : ""
                    }`}
                    onClick={() => screenStore.set(s.id)}
                    draggable={!locked}
                    onDragStart={(e) => {
                      e.dataTransfer.setData("application/x-mcs-screen", s.id);
                      e.dataTransfer.effectAllowed = "move";
                      setDragging(s.id);
                      setMenu(null);
                    }}
                    onDragOver={(e) => {
                      if (!dragging) return;
                      e.preventDefault();
                      e.dataTransfer.dropEffect = "move";
                      const r = e.currentTarget.getBoundingClientRect();
                      const after = e.clientX > r.left + r.width / 2;
                      if (dropAt?.id !== s.id || dropAt.after !== after) setDropAt({ id: s.id, after });
                    }}
                    onDrop={(e) => {
                      e.preventDefault();
                      if (dragging && dropAt) moveScreenTo(dragging, dropAt.id, dropAt.after);
                      endDrag();
                    }}
                    onDragEnd={endDrag}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      if (!locked) menuAt(s.id);
                    }}
                  >
                    <span className="menu-icon">{s.icon}</span>
                    <span className="menu-label">{s.label}</span>
                    {s.kind === "page" && (
                      <span className="menu-lock" aria-label="locked">
                        🔒
                      </span>
                    )}
                  </button>
                );
              })}
          </div>
        </div>
        {(more.left || more.right) && (
          <button
            className="menu-add menu-all"
            title="All screens"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              setMenu({ kind: "all", x: Math.min(r.left, window.innerWidth - 260), y: r.bottom });
            }}
          >
            ▾
          </button>
        )}
        {!locked && (
          <>
            <button
              className="menu-add"
              title="Add a screen"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                setMenu({ kind: "add", x: Math.min(r.left, window.innerWidth - 230), y: r.bottom });
              }}
            >
              +
            </button>
            <span className="menu-sep" />
            {/* The "get me my windows back" button: the built-in screens back to default (all shown, in
            their default order before the user's screens, default names); DATA and PLAN to their
            default layouts, their pop-outs closed. Screens the user made are left alone. */}
            <ConfirmButton
              keepSize={false}
              className="menu-item menu-reset"
              confirmId="resetScreens"
              label={
                <>
                  <span className="menu-icon">⟲</span>
                  <span className="menu-label">RESET SCREENS</span>
                </>
              }
              confirmLabel={
                <>
                  <span className="menu-icon">⟲</span>
                  <span className="menu-label">CONFIRM</span>
                </>
              }
              title="Built-in screens back to default: all shown, in their usual order, DATA, PLAN, SIMULATION and LOG REVIEW in their default layouts (pop-outs closed). Your own screens are not changed. (Click twice)"
              onConfirm={() => {
                scrollHome.current = true;
                resetBuiltInScreens();
                resetLayouts([
                  ...screensStore
                    .get()
                    .filter((s) => s.kind === "workspace" && s.builtIn)
                    .map((s) => workspaceIdOf(s.id)),
                  LOG_REVIEW_WORKSPACE,
                ]);
              }}
            />
          </>
        )}
      </nav>

      {menu?.kind === "all" &&
        createPortal(
          <div className="context-menu screen-menu screen-list" style={{ left: menu.x, top: menu.y }}>
            <div className="settings-title">Screens</div>
            {screens
              .filter((s) => !s.hidden)
              .map((s) => (
                <button
                  key={s.id}
                  className={s.id === current ? "active" : ""}
                  onClick={() => {
                    screenStore.set(s.id);
                    setMenu(null);
                  }}
                >
                  <span className="screen-list-icon">{s.icon}</span> {s.label}
                  {s.kind === "page" && <span className="muted"> 🔒</span>}
                </button>
              ))}
          </div>,
          document.body,
        )}

      {menu?.kind === "add" &&
        createPortal(
          <div className="context-menu screen-menu" style={{ left: menu.x, top: menu.y }}>
            <div className="settings-title">New screen</div>
            {currentScreen?.kind === "workspace" && <button onClick={() => add({ copyOf: currentScreen })}>Copy of {currentScreen.label}</button>}
            {NEW_SCREEN_TEMPLATES.map((t) => (
              <button key={t.id} onClick={() => add({ template: t.id })}>
                {t.id === "empty" ? "Empty" : `From the ${t.label}`}
              </button>
            ))}
            {screens.some((s) => s.hidden) && (
              <>
                <hr />
                <div className="settings-title">Hidden screens</div>
                {screens
                  .filter((s) => s.hidden)
                  .map((s) => (
                    <button
                      key={s.id}
                      onClick={() => {
                        setScreenHidden(s.id, false);
                        screenStore.set(s.id);
                        setMenu(null);
                      }}
                    >
                      {s.icon} Show {s.label}
                    </button>
                  ))}
              </>
            )}
          </div>,
          document.body,
        )}

      {menu?.kind === "screen" &&
        shown &&
        createPortal(
          <div className="context-menu screen-menu" style={{ left: menu.x, top: menu.y }}>
            {shown.kind === "page" ? (
              <div className="screen-menu-note">
                <b>{shown.label}</b> 🔒
                <div className="muted small">A built-in page: it can't be renamed, changed or deleted yet.</div>
              </div>
            ) : (
              <>
                <div className="settings-title">Name</div>
                <input
                  className="screen-name"
                  defaultValue={shown.label}
                  autoFocus={menu.rename}
                  onFocus={(e) => e.currentTarget.select()}
                  maxLength={24}
                  onChange={(e) => updateScreen(shown.id, { label: e.target.value.trim() || shown.label })}
                  onKeyDown={(e) => {
                    e.stopPropagation();
                    if (e.key === "Enter" || e.key === "Escape") setMenu(null);
                  }}
                />
                <div className="settings-title">Icon</div>
                <div className="screen-icons">
                  {SCREEN_ICONS.map((icon) => (
                    <button key={icon} className={icon === shown.icon ? "selected" : ""} onClick={() => updateScreen(shown.id, { icon })}>
                      {icon}
                    </button>
                  ))}
                </div>
                <hr />
                <button onClick={() => add({ copyOf: shown })}>Duplicate</button>
              </>
            )}
            {shown.kind === "workspace" &&
              (shown.builtIn ? (
                <>
                  <button
                    onClick={() => {
                      resetLayout(workspaceIdOf(shown.id));
                      setMenu(null);
                    }}
                    title="Put this screen's panels back in their default places"
                  >
                    Reset {shown.label} layout
                  </button>
                </>
              ) : (
                <ConfirmButton
                  keepSize={false}
                  className="danger-text"
                  confirmId="deleteScreen"
                  label="Delete screen"
                  confirmLabel="Click again to delete"
                  title="Delete this screen and its layout"
                  onConfirm={() => {
                    deleteScreen(shown.id);
                    setMenu(null);
                  }}
                />
              ))}
            {shown.builtIn && (
              <>
                <hr />
                <button
                  disabled={screens.filter((x) => !x.hidden).length < 2}
                  onClick={() => {
                    hideScreen(shown.id);
                    setMenu(null);
                  }}
                  title="Take it off the top menu; + shows it again"
                >
                  Hide {shown.label}
                </button>
                <div className="muted small screen-menu-note">Built-in: can be hidden, not deleted.</div>
              </>
            )}
          </div>,
          document.body,
        )}
    </>
  );
}
