// Pick a color: ready-made swatches, any color (the system's picker) or back to the default.
import { BUTTON_COLORS } from "./buttonColor";

export function ColorPicker(props: {
  swatches: { color: string; label: string }[];
  /** "#rrggbb"; "" = none chosen. */
  value: string;
  disabled?: boolean;
  onPick: (c: string) => void;
  onDefault: () => void;
}) {
  const { value, disabled, onPick, onDefault } = props;
  return (
    <div className="win-menu-form">
      <div className="color-swatches">
        {props.swatches.map((s) => (
          <button
            key={s.color}
            className={`color-swatch${s.color.toLowerCase() === value.toLowerCase() ? " selected" : ""}`}
            style={{ background: s.color }}
            disabled={disabled}
            onClick={() => onPick(s.color)}
            title={s.label}
            aria-label={s.label}
          />
        ))}
      </div>
      <div className="color-actions">
        <label title="Any color">
          Custom <input type="color" value={value || "#30343a"} disabled={disabled} onChange={(e) => onPick(e.target.value)} />
        </label>
        <button disabled={disabled} onClick={onDefault}>Default</button>
      </div>
    </div>
  );
}

/** A button's color, with the colors MCS's own buttons have to pick from; null = the default
 *  (`defaultColor`, else the usual button color). */
export function ButtonColorField(props: { value: string | null | undefined; defaultColor?: string; disabled?: boolean; onChange: (c: string | null) => void }) {
  return (
    <div className="color-field" role="group" aria-label="Button color">
      <span>Button color{props.value ? "" : <span className="muted"> (default)</span>}</span>
      <ColorPicker
        swatches={BUTTON_COLORS}
        value={props.value ?? props.defaultColor ?? ""}
        disabled={props.disabled}
        onPick={props.onChange}
        onDefault={() => props.onChange(null)}
      />
    </div>
  );
}
