// Two-click confirm for risky actions: the first click turns the button red and asks to
// confirm; a second click within 3 s runs the action. No blocking dialogs.
import { type ReactNode, useEffect, useRef, useState } from "react";

export function ConfirmButton(props: {
  label: ReactNode;
  confirmLabel?: ReactNode;
  onConfirm: () => void;
  disabled?: boolean;
  className?: string;
  title?: string;
  /** When false, runs on the first click (e.g. confirmation only needed while armed). */
  needsConfirm?: boolean;
}) {
  const [armed, setArmed] = useState(false);
  const timer = useRef<number>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const needs = props.needsConfirm ?? true;
  return (
    <button
      disabled={props.disabled}
      title={props.title}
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
      {armed ? (props.confirmLabel ?? (typeof props.label === "string" ? `Confirm ${props.label}?` : "Confirm?")) : props.label}
    </button>
  );
}
