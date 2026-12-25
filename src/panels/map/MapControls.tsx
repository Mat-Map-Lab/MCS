// The controls every map has, in the same places on every map (Flight Map, PLAN,
// Log Review, 3D):
//  - top left, Tools: a column of named tool buttons, what acts on the map (click adds, fence shapes, box / lasso, clear track);
//    nothing on maps without tools. Under it, notes that must stay in view (MapNotes: chart
//    edition, a radar loop's age and player) and the page's own ("waiting for position");
//    "cached only" is bottom right (the map's note slot);
//  - top right, View, under zoom and the compass (the map's view slot, baseMap.tsx): buttons
//    that move the camera (follow, center, fit; the 3D cameras), then Layers; just left of it,
//    the Flight Map's wind;
//    (Synthetic Vision has no View column: its Layers is the one tool, top left);
//  - Layers opens a panel beside it: the base map and overlay (MapTypeControls), then what the
//    page draws of its own, each with a switch and its legend color (dataLayers.ts).
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import type { Map as MlMap } from "maplibre-gl";
import { usePanelSetting } from "../instances";
import { CachedOnlyNote, MAP_TYPE_KEY, MapNotes, MapTypeControls, noteSlotOf, viewSlotOf } from "./baseMap";
import { type DataLayer, applyHiddenLayers, hiddenIn, renamedList, toggledIn } from "./dataLayers";

export interface MapControlsProps {
  map: MlMap | null;
  /** This map's map type setting (copies of a map can have their own). */
  typeKey?: string;
  /** This map's overlay setting (the 2D maps share one; the 3D views each have their own). */
  overlayKey?: string;
  /** Top left: what acts on the map. Leave out on maps without tools. */
  tools?: ReactNode;
  /** Extra classes for the tools bar (the phone folds part of it). */
  toolsClass?: string;
  /** Top right, above Layers: ViewButtons. */
  view?: ReactNode;
  /** The Layers panel after the base map: LayersSections. */
  layers?: ReactNode;
  /** The Layers panel before the base map (the 3D map's terrain, which says whether there is one). */
  layersTop?: ReactNode;
  /** The base map and overlay menus, and their notes on the map (the 3D map without map
   *  imagery has neither). */
  baseMap?: boolean;
  /** On the map under the tools and notes (a status). */
  children?: ReactNode;
  /** Top right, just left of the View column (the wind). */
  besideView?: ReactNode;
  /** Layers as the only tool, top left, and no View column (Synthetic Vision: one button). */
  layersInTools?: boolean;
}

export function MapControls({
  map,
  typeKey = MAP_TYPE_KEY,
  overlayKey,
  tools,
  toolsClass,
  view,
  layers,
  layersTop,
  baseMap = true,
  children,
  besideView,
  layersInTools = false,
}: MapControlsProps) {
  const slot = viewSlotOf(map);
  const noteSlot = noteSlotOf(map);
  const layersPanel = (
    <>
      {layersTop}
      {baseMap && (
        <LayersSection title={t`Base map`}>
          <MapTypeControls typeKey={typeKey} overlayKey={overlayKey} />
        </LayersSection>
      )}
      {layers}
    </>
  );
  return (
    <>
      <div className="map-top-left">
        {(tools || layersInTools) && (
          <div className={`map-tools ${toolsClass ?? ""}`} role="toolbar" aria-label={t`Map tools`}>
            {tools}
            {layersInTools && <LayersButton inTools>{layersPanel}</LayersButton>}
          </div>
        )}
        {baseMap && <MapNotes typeKey={typeKey} overlayKey={overlayKey} />}
        {children}
      </div>
      {slot &&
        !layersInTools &&
        createPortal(
          <div className="maplibregl-ctrl-group map-view-group" role="toolbar" aria-label={t`Map view`}>
            {view}
            <LayersButton>{layersPanel}</LayersButton>
          </div>,
          slot,
        )}
      {besideView && <div className="map-beside-view">{besideView}</div>}
      {baseMap && noteSlot && createPortal(<CachedOnlyNote typeKey={typeKey} overlayKey={overlayKey} />, noteSlot)}
    </>
  );
}

