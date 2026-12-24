// A button for risky actions that asks for confirmation in the user's chosen style
// (LAYOUT > Confirmations, shell/confirmStyles.ts; `confirmId` picks the button's entry):
//   double: the first click turns it red and asks; a second click within 3 s runs it
//   hold:   the first click turns it red and asks to hold; pressing and holding for the set time
//           runs it (the button fills up; letting go early cancels). A double click or a
//           bouncing mouse button can't trigger it.
//   dialog: a window with Confirm / Cancel (plain DOM, so it works in pop-out windows)
//   none:   runs on the first click
// No blocking dialogs in any style.
//
// "Allow while armed" (the style's `allowArmed`, on by default): when off, the button works only
// while the vehicle is disarmed. While armed it is grayed out and does nothing, even when the
// vehicle arms between the first click and the confirmation. "The vehicle" is `armed` when given
// (the button acts on one vehicle), else any vehicle on the link.
//
// "Ask only while armed" (the style's `onlyArmed`, e.g. DISCONNECT): while that vehicle is
// disarmed the button runs on the first click.
//
// The button keeps its size while it asks (the labels share one grid cell, the hidden ones
// invisible), so it never grows, wraps to the next row and moves away from the cursor before
// the second click / the hold (user requirement).
import { type CSSProperties, type ReactNode, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { t } from "@lingui/core/macro";
import { logMessage, snapshotStore } from "../core/telemetry";
import { type ConfirmStyle, allowsArmed, useConfirmStyle } from "./confirmStyles";

const disarmedOnlyText = () => t`Works only while the vehicle is disarmed (SETTINGS › Confirmations)`;
const plainText = (n: ReactNode) => (typeof n === "string" || typeof n === "number" ? String(n) : "");

/** How long the button waits for the second click / the hold after the first click. */
const ASK_MS = 3000;
const ASK_HOLD_MS = 5000;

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
  /** Which entry of LAYOUT > Confirmations sets the style (default: click twice). */
  confirmId?: string;
  /** Force a style (the "Try it" buttons on LAYOUT, the user's own buttons / switches). */
  styleOverride?: ConfirmStyle;
  /** Whether the vehicle this button acts on is armed (for "Allow while armed" and
   *  "Ask only while armed"); not given:
   *  any vehicle on the link. */
  armed?: boolean;
  /** "menuitem" in a right-click menu (shell/ContextMenu.tsx). */
  role?: "menuitem";
}) {
  const saved = useConfirmStyle(props.confirmId);
  const style = props.styleOverride ?? saved;
  const disarmedOnly = !allowsArmed(style);
  const anyArmed = useSyncExternalStore(
    snapshotStore.subscribe,
    () => (disarmedOnly || !!style.onlyArmed) && props.armed === undefined && snapshotStore.get().vehicles.some((v) => v.armed),
  );
  const armed = props.armed ?? anyArmed;
  const off = disarmedOnly && armed;
  const mode = (props.needsConfirm ?? true) && (armed || !style.onlyArmed) ? style.mode : "none";
  /** Checked again when it is about to run (the vehicle may have armed since the first click). */
  const offNow = useRef(off);
  offNow.current = off;
  const [asking, setAsking] = useState(false);
  const [holding, setHolding] = useState(false);
  const askTimer = useRef<number>(undefined);
  const holdTimer = useRef<number>(undefined);
  /** The hold just finished: ignore the click that ends that press. */
  const justFired = useRef(false);
  /** Closes the open confirm window, unanswered. */
  const closeWindow = useRef<() => void>(undefined);
  useEffect(
    () => () => {
      closeWindow.current?.();
      clearTimeout(askTimer.current);
      clearTimeout(holdTimer.current);
    },
    [],
  );
  // Not allowed any more, or nothing to ask any more, while it was asking: stop asking.
  useEffect(() => {
    if (off || props.disabled || mode === "none") reset();
  }, [off, props.disabled, mode]); // eslint-disable-line react-hooks/exhaustive-deps

  const labelText = typeof props.label === "string" ? props.label : null;
  const confirmText = props.confirmLabel ?? (labelText !== null ? t`Confirm ${labelText}?` : t`Confirm?`);
  const holdSecs = Math.round((style.holdMs / 1000) * 10) / 10;
  // Short, so it fits the button (the fill shows the rest).
  const holdText = t`Hold ${holdSecs} s`;
  const prompt = mode === "hold" ? holdText : confirmText;
  // Room is reserved only while a confirmation can be asked in the button itself.
  const stacked = (mode === "double" || mode === "hold") && (props.keepSize ?? true);

  const reset = () => {
    closeWindow.current?.();
    clearTimeout(askTimer.current);
    clearTimeout(holdTimer.current);
    setAsking(false);
    setHolding(false);
  };
  /** Run it, if it may run now. */
  const run = () => {
    if (!offNow.current) return props.onConfirm();
    const name = plainText(props.label) || plainText(props.confirmLabel) || t`Button`;
    logMessage(t`${name}: not done, it works only while the vehicle is disarmed (SETTINGS › Confirmations)`, 4);
  };
  const fire = () => {
    reset();
    run();
  };
  const ask = (ms: number) => {
    setAsking(true);
    clearTimeout(askTimer.current);
    askTimer.current = window.setTimeout(reset, ms);
  };

  const onClick = (e: React.MouseEvent<HTMLButtonElement>) => {
    if (justFired.current) {
      justFired.current = false;
      return;
    }
    if (offNow.current) return;
    if (mode === "none") return fire();
    if (mode === "dialog") {
      closeWindow.current = askInWindow(e.currentTarget.ownerDocument, confirmText, props.label, run);
      return;
    }
    if (mode === "double") {
      if (asking) fire();
      else ask(ASK_MS);
      return;
    }
    // hold: the first click asks; holding is done with the pointer (below).
    if (!asking) ask(ASK_HOLD_MS);
  };

  const startHold = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (mode !== "hold" || !asking || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    clearTimeout(askTimer.current); // no timeout while holding
    setHolding(true);
    holdTimer.current = window.setTimeout(() => {
      justFired.current = true;
      fire();
    }, style.holdMs);
  };
  const stopHold = () => {
    if (!holding) return;
    clearTimeout(holdTimer.current);
    setHolding(false);
    ask(ASK_HOLD_MS); // still asking: hold again, or let it time out
  };

  return (
    <button
      type="button" // in a form it isn't the submit button
      role={props.role}
      disabled={props.disabled || off}
      title={off ? disarmedOnlyText() : mode === "hold" && asking ? t`Press and hold for ${holdSecs} s (letting go cancels)` : props.title}
      style={props.style}
      className={`${props.className ?? ""} ${asking ? "confirm" : ""} ${mode === "hold" ? "confirm-holdable" : ""}`}
      onClick={onClick}
      onPointerDown={startHold}
      onPointerUp={stopHold}
      onPointerCancel={stopHold}
      onLostPointerCapture={stopHold}
    >
      {mode === "hold" && (
        <span
          className="confirm-hold-fill"
          style={{
            transform: `scaleX(${holding ? 1 : 0})`,
            transition: holding ? `transform ${style.holdMs}ms linear` : "none",
          }}
        />
      )}
      {stacked ? (
        <span className="confirm-stack">
          <span className={asking ? "confirm-hidden" : ""}>{props.label}</span>
          <span className={asking ? "" : "confirm-hidden"} aria-hidden={!asking}>
            {prompt}
          </span>
        </span>
      ) : asking ? (
        prompt
      ) : (
        props.label
      )}
    </button>
  );
}

