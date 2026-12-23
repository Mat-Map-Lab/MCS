// Entering a position the mission table's way, for the table and SIMULATE's start position: Lat and
// Lon as two number cells (decimal degrees; the mouse wheel steps them) or one text cell (DMS, UTM,
// MGRS: SETTINGS > General > Position), and the right-click menu that enters or copies it in
// another format.
import { t } from "@lingui/core/macro";
import { useEffect, useRef, useState } from "react";
import { type CoordFormat, formatPosition, parsePosition, positionTitle } from "../../core/coords";
import { WEB } from "../../core/platform";
import { ContextMenu, MenuItem } from "../../shell/ContextMenu";
import { type EditAction, editActions, editableField } from "../../shell/editMenu";
import { NumCell } from "./NumCell";

/** Latitude / longitude cells: a wheel tick moves this many degrees (~1 m; Shift ~11 m). */
const POS_WHEEL_DEG = 1e-5;

/** The cells a position has in `format`: Lat and Lon in degrees, else one. */
export const positionParts = (format: CoordFormat): readonly ("lat" | "lon" | "pos")[] => (format === "dd" ? ["lat", "lon"] : ["pos"]);

/** One cell of a position: its latitude, its longitude, or all of it as text in `format`. */
export function PositionCell(props: {
  part: "lat" | "lon" | "pos";
  lat: number;
  lon: number;
  format: CoordFormat;
  /** Only what was edited. `record` false: a mouse-wheel tick right after another (one undo step). */
  onCommit: (pos: { lat?: number; lon?: number }, record?: boolean) => boolean | void;
  label?: string;
  disabled?: boolean;
}) {
  const { part, lat, lon, format, onCommit, label, disabled } = props;
  if (part === "pos") {
    return <PosCell lat={lat} lon={lon} format={format} label={label} disabled={disabled} onCommit={(la, lo) => onCommit({ lat: la, lon: lo })} />;
  }
  const max = part === "lat" ? 90 : 180;
  return (
    <NumCell
      value={part === "lat" ? lat : lon}
      decimals={7}
      wheelStep={POS_WHEEL_DEG}
      validate={(v) => Math.abs(v) <= max}
      onCommit={(v, continuing) => onCommit(part === "lat" ? { lat: v } : { lon: v }, !continuing)}
      title={t`Right-click to enter or copy the position as DMS, UTM or MGRS`}
      label={label}
      disabled={disabled}
    />
  );
}

/** A position as one text cell in `format`: the UTM / MGRS column (SYSTEM > Settings > Position),
 *  or a row being entered in a format picked from the position cells' right-click menu. Reads the
 *  text in that format only; commits on Enter / blur only if the text was changed (so a position
 *  isn't moved to the shown meter just by visiting the cell). `autoEdit`: focused when shown;
 *  `onDone` when editing ends. */
