// Pick a color: ready-made swatches, any color (the system's picker) or back to the default.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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
        <label title={t`Any color`}>
          <Trans context="color">Custom</Trans> <input type="color" value={value || "#30343a"} disabled={disabled} onChange={(e) => onPick(e.target.value)} />
        </label>
        <button disabled={disabled} onClick={onDefault}>
          <Trans context="color">Default</Trans>
        </button>
      </div>
    </div>
  );
}

/** A button's color, with the colors MCS's own buttons have to pick from; null = the default
 *  (`defaultColor`, else the usual button color). */
export function ButtonColorField(props: { value: string | null | undefined; defaultColor?: string; disabled?: boolean; onChange: (c: string | null) => void }) {
  return (
    <div className="color-field" role="group" aria-label={t`Button color`}>
      <span>
        <Trans>Button color</Trans>
        {props.value ? (
          ""
        ) : (
          <span className="muted">
            {" "}
            <Trans context="color">(default)</Trans>
          </span>
        )}
      </span>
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
