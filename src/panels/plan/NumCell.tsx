// The number cell of the mission table, the survey settings and the position cells (PositionCells.tsx).
import { useEffect, useRef, useState } from "react";
import { historyEpoch } from "../../mission/planStore";

/** Mouse-wheel ticks less than this apart are one change (one undo step). */
const WHEEL_BURST_MS = 1000;

/** Text input for a number: commits on Enter/blur only if the text was actually changed. With
 *  `wheelStep`, the mouse wheel steps the value while the cell has the focus (Shift ×10,
 *  Ctrl ×0.1); otherwise the wheel scrolls the table as usual. */
export function NumCell(props: {
  value: number;
  decimals: number;
  /** False: the value was refused (shown like a bad number). `continuing`: a mouse-wheel tick
   *  right after another, to be in the same undo step. `from`: a wheel tick's value before it (a
   *  multi-cell edit steps every cell by the same amount); undefined when typed. */
  onCommit: (v: number, continuing?: boolean, from?: number) => boolean | void;
  /** The value can be none (NaN, shown empty): the cell was emptied. */
  onClear?: () => void;
  /** Mouse-wheel step, in the shown units (with `wheelScaled`: the smallest one). */
  wheelStep?: number;
  /** The wheel step grows with the value: about 1 % of it (three significant figures), so a
   *  10 km leg moves 100 m a tick and a 300 m one 1 m. For lengths, not angles. */
  wheelScaled?: boolean;
  /** Values wrap round at this (bearings: 360). */
  wrap?: number;
  validate?: (v: number) => boolean;
  /** How the value is shown when not being edited (default: up to `decimals` decimals). */
  format?: (v: number) => string;
  title?: string;
  className?: string;
  /** Its name for a screen reader, where no column header gives one. */
  label?: string;
  disabled?: boolean;
  /** One of several cells edited together: what is typed commits even when it is this cell's
   *  value already (the others may differ). */
  multi?: boolean;
  /** Shown instead of the value while another cell edited together is being typed in (its text). */
  mirror?: string | null;
  /** The text as it is typed (null: editing ended), for the other cells edited together. */
  onTyping?: (text: string | null) => void;
}) {
  const plain = (v: number) => (Number.isFinite(v) ? Number(v.toFixed(props.decimals)).toString() : "");
  const fmt = props.format ?? plain;
  const [text, setText] = useState<string | null>(null);
  const initial = useRef("");
  const [bad, setBad] = useState(false);
  const flash = () => {
    setBad(true);
    setTimeout(() => setBad(false), 1200);
  };
  const inputRef = useRef<HTMLInputElement>(null);
  const propsRef = useRef(props);
  propsRef.current = props;
  /** The text being typed (the wheel steps from a valid draft rather than throwing it away). */
  const textRef = useRef(text);
  textRef.current = text;
  /** The last value the wheel set, when, and in which history (the shown value may not have
   *  re-rendered yet). Forgotten when the cell is typed in or focused again, or after an undo /
   *  redo / load (historyEpoch): the next tick starts from the value shown, as a new undo step. */
  const wheeled = useRef<{ value: number; at: number; epoch: number } | null>(null);
  /** Something was typed since the cell was focused. */
  const typedIn = useRef(false);
  const hasWheel = props.wheelStep !== undefined;
  useEffect(() => {
    const el = inputRef.current;
    if (!el || !hasWheel) return;
    const onWheel = (e: WheelEvent) => {
      const p = propsRef.current;
      if (!p.wheelStep || el.ownerDocument.activeElement !== el || e.deltaY === 0) return;
      e.preventDefault(); // not the table's scroll (nor, with Ctrl, the page zoom)
      const now = performance.now();
      const last = wheeled.current;
      const continuing = !!last && now - last.at < WHEEL_BURST_MS && last.epoch === historyEpoch();
      // A new edit starts from a number typed and not yet committed, else from the value shown.
      const draft = textRef.current?.trim() ?? "";
      const typed = draft !== "" && draft !== initial.current.trim() ? Number(draft.replace(",", ".")) : NaN;
      const from = continuing ? last.value : Number.isFinite(typed) ? typed : p.value;
      const base = p.wheelScaled && Math.abs(from) > 0 ? Math.max(p.wheelStep, 10 ** (Math.floor(Math.log10(Math.abs(from))) - 2)) : p.wheelStep;
      const step = base * (e.shiftKey ? 10 : e.ctrlKey ? 0.1 : 1);
      // To the next whole step up or down (133.4 → 134 → 135).
      let v = e.deltaY < 0 ? (Math.floor(from / step + 1e-9) + 1) * step : (Math.ceil(from / step - 1e-9) - 1) * step;
      v = Number(v.toFixed(10));
      if (p.wrap) v = ((v % p.wrap) + p.wrap) % p.wrap;
      if ((p.validate && !p.validate(v)) || p.onCommit(v, continuing, from) === false) return flash();
      wheeled.current = { value: v, at: now, epoch: historyEpoch() };
      const shown = Number.isFinite(v) ? Number(v.toFixed(p.decimals)).toString() : "";
      initial.current = shown; // already committed: leaving the cell doesn't commit it again
      typedIn.current = false;
      setText(shown);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [hasWheel]);

  /** Escape blurs before its draft is cleared: the blur that follows isn't a commit. */
  const cancelled = useRef(false);
  const commit = () => {
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
    if (text === null) return;
    const changed = text.trim() !== initial.current.trim() || (!!props.multi && typedIn.current);
    const n = Number(text.trim().replace(",", "."));
    if (changed) {
      if (text.trim() === "" && props.onClear) props.onClear();
      else if (text.trim() === "" || !Number.isFinite(n) || (props.validate && !props.validate(n)) || props.onCommit(n) === false) flash();
    }
    setText(null);
    props.onTyping?.(null);
  };

  return (
    <input
      ref={inputRef}
      className={`num ${bad ? "bad" : ""} ${props.className ?? ""}`}
      value={text ?? props.mirror ?? fmt(props.value)}
      title={props.title}
      aria-label={props.label}
      disabled={props.disabled}
      onFocus={(e) => {
        wheeled.current = null;
        typedIn.current = false;
        initial.current = plain(props.value);
        setText(initial.current);
        e.target.select();
      }}
      onChange={(e) => {
        wheeled.current = null;
        typedIn.current = true;
        setText(e.target.value);
        props.onTyping?.(e.target.value);
      }}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          cancelled.current = true;
          setText(null);
          props.onTyping?.(null);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
