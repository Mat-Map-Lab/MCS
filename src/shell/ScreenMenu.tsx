// The top menu's screen buttons. They sit in a strip that scrolls sideways when there
// are more than fit (mouse wheel, the ‹ › arrows shown at an edge while more is hidden there, or
// drag near an edge); +,
// the ▾ list of every screen and RESET SCREENS stay outside it, always visible. Drag a screen to reorder. Right-click a screen for its
// menu: rename, icon, duplicate, delete (screens you added) or reset (DATA / PLAN / SIMULATE: only built-in
// screens have a default layout to go back to). The built-in pages
// (VEHICLE, SYSTEM, LAYOUT) are locked for now. "+" at the end adds a screen:
// a copy of the one shown, or one started from the DATA / PLAN / SIMULATE layout or empty.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { removeSettings } from "../core/settings";
import { useStore } from "../core/store";
import { ConfirmButton } from "./ConfirmButton";
import { ContextMenu, MenuItem } from "./ContextMenu";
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
  screenLabel,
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
    insertScreen({ id, label: uniqueLabel(screenLabel(from)), icon: from.icon, kind: "workspace", template: from.template ?? "empty" }, from.id);
  } else {
    insertScreen({
      id,
      label: uniqueLabel(t({ message: "SCREEN", context: "name of a new screen" })),
      icon: "◫",
      kind: "workspace",
      template: source.template,
    });
  }
  screenStore.set(id);
  return id;
}

