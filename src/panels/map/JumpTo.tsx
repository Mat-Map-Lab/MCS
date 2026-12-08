// "Jump to…" on the maps' right-click menu (DATA Flight Map, PLAN Planner Map): a window where the
// user types a position in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM,
// MGRS: core/coords.ts parsePosition) or, while the maps are Online, a place name or address,
// looked up by OpenStreetMap's Nominatim (Rust mcs-map places.rs; the web planner: web/places.ts).
// The map moves there; nothing else changes (no waypoint, no vehicle command).
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Map as MlMap } from "maplibre-gl";
import { api } from "../../core/api";
import { formatPosition, parsePosition, useCoordFormat } from "../../core/coords";
import type { Place } from "../../core/generated";
import { useSetting } from "../../core/settings";
import { MAP_ONLINE_KEY } from "./baseMap";

/** Where the map goes: a position, with the area to show when it is a place. */
export interface JumpTarget {
  lat: number;
  lon: number;
  /** South, west, north, east (degrees). */
  bounds?: [number, number, number, number] | null;
}

/** Zoom the map shows a typed position at, at least (a closer view is kept). */
export const JUMP_ZOOM = 15;

/** Move `map` to `t`: a place's area fills the view, a position is centered. */
export function jumpMap(map: MlMap, t: JumpTarget) {
  const b = t.bounds;
  if (b && b[0] < b[2] && b[1] < b[3]) {
    map.fitBounds([[b[1], b[0]], [b[3], b[2]]], { padding: 40, maxZoom: 17, duration: 600 });
  } else {
    map.easeTo({ center: [t.lon, t.lat], zoom: Math.max(map.getZoom(), JUMP_ZOOM), duration: 600 });
  }
}

/** The menu entry, in the map tools' group (after Measure distance: neither changes the plan or
 *  the vehicle). `onOpen` opens the window; `done` closes the menu. */
export function JumpToMenuItem(props: { onOpen: () => void; done: () => void }) {
  return (
    <button
      title="Move the map to coordinates (any format) or, while the map is Online, to a place"
      onClick={() => {
        props.onOpen();
        props.done();
      }}
    >
      Jump to…
    </button>
  );
}

/** What was typed last (the window opens with it, selected). */
let lastText = "";

type Status =
  | { kind: "idle" }
  | { kind: "searching" }
  | { kind: "found"; places: Place[] }
  | { kind: "message"; text: string };

/**
 * The "Jump to" window. Enter (or Go): a position jumps at once; anything else is looked up as a
 * place while the maps are Online, and the places found are listed to pick from (one found: jumps
 * there). Esc cancels.
 */
export function JumpToDialog(props: { doc: Document; onJump: (t: JumpTarget) => void; onClose: () => void }) {
  const format = useCoordFormat();
  const [online] = useSetting(MAP_ONLINE_KEY, true);
  const [text, setText] = useState(lastText);
  const [status, setStatus] = useState<Status>({ kind: "idle" });
  const input = useRef<HTMLInputElement>(null);
  /** The search whose answer is still wanted (a newer one, or closing, drops older answers). */
  const searchId = useRef(0);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
    return () => {
      searchId.current++;
    };
  }, []);

  const jump = (t: JumpTarget) => {
    props.onJump(t);
    props.onClose();
  };

  const go = () => {
    const q = text.trim();
    if (!q) return;
    lastText = text;
    const p = parsePosition(q);
    if (p) return jump(p);
    if (!online) {
      setStatus({ kind: "message", text: "Not a position MCS reads. Place names are looked up only while the map is Online." });
      return;
    }
    const id = ++searchId.current;
    setStatus({ kind: "searching" });
    api.placeSearch(q).then(
      (places) => {
        if (id !== searchId.current) return;
        if (places.length === 1) return jump(places[0]);
        setStatus(places.length ? { kind: "found", places } : { kind: "message", text: `Nothing found for “${q}”.` });
      },
      (e) => {
        if (id === searchId.current) setStatus({ kind: "message", text: String(e) });
      },
    );
  };

  // An example in the format the user sees positions in (CONFIG > System).
  const example = formatPosition(41.858, -87.6085, 4, format);

  return createPortal(
    <div className="modal-backdrop" onMouseDown={props.onClose}>
      <div
        className="modal jump-to-modal"
        role="dialog"
        aria-label="Jump to"
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onClose();
        }}
      >
        <div className="modal-head">Jump to</div>
        <div className="jump-to-body">
          <input
            ref={input}
            aria-label="Coordinates or place"
            placeholder={online ? "Coordinates or a place" : "Coordinates"}
            spellCheck={false}
            value={text}
            onChange={(e) => {
              setText(e.target.value);
              // A search still running was for the old text: its answer is dropped.
              if (status.kind === "searching") searchId.current++;
              if (status.kind === "message" || status.kind === "searching") setStatus({ kind: "idle" });
            }}
            onKeyDown={(e) => {
              // Not the Enter that confirms an input method's candidate (IME).
              if (e.key === "Enter" && !e.nativeEvent.isComposing) go();
            }}
          />
          <div className="muted jump-to-note">
            Decimal degrees, degrees-minutes-seconds, UTM or MGRS, e.g. <span className="jump-to-example">{example}</span>.
            {online ? " Anything else is looked up as a place name or address." : " Place names are looked up while the map is Online."}
          </div>
          <div className="jump-to-results" aria-live="polite">
            {status.kind === "searching" && <div className="muted">Searching…</div>}
            {status.kind === "message" && <div className="warn-text">{status.text}</div>}
            {status.kind === "found" && (
              <ul role="listbox" aria-label="Places found">
                {status.places.map((p, i) => (
                  <li key={i}>
                    <button role="option" aria-selected={false} title={formatPosition(p.lat, p.lon, 6, format)} onClick={() => jump(p)}>
                      {p.name}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
          {online && (
            <div className="muted jump-to-attribution">
              Place search by Nominatim, data © OpenStreetMap contributors
            </div>
          )}
        </div>
        <div className="modal-actions">
          <span className="grow" />
          <button className="primary" disabled={!text.trim() || status.kind === "searching"} onClick={go}>
            Go
          </button>
          <button onClick={props.onClose}>Cancel</button>
        </div>
      </div>
    </div>,
    props.doc.body,
  );
}
