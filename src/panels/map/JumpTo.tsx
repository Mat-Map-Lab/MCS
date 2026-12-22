// "Jump to…" on the maps' right-click menu (DATA Flight Map, PLAN Planner Map): a window where the
// user types a position in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM,
// MGRS: core/coords.ts parsePosition) and the map moves there. Nothing else changes (no
// waypoint, no vehicle command), and nothing is asked of the internet.
import { useEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { createPortal } from "react-dom";
import { MenuItem } from "../../shell/ContextMenu";
import type { Map as MlMap } from "maplibre-gl";
import { formatPosition, parsePosition, useCoordFormat } from "../../core/coords";

/** Where the map goes. */
export interface JumpTarget {
  lat: number;
  lon: number;
}

/** Zoom the map shows a typed position at, at least (a closer view is kept). */
export const JUMP_ZOOM = 15;

/** Center `map` on `t`. */
export function jumpMap(map: MlMap, t: JumpTarget) {
  map.easeTo({ center: [t.lon, t.lat], zoom: Math.max(map.getZoom(), JUMP_ZOOM), duration: 600 });
}

/** The menu entry, in the map tools' group (after Measure distance: neither changes the plan or
 *  the vehicle). `onOpen` opens the window; `done` closes the menu. */
export function JumpToMenuItem(props: { onOpen: () => void; done: () => void }) {
  return (
    <MenuItem
      title={t`Move the map to coordinates (decimal degrees, degrees-minutes-seconds, UTM or MGRS)`}
      onClick={() => {
        props.onOpen();
        props.done();
      }}
    >
      <Trans>Jump to…</Trans>
    </MenuItem>
  );
}

/** What was typed last (the window opens with it, selected). */
let lastText = "";

/** The "Jump to" window. Enter (or Go) jumps to the position typed; Esc cancels. On closing, the
 *  focus goes back where it was, or (it was on the right-click menu, now gone) to `returnFocus`:
 *  the map. */
export function JumpToDialog(props: {
  doc: Document;
  onJump: (t: JumpTarget) => void;
  onClose: () => void;
  returnFocus?: () => HTMLElement | null | undefined;
}) {
  const format = useCoordFormat();
  const [text, setText] = useState(lastText);
  const [error, setError] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const returnFocus = useRef(props.returnFocus);
  returnFocus.current = props.returnFocus;
  useEffect(() => {
    const before = props.doc.activeElement as HTMLElement | null;
    input.current?.focus();
    input.current?.select();
    return () => {
      const back = before?.isConnected && before !== props.doc.body ? before : returnFocus.current?.();
      back?.focus({ preventScroll: true });
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const go = () => {
    if (!text.trim()) return;
    lastText = text;
    const p = parsePosition(text.trim());
    if (!p) return setError(true);
    props.onJump(p);
    props.onClose();
  };

  // An example in the format the user sees positions in (SYSTEM > Settings).
  const example = formatPosition(41.858, -87.6085, 4, format);

  return createPortal(
    <div className="modal-backdrop" onMouseDown={props.onClose}>
      <div
        className="modal jump-to-modal"
        role="dialog"
        aria-modal="true"
        aria-label={t`Jump to`}
        onMouseDown={(e) => {
          e.stopPropagation();
          // A click on the window's background keeps the focus in the window (not the page body,
          // where its keys would go past it).
          if (!(e.target as HTMLElement).closest("input, button, select, textarea")) e.preventDefault();
        }}
        onKeyDown={(e) => {
          // The window's keys are its own: Enter / Esc must not also reach the map's listeners
          // on the window (finish a fence polygon, finish or cancel measuring).
          e.stopPropagation();
          if (e.key === "Escape") props.onClose();
          // Tab and Shift+Tab go round the window, never to the app behind it.
          if (e.key === "Tab") {
            const stops = [...e.currentTarget.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
            const i = stops.indexOf(e.target as HTMLElement);
            const next = e.shiftKey ? (i <= 0 ? stops.length - 1 : i - 1) : i === stops.length - 1 ? 0 : i + 1;
            e.preventDefault();
            stops[next]?.focus();
          }
        }}
      >
        <div className="modal-head">
          <Trans>Jump to</Trans>
        </div>
        <div className="jump-to-body">
          <input
            ref={input}
            aria-label={t`Coordinates`}
            aria-invalid={error}
            aria-describedby={error ? "jump-to-error" : undefined}
            placeholder={t`Coordinates`}
            spellCheck={false}
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              setError(false);
            }}
            onKeyDown={(e) => {
              // Not the Enter that confirms an input method's candidate (IME).
              if (e.key === "Enter" && !e.nativeEvent.isComposing) go();
            }}
          />
          <div className="muted jump-to-note">
            <Trans>
              Decimal degrees, degrees-minutes-seconds, UTM or MGRS, e.g. <span className="jump-to-example">{example}</span>.
            </Trans>
          </div>
          {/* Room reserved, so the window doesn't grow when the message appears. */}
          <div className="jump-to-message" aria-live="polite">
            {error && (
              <div id="jump-to-error" className="warn-text">
                <Trans>Not a position MCS reads.</Trans>
              </div>
            )}
          </div>
        </div>
        <div className="modal-actions">
          <span className="grow" />
          <button className="primary" disabled={!text.trim()} onClick={go}>
            <Trans context="button: jump to the typed position">Go</Trans>
          </button>
          <button onClick={props.onClose}>
            <Trans>Cancel</Trans>
          </button>
        </div>
      </div>
    </div>,
    props.doc.body,
  );
}