/** "Confirm window": a small modal in the button's own window (works in pop-outs). Confirm is
 *  enabled only after a moment, so a double click on the button can't also confirm. Returns what
 *  closes it without an answer. */
export function askInWindow(doc: Document, question: ReactNode, label: ReactNode, onConfirm: () => void): () => void {
  const text = plainText;
  const backdrop = doc.createElement("div");
  backdrop.className = "modal-backdrop";
  const box = doc.createElement("div");
  box.className = "modal confirm-dialog";
  box.setAttribute("role", "alertdialog");
  const h = doc.createElement("h3");
  const name = text(label);
  h.textContent = text(question) || (name ? t`${name}?` : t`Are you sure?`);
  const buttons = doc.createElement("div");
  buttons.className = "confirm-dialog-buttons";
  const ok = doc.createElement("button");
  ok.className = "danger";
  ok.textContent = t`Confirm`;
  ok.disabled = true;
  const cancel = doc.createElement("button");
  cancel.textContent = t`Cancel`;
  buttons.append(ok, cancel);
  box.append(h, buttons);
  backdrop.appendChild(box);
  const done = (v: boolean) => {
    if (!backdrop.isConnected) return; // answered or closed already
    doc.removeEventListener("keydown", onKey, true);
    backdrop.remove();
    if (v) onConfirm();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      done(false);
    }
  };
  doc.addEventListener("keydown", onKey, true);
  backdrop.addEventListener("mousedown", (e) => e.target === backdrop && done(false));
  ok.addEventListener("click", () => done(true));
  cancel.addEventListener("click", () => done(false));
  doc.body.appendChild(backdrop);
  cancel.focus(); // Enter / Space cancel by default
  setTimeout(() => (ok.disabled = false), 400);
  return () => done(false);
}