/** A tool in the Tools column: its icon, with a short name under it. `active`: a tool that is
 *  on (Waypoint, Box) is shown pressed; leave it out for one-shot actions (Clear track). */
export function ToolButton({
  icon,
  label,
  title,
  active,
  className,
  onClick,
}: {
  icon: ReactNode;
  label: string;
  title?: string;
  active?: boolean;
  className?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`map-tool ${active ? "active" : ""} ${className ?? ""}`}
      aria-pressed={active}
      aria-label={label}
      title={title ?? label}
      onClick={onClick}
    >
      <span className="map-tool-icon">{icon}</span>
      <span className="map-tool-label">{label}</span>
    </button>
  );
}

/** One button of the View column: an icon, its name in the tooltip and for screen readers. */
export function ViewButton({
  label,
  title,
  icon,
  active,
  disabled,
  onClick,
}: {
  label: string;
  title?: string;
  icon: ReactNode;
  /** A mode that is on (Follow, the 3D camera): shown pressed. Leave out for plain actions. */
  active?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`map-view-btn ${active ? "active" : ""}`}
      aria-label={label}
      aria-pressed={active}
      title={title ?? label}
      disabled={disabled}
      onClick={onClick}
    >
      {icon}
    </button>
  );
}

/** The Layers button and its panel, beside the button on the page body (a map lives in a
 *  transformed dockview layer; a pop-out has its own document). Any click outside, Esc or a
 *  resize closes it. `inTools`: a tool (icon and name) at top left, its panel opening to the right. */
function LayersButton({ children, inTools = false }: { children: ReactNode; inTools?: boolean }) {
  const [open, setOpen] = useState(false);
  const btn = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; left?: number; right?: number; maxHeight: number } | null>(null);
  useLayoutEffect(() => {
    if (!open || !btn.current) return;
    const r = btn.current.getBoundingClientRect();
    const win = btn.current.ownerDocument.defaultView ?? window;
    const side = inTools ? { left: r.right + 6 } : { right: win.innerWidth - r.left + 6 };
    setPos({ top: r.top, ...side, maxHeight: win.innerHeight - r.top - 8 });
  }, [open, inTools]);
  useEffect(() => {
    if (!open) return;
    const doc = btn.current?.ownerDocument ?? document;
    const win = doc.defaultView ?? window;
    const close = () => setOpen(false);
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!panel.current?.contains(target) && !btn.current?.contains(target)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    win.addEventListener("mousedown", onDown, true);
    win.addEventListener("keydown", onKey);
    win.addEventListener("resize", close);
    return () => {
      win.removeEventListener("mousedown", onDown, true);
      win.removeEventListener("keydown", onKey);
      win.removeEventListener("resize", close);
    };
  }, [open]);
  return (
    <>
      <button
        ref={btn}
        type="button"
        className={`${inTools ? "map-tool" : "map-view-btn"} ${open ? "active" : ""}`}
        aria-label={t`Layers`}
        aria-expanded={open}
        aria-haspopup="dialog"
        title={t`Layers: the base map, an overlay, and what this map draws`}
        onClick={() => setOpen(!open)}
      >
        {inTools ? (
          <>
            <span className="map-tool-icon">
              <IconLayers />
            </span>
            <span className="map-tool-label">
              <Trans>Layers</Trans>
            </span>
          </>
        ) : (
          <IconLayers />
        )}
      </button>
      {open &&
        pos &&
        createPortal(
          <div
            ref={panel}
            className="map-layers-panel"
            role="dialog"
            aria-label={t`Layers`}
            style={{ top: pos.top, left: pos.left, right: pos.right, maxHeight: pos.maxHeight }}
          >
            {children}
          </div>,
          btn.current?.ownerDocument.body ?? document.body,
        )}
    </>
  );
}