export function PosCell(props: {
  lat: number;
  lon: number;
  format: CoordFormat;
  onCommit: (lat: number, lon: number) => boolean | void;
  autoEdit?: boolean;
  onDone?: () => void;
  /** Its name for a screen reader, where no column header gives one. */
  label?: string;
  disabled?: boolean;
}) {
  const shown = formatPosition(props.lat, props.lon, 7, props.format);
  const [text, setText] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (props.autoEdit) ref.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  /** The text when the cell was focused: the position can change meanwhile. */
  const initial = useRef("");
  /** Escape blurs before its draft is cleared: the blur that follows isn't a commit. */
  const cancelled = useRef(false);
  const commit = () => {
    if (cancelled.current) {
      cancelled.current = false;
      props.onDone?.();
      return;
    }
    if (text === null) return;
    if (text.trim() !== initial.current) {
      const p = parsePosition(text, props.format);
      if (!p || props.onCommit(p.lat, p.lon) === false) {
        setBad(true);
        setTimeout(() => setBad(false), 1200);
      }
    }
    setText(null);
    props.onDone?.();
  };
  return (
    <input
      ref={ref}
      className={`num ${bad ? "bad" : ""}`}
      value={text ?? shown}
      placeholder={POS_HINT[props.format]}
      title={`${positionTitle(props.lat, props.lon)}\n${t`Right-click to enter or copy it in another format.`}`}
      aria-label={props.label}
      disabled={props.disabled}
      onFocus={(e) => {
        initial.current = shown;
        setText(shown);
        e.target.select();
      }}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          cancelled.current = true;
          setText(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

const POS_HINT: Record<CoordFormat, string> = {
  get dd() {
    return t({ message: "lat, lon", context: "position format hint: latitude, longitude" });
  },
  dms: `41°51'33.8"N 87°36'30.6"W`,
  utm: "16T 449494 4634344",
  mgrs: "16T DM 49494 34344",
};
export const FORMAT_LABEL: Record<CoordFormat, string> = {
  get dd() {
    return t({ message: "Lat, Lon", context: "position format: latitude, longitude" });
  },
  dms: "DMS",
  utm: "UTM",
  mgrs: "MGRS",
};
const POS_FORMATS: CoordFormat[] = ["dd", "dms", "utm", "mgrs"];

/** "Copy as UTM" and the like. */
const copyAs = (format: string) => t`Copy as ${format}`;

/** A right-clicked position. `edit`: Cut / Copy / Paste / Select all for the field right-clicked
 *  (the menu's first items). */
export interface PositionMenuAt {
  x: number;
  y: number;
  lat: number;
  lon: number;
  edit: EditAction[];
}

export function positionMenuAt(e: React.MouseEvent, lat: number, lon: number): PositionMenuAt {
  // Desktop only, like the edit menu (main.tsx): in a browser its own menu and clipboard rules apply.
  const field = WEB ? null : editableField(e.target);
  return { x: e.clientX, y: e.clientY, lat, lon, edit: field ? editActions(field) : [] };
}

/** The position cells' right-click menu. `onEnterAs`: show one PosCell in that format (`autoEdit`);
 *  `disabled`: the position can only be copied now. */
export function PositionMenu(props: {
  at: PositionMenuAt;
  title: string;
  container: HTMLElement | null;
  onEnterAs: (format: CoordFormat) => void;
  onClose: () => void;
  disabled?: boolean;
}) {
  const { at, onClose } = props;
  return (
    <ContextMenu x={at.x} y={at.y} container={props.container} className="panel-menu wp-pos-menu" onClose={onClose}>
      {at.edit.length > 0 && (
        <>
          {at.edit.map((a) => (
            // No focus on mousedown: the field keeps its selection for Cut / Copy.
            <MenuItem
              key={a.label}
              disabled={!a.enabled}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                onClose();
                a.run();
              }}
            >
              {a.text}
            </MenuItem>
          ))}
          <hr />
        </>
      )}
      <div className="menu-coords">{props.title}</div>
      {POS_FORMATS.map((f) => {
        const example = POS_HINT[f];
        const format = FORMAT_LABEL[f];
        return (
          <MenuItem
            key={`e${f}`}
            disabled={props.disabled}
            title={
              f === "dd"
                ? t`Type the position as latitude, longitude in degrees (e.g. ${example})`
                : f === "dms"
                  ? t`Type the position as degrees, minutes, seconds (e.g. ${example})`
                  : t`Type the position as ${format} (e.g. ${example})`
            }
            onClick={() => {
              props.onEnterAs(f);
              onClose();
            }}
          >
            {t`Enter as ${format}…`}
          </MenuItem>
        );
      })}
      <hr />
      {POS_FORMATS.map((f) => (
        <MenuItem
          key={`c${f}`}
          title={formatPosition(at.lat, at.lon, 7, f)}
          onClick={() => {
            void navigator.clipboard?.writeText(formatPosition(at.lat, at.lon, 7, f));
            onClose();
          }}
        >
          {copyAs(FORMAT_LABEL[f])}
        </MenuItem>
      ))}
    </ContextMenu>
  );
}