/**
 * ⚙ > Reset all UI: every screen you made deleted (with its layout and panel-copy settings), the
 * built-in screens back to default (shown, names, order) and DATA / PLAN / SIMULATE / REVIEW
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
  const shownName = shown ? screenLabel(shown) : "";
  const currentName = currentScreen ? screenLabel(currentScreen) : "";

  return (
    <>
      <nav className="menu" ref={navRef}>
        <div className="menu-strip-wrap">
          {more.left && (
            <button className="strip-arrow left" title={t`More screens`} onClick={() => scrollStrip(-1)}>
              ‹
            </button>
          )}
          {more.right && (
            <button className="strip-arrow right" title={t`More screens`} onClick={() => scrollStrip(1)}>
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
                    aria-current={current === s.id ? "page" : undefined}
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
                    <span className="menu-label">{screenLabel(s)}</span>
                    {s.kind === "page" && (
                      <span className="menu-lock" aria-label={t`locked`}>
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
            title={t`All screens`}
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
              title={t`Add a screen`}
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                setMenu({ kind: "add", x: Math.min(r.left, window.innerWidth - 230), y: r.bottom });
              }}
            >
              +
            </button>
            <span className="menu-sep" />
            {/* The "get me my windows back" button: the built-in screens back to default (all shown, in
            their default order before the user's screens, default names); FLIGHT and MISSION to their
            default layouts, their pop-outs closed. Screens the user made are left alone. */}
            <ConfirmButton
              keepSize={false}
              className="menu-item menu-reset"
              confirmId="resetScreens"
              label={
                <>
                  <span className="menu-icon">⟲</span>
                  <span className="menu-label">
                    <Trans>RESET SCREENS</Trans>
                  </span>
                </>
              }
              confirmLabel={
                <>
                  <span className="menu-icon">⟲</span>
                  <span className="menu-label">
                    <Trans>CONFIRM</Trans>
                  </span>
                </>
              }
              title={t`Built-in screens back to default: all shown, in their usual order, FLIGHT, MISSION, REVIEW and SIMULATE in their default layouts (pop-outs closed). Your own screens are not changed. (Click twice)`}
              onConfirm={() => {
                scrollHome.current = true;
                resetBuiltInScreens();
                resetLayouts([
                  ...screensStore
                    .get()
                    .filter((s) => s.kind === "workspace" && s.builtIn)
                    .map((s) => workspaceIdOf(s.id)),
                ]);
              }}
            />
          </>
        )}
      </nav>

      {menu?.kind === "all" && (
        <ContextMenu x={menu.x} y={menu.y} className="screen-menu screen-list" onClose={() => setMenu(null)}>
          <div className="settings-title">
            <Trans>Screens</Trans>
          </div>
          {screens
            .filter((s) => !s.hidden)
            .map((s) => (
              <MenuItem
                key={s.id}
                className={s.id === current ? "active" : ""}
                onClick={() => {
                  screenStore.set(s.id);
                  setMenu(null);
                }}
              >
                <span className="screen-list-icon">{s.icon}</span> {screenLabel(s)}
                {s.kind === "page" && <span className="muted"> 🔒</span>}
              </MenuItem>
            ))}
        </ContextMenu>
      )}

      {menu?.kind === "add" && (
        <ContextMenu x={menu.x} y={menu.y} className="screen-menu" onClose={() => setMenu(null)}>
          <div className="settings-title">
            <Trans>New screen</Trans>
          </div>
          {currentScreen?.kind === "workspace" && (
            <MenuItem onClick={() => add({ copyOf: currentScreen })}>
              <Trans>Copy of {currentName}</Trans>
            </MenuItem>
          )}
          {NEW_SCREEN_TEMPLATES.map((tp) => {
            const layout = tp.label;
            return (
              <MenuItem key={tp.id} onClick={() => add({ template: tp.id })}>
                {tp.id === "empty" ? layout : t`From the ${layout}`}
              </MenuItem>
            );
          })}
          {screens.some((s) => s.hidden) && (
            <>
              <hr />
              <div className="settings-title">
                <Trans>Hidden screens</Trans>
              </div>
              {screens
                .filter((s) => s.hidden)
                .map((s) => {
                  const name = screenLabel(s);
                  return (
                    <MenuItem
                      key={s.id}
                      onClick={() => {
                        setScreenHidden(s.id, false);
                        screenStore.set(s.id);
                        setMenu(null);
                      }}
                    >
                      {s.icon} <Trans>Show {name}</Trans>
                    </MenuItem>
                  );
                })}
            </>
          )}
        </ContextMenu>
      )}

      {menu?.kind === "screen" && shown && (
        <ContextMenu x={menu.x} y={menu.y} className="screen-menu" onClose={() => setMenu(null)}>
          {shown.kind === "page" ? (
            <div className="screen-menu-note">
              <b>{shownName}</b> 🔒
              <div className="muted small">
                <Trans>A built-in page: it can't be renamed, changed or deleted yet.</Trans>
              </div>
            </div>
          ) : (
            <>
              <div className="settings-title">
                <Trans context="screen name">Name</Trans>
              </div>
              <input
                className="screen-name"
                defaultValue={shownName}
                autoFocus={menu.rename}
                onFocus={(e) => e.currentTarget.select()}
                maxLength={24}
                onChange={(e) => updateScreen(shown.id, { label: e.target.value.trim() || shown.label })}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter" || e.key === "Escape") setMenu(null);
                }}
              />
              <div className="settings-title">
                <Trans>Icon</Trans>
              </div>
              <div className="screen-icons">
                {SCREEN_ICONS.map((icon) => (
                  <button
                    key={icon}
                    role="menuitemradio"
                    aria-checked={icon === shown.icon}
                    className={icon === shown.icon ? "selected" : ""}
                    onClick={() => updateScreen(shown.id, { icon })}
                  >
                    {icon}
                  </button>
                ))}
              </div>
              <hr />
              <MenuItem onClick={() => add({ copyOf: shown })}>
                <Trans>Duplicate</Trans>
              </MenuItem>
            </>
          )}
          {shown.kind === "workspace" &&
            (shown.builtIn ? (
              <>
                <MenuItem
                  onClick={() => {
                    resetLayout(workspaceIdOf(shown.id));
                    setMenu(null);
                  }}
                  title={t`Put this screen's panels back in their default places`}
                >
                  <Trans>Reset {shownName} layout</Trans>
                </MenuItem>
              </>
            ) : (
              <ConfirmButton
                role="menuitem"
                keepSize={false}
                className="danger-text"
                confirmId="deleteScreen"
                label={t`Delete screen`}
                confirmLabel={t`Click again to delete`}
                title={t`Delete this screen and its layout`}
                onConfirm={() => {
                  deleteScreen(shown.id);
                  setMenu(null);
                }}
              />
            ))}
          {shown.builtIn && (
            <>
              <hr />
              <MenuItem
                disabled={screens.filter((x) => !x.hidden).length < 2}
                onClick={() => {
                  hideScreen(shown.id);
                  setMenu(null);
                }}
                title={t`Take it off the top menu; + shows it again`}
              >
                <Trans>Hide {shownName}</Trans>
              </MenuItem>
              <div className="muted small screen-menu-note">
                <Trans>Built-in: can be hidden, not deleted.</Trans>
              </div>
            </>
          )}
        </ContextMenu>
      )}
    </>
  );
}