/** A titled part of the Layers panel. */
export function LayersSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="layers-section" aria-label={title}>
      <div className="layers-section-title">{title}</div>
      {children}
    </section>
  );
}

/** One switch in the Layers panel, with its legend color. `option`: a small control of that
 *  layer's own, at the right of its row (the track's length). */
export function LayerToggle({
  label,
  checked,
  onChange,
  swatch,
  title,
  disabled,
  option,
}: {
  label: string;
  checked: boolean;
  onChange: (on: boolean) => void;
  swatch?: string;
  title?: string;
  disabled?: boolean;
  option?: ReactNode;
}) {
  const toggle = (
    <label className="layer-toggle" title={title}>
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span className="layer-swatch" style={swatch ? { background: swatch } : undefined} />
      {label}
    </label>
  );
  if (!option) return toggle;
  return (
    <div className="layer-row">
      {toggle}
      <span className="layer-option">{option}</span>
    </div>
  );
}

/** The switches for a map's data layers. `locked`: layers that can't be hidden now, with why
 *  (the list being edited on the PLAN map). */
export function DataLayerToggles({
  defs,
  hidden,
  onToggle,
  locked = {},
  options = {},
}: {
  defs: readonly DataLayer[];
  hidden: ReadonlySet<string>;
  onToggle: (id: string, show: boolean) => void;
  locked?: Record<string, string>;
  /** A layer's small control at the right of its row, by layer id (LayerToggle's `option`). */
  options?: Record<string, ReactNode>;
}) {
  return (
    <>
      {defs.map((d) => (
        <LayerToggle
          key={d.id}
          label={d.label}
          swatch={d.swatch}
          title={locked[d.id] ?? d.title}
          checked={locked[d.id] !== undefined || !hidden.has(d.id)}
          disabled={locked[d.id] !== undefined}
          onChange={(on) => onToggle(d.id, on)}
          option={options[d.id]}
        />
      ))}
    </>
  );
}

const NONE: string[] = [];
const NO_RENAME: Record<string, string> = {};

/** A map's hidden data layers (setting `key`, per panel copy), applied to the map. `locked`
 *  layers are drawn whatever the setting says. `rename`: old layer ids → new, for settings saved
 *  before a rename (rewritten once). `defs` and `rename` must not change between renders. */
