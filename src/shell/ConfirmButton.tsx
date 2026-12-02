// Two-click confirm for risky actions: the first click turns the button red and asks to
// confirm; a second click within 3 s runs the action. No blocking dialogs.
//
// The button keeps its size while it asks (both labels share one grid cell, the hidden one
// invisible), so it never grows, wraps to the next row and moves away from the cursor before
// the second click (user requirement).
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";

export function ConfirmButton(props: {
  label: ReactNode;
  confirmLabel?: ReactNode;
  onConfirm: () => void;
  disabled?: boolean;
  className?: string;
  title?: string;
  style?: CSSProperties;
  /** When false, runs on the first click (e.g. confirmation only needed while armed). */
  needsConfirm?: boolean;
  /** Reserve room for the confirm label so the button never changes size (default). Turn off
   *  for small icon buttons (✕) at the end of a row, where growing moves nothing. */
  keepSize?: boolean;
}) {
  const [armed, setArmed] = useState(false);
  const timer = useRef<number>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const needs = props.needsConfirm ?? true;
  const confirmText = props.confirmLabel ?? (typeof props.label === "string" ? `Confirm ${props.label}?` : "Confirm?");
  // Only while a confirmation can be asked: no reserved room when it runs on the first click.
  const stacked = needs && (props.keepSize ?? true);
  return (
    <button
      disabled={props.disabled}
      title={props.title}
      style={props.style}
      className={`${props.className ?? ""} ${armed ? "confirm" : ""}`}
      onClick={() => {
        if (!needs || armed) {
          clearTimeout(timer.current);
          setArmed(false);
          props.onConfirm();
        } else {
          setArmed(true);
          timer.current = window.setTimeout(() => setArmed(false), 3000);
        }
      }}
    >
      {stacked ? (
        <span className="confirm-stack">
          <span className={armed ? "confirm-hidden" : ""}>{props.label}</span>
          <span className={armed ? "" : "confirm-hidden"} aria-hidden={!armed}>{confirmText}</span>
        </span>
      ) : armed ? (
        confirmText
      ) : (
        props.label
      )}
    </button>
  );
}
