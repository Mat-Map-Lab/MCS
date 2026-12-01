// Closing behaviour for a map's right-click menu: any click outside it (another tab, screen or
// panel), Esc, leaving the app, or the map being hidden closes it.
import { type RefObject, useEffect } from "react";

export function useMenuDismiss(open: boolean, close: () => void, containerRef: RefObject<HTMLElement | null>) {
  useEffect(() => {
    if (!open) return;
    const container = containerRef.current;
    const win = container?.ownerDocument.defaultView ?? window;
    const onDown = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest?.(".context-menu")) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    win.addEventListener("mousedown", onDown, true);
    win.addEventListener("keydown", onKey);
    win.addEventListener("blur", close);
    const ro = new ResizeObserver(() => {
      if (!container || container.clientWidth === 0 || container.clientHeight === 0) close();
    });
    if (container) ro.observe(container);
    return () => {
      win.removeEventListener("mousedown", onDown, true);
      win.removeEventListener("keydown", onKey);
      win.removeEventListener("blur", close);
      ro.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);
}