export function useDataLayers(
  map: MlMap | null,
  defs: readonly DataLayer[],
  key: string,
  locked: readonly string[] = NONE,
  rename: Readonly<Record<string, string>> = NO_RENAME,
) {
  const [list, setList] = usePanelSetting<string[]>(key, NONE);
  const renamed = renamedList(list, rename);
  useEffect(() => {
    if (renamed) setList(renamed);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [renamed?.join(",")]);
  const current = renamed ?? list;
  const lockedKey = locked.join(",");
  const hidden = hiddenIn(defs, current);
  const hiddenKey = [...hidden].join(",");
  useEffect(() => {
    if (!map) return;
    const shown = new Set(lockedKey ? lockedKey.split(",") : []);
    return applyHiddenLayers(map, defs, new Set([...hidden].filter((id) => !shown.has(id))));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [map, defs, hiddenKey, lockedKey]);
  const toggle = (id: string, show: boolean) => setList(toggledIn(defs, current, id, show));
  return { hidden, toggle };
}

// ---- icons (18 px, drawn in the button's text color)

const Svg = ({ children }: { children: ReactNode }) => (
  <svg
    width="18"
    height="18"
    viewBox="0 0 18 18"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    {children}
  </svg>
);

export const IconLayers = () => (
  <Svg>
    <path d="M9 2.5 16 6.5 9 10.5 2 6.5Z" />
    <path d="M2 9.5 9 13.5 16 9.5" />
    <path d="M2 12.5 9 16.5 16 12.5" />
  </Svg>
);
/** Keep the vehicle centered. */
export const IconFollow = () => (
  <Svg>
    <path d="M15.5 2.5 2.5 8l6 1.5 1.5 6Z" />
  </Svg>
);
/** Center on the vehicle once. */
export const IconCenter = () => (
  <Svg>
    <circle cx="9" cy="9" r="5" />
    <circle cx="9" cy="9" r="1.2" fill="currentColor" />
    <path d="M9 1.5v2.5M9 14v2.5M1.5 9H4M14 9h2.5" />
  </Svg>
);
/** Zoom to show everything. */
export const IconFit = () => (
  <Svg>
    <path d="M2.5 6.5v-4h4M11.5 2.5h4v4M15.5 11.5v4h-4M6.5 15.5h-4v-4" />
  </Svg>
);
/** Orbit: an arrow circling a point. */
export const IconOrbit = () => (
  <Svg>
    <circle cx="9" cy="9" r="1.6" fill="currentColor" />
    <path d="M15.2 7.5A6.5 6.5 0 1 0 14 13" />
    <path d="m15.6 4.3-.4 3.2-3.1-.6" />
  </Svg>
);
/** Behind the vehicle: an aircraft seen from behind and above. */
export const IconChase = () => (
  <Svg>
    <path d="M1.5 10 9 7.5l7.5 2.5M9 4.5v8M6.5 13.5h5" />
  </Svg>
);
/** From the vehicle: an eye. */
export const IconCockpit = () => (
  <Svg>
    <path d="M1.5 9s2.8-5 7.5-5 7.5 5 7.5 5-2.8 5-7.5 5-7.5-5-7.5-5Z" />
    <circle cx="9" cy="9" r="2.2" />
  </Svg>
);
/** 3D (the Map's 3D view): a box seen from the front, "3D" filling its front face. */
export const Icon3d = () => (
  <Svg>
    <path d="M.8 4h13.4v13.2H.8ZM.8 4 3.6 1.2h13.6v13.2l-3 2.8M14.2 4l3-2.8" strokeWidth="1.1" />
    <text x="7.5" y="14.2" textAnchor="middle" fontSize="9.8" fontWeight="900" letterSpacing="-0.6" fill="currentColor" stroke="none" fontFamily="sans-serif">
      3D
    </text>
  </Svg>
);
/** The HUD: a horizon and the aircraft symbol. */
export const IconHud = () => (
  <Svg>
    <rect x="1.5" y="3" width="15" height="12" rx="1.5" />
    <path d="M1.5 10.5 16.5 7.5M6 9h2l1 1 1-1h2" />
  </Svg>
);

// ---- tool icons (same 18 px grid; the Tools column draws them at 22 px)

/** The plan's home: a house. */
export const IconHome = () => (
  <Svg>
    <path d="M2.5 8.5 9 3l6.5 5.5M4.5 7v8h9V7" />
    <path d="M7.5 15v-4h3v4" />
  </Svg>
);
/** Add a waypoint: a map pin with a plus. */
export const IconWaypoint = () => (
  <Svg>
    <path d="M9 16.5s5-4.6 5-8.5a5 5 0 0 0-10 0c0 3.9 5 8.5 5 8.5Z" />
    <path d="M9 5.5v5M6.5 8h5" />
  </Svg>
);
/** Bookmark a moment of the flight log: a bookmark ribbon with a plus. */
export const IconBookmark = () => (
  <Svg>
    <path d="M4.5 2.5h9v13.5L9 12.5l-4.5 3.5Z" />
    <path d="M9 5v5M6.5 7.5h5" />
  </Svg>
);
/** Add a rally point: a flag. */
export const IconRally = () => (
  <Svg>
    <path d="M4 16.5v-14M4 3h9l-2 3 2 3H4" />
  </Svg>
);
/** Add a ground station: an antenna mast with its waves. */
export const IconAntenna = () => (
  <Svg>
    <path d="M9 8.5v8M6 16.5h6M9 8.5 6.5 16.5M9 8.5l2.5 8" />
    <path d="M6.5 6a3.5 3.5 0 0 1 5 0M4.5 4a6.4 6.4 0 0 1 9 0" />
  </Svg>
);
/** Draw a runway: the strip with its centerline, and the approach to it. */
export const IconRunway = () => (
  <Svg>
    <path d="M7 2.5h4l1.5 9h-7Z" />
    <path d="M9 4.5v1.5M9 8v1.5M9 13v1M9 15.5v1" strokeWidth="1.2" />
  </Svg>
);
/** Add a survey area: a polygon with its lawnmower lines. */
export const IconSurvey = () => (
  <Svg>
    <path d="M3 5.5 10 2.5l5.5 5-2 8h-9Z" />
    <path d="M5 5v10M8 4v11.5M11 4.5v11M14 8v5" strokeWidth="1" />
  </Svg>
);
/** Add a circular survey area: a circle with its lines. */
export const IconSurveyCircle = () => (
  <Svg>
    <circle cx="9" cy="9" r="6.5" />
    <path d="M5.5 3.8v10.4M9 2.5v13M12.5 3.8v10.4" strokeWidth="1" />
  </Svg>
);
/** Add a survey along a line: the line in the strip it covers. */
export const IconSurveyLine = () => (
  <Svg>
    <path d="M2.5 13.5 7 8l4 2 4.5-6" />
    <path d="M2 9.8 6 4.8l4.2 2L13 2.8M4.8 15.5l3-4L12 13.6l4-5.6" strokeWidth="1" />
  </Svg>
);
/** A fence polygon (crossed out: exclusion). */
export const IconPolygon = ({ crossed }: { crossed?: boolean }) => (
  <Svg>
    <path d="M3 6 9 2.5 15.5 6l-1.5 8.5h-9Z" />
    {crossed && <path d="m5 13 9-8.5" />}
  </Svg>
);
/** A fence circle (crossed out: exclusion). */
export const IconCircle = ({ crossed }: { crossed?: boolean }) => (
  <Svg>
    <circle cx="9" cy="9" r="6.5" />
    {crossed && <path d="m4.4 13.6 9.2-9.2" />}
  </Svg>
);
/** The fence return point: R in a pin. */
export const IconReturn = () => (
  <Svg>
    <path d="M9 16.5s5-4.6 5-8.5a5 5 0 0 0-10 0c0 3.9 5 8.5 5 8.5Z" />
    <path d="M7.5 11V5h2a1.6 1.6 0 0 1 0 3.2h-2M9.5 8.2l1.5 2.8" strokeWidth="1.3" />
  </Svg>
);
/** Box select: a dashed rectangle. */
export const IconBox = () => (
  <Svg>
    <rect x="2.5" y="3.5" width="13" height="11" strokeDasharray="2.5 2" />
  </Svg>
);
/** Lasso select: a dashed loop with its tail. */
export const IconLasso = () => (
  <Svg>
    <ellipse cx="9.5" cy="7" rx="6.5" ry="4.5" strokeDasharray="2.5 2" />
    <path d="M5 10.5c-1 1.5-.5 3 1 3.5s1.5 2 .5 2.5" />
  </Svg>
);
/** Clear the track: an eraser. */
export const IconClear = () => (
  <Svg>
    <path d="m7 15.5-4-4 8-8 5 5-6.5 7Z" />
    <path d="M7.5 7.5 12 12M7 15.5h8.5" />
  </Svg>
);
/** More tools (the phone). */
export const IconMore = () => (
  <Svg>
    <circle cx="4" cy="9" r="1" fill="currentColor" />
    <circle cx="9" cy="9" r="1" fill="currentColor" />
    <circle cx="14" cy="9" r="1" fill="currentColor" />
  </Svg>
);
