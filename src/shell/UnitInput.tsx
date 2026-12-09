// Number input for a length / speed / altitude: shows and takes the value in the units chosen on
// SYSTEM > Settings, hands the caller SI. Keeps what is being typed until Enter / blur, so a
// half-typed value isn't rounded away by the conversion.
import { useState } from "react";
import { type Quantity, convert, toSI, useUnits } from "../core/units";

export function UnitInput(props: {
  q: Quantity;
  /** SI value; null = empty. */
  value: number | null;
  onChange: (si: number | null) => void;
  decimals?: number;
  disabled?: boolean;
  placeholder?: string;
  style?: React.CSSProperties;
}) {
  const units = useUnits();
  const [draft, setDraft] = useState<string | null>(null);
  const shown = props.value === null ? "" : String(Number(convert(props.q, props.value, units).toFixed(props.decimals ?? 1)));
  const commit = () => {
    if (draft === null) return;
    const t = draft.trim().replace(",", ".");
    // Unchanged: keep the exact stored value (the display is rounded).
    if (draft.trim() === shown) setDraft(null);
    else if (t === "") props.onChange(null);
    else if (Number.isFinite(Number(t))) props.onChange(toSI(props.q, Number(t), units));
    setDraft(null);
  };
  return (
    <input
      type="text"
      inputMode="decimal"
      className="num"
      disabled={props.disabled}
      placeholder={props.placeholder}
      style={props.style}
      value={draft ?? shown}
      onFocus={() => setDraft(shown)}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") { setDraft(null); (e.target as HTMLInputElement).blur(); }
      }}
    />
  );
}
