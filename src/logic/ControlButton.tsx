// A user's button or switch (SYSTEM > Buttons & Switches) as pressed in the Logic Controls panel
// and on the Actions tab. It asks first, in the style chosen for it, only when what it is about
// to do sends something to the vehicle; then Rust runs its actions and the answer shows inside it
// for a few seconds ("✓ accepted", "✗ denied", "… sending"), over its label, so it never changes
// size. Every outcome is also in the Messages tab.
import type { ReactNode } from "react";
import { t } from "@lingui/core/macro";
import { useStore } from "../core/store";
import { buttonColor } from "../shell/buttonColor";
import { ConfirmButton } from "../shell/ConfirmButton";
import { type ControlResult, controlResultStore, pressButton, setSwitch, switchStore } from "./engine";
import { ACTION_BY_KIND, type LogicControl } from "./model";

/** The result in a few words, and every outcome for the tooltip. */
export function resultText(r: ControlResult): { short: string; ok: boolean; all: string } {
  if (r.busy) return { short: t`… sending`, ok: true, all: t`Waiting for the vehicle's answer` };
  const bad = r.outcomes.find((o) => !o.ok);
  const all = r.outcomes.map((o) => `${o.what}: ${o.detail}`).join("\n");
  if (bad) return { short: `✗ ${bad.detail}`, ok: false, all };
  return {
    short: `✓ ${r.outcomes.length === 1 ? r.outcomes[0].detail : t({ message: "done", context: "a logic button's actions all succeeded" })}`,
    ok: true,
    all,
  };
}

export function ControlButton(props: {
  control: LogicControl;
  className?: string;
  /** The label (the name, by default). */
  children?: ReactNode;
}) {
  const c = props.control;
  const switches = useStore(switchStore);
  const result = useStore(controlResultStore)[c.id];
  const on = !!switches[c.id];
  // What this press would run: a button's actions; a switch's "on" ones when it is off.
  const next = c.type === "button" || !on ? c.actions : c.offActions;
  const asks = c.confirm !== "none" && next.some((a) => ACTION_BY_KIND.get(a.kind)?.vehicle);
  const shown = result ? resultText(result) : null;
  const label = (
    <span className="ctl-face">
      {props.children ?? c.name ?? t`(unnamed)`}
      {shown && (
        <span className={`ctl-result ${shown.ok ? "ok" : "bad"}`}>
          <span>{shown.short}</span>
        </span>
      )}
    </span>
  );
  const name = c.name;
  const title = shown?.all || (c.type === "button" ? c.name : on ? t`${name}: ON, click to turn off` : t`${name}: OFF, click to turn on`);
  const color = buttonColor(c.color);
  return (
    <ConfirmButton
      className={`ctl-button ${c.type} ${on ? "on" : ""} ${props.className ?? ""} ${color.className}`}
      style={color.style}
      label={label}
      confirmLabel={c.type === "button" ? t`${name}?` : on ? t`Turn off?` : t`Turn on?`}
      title={title}
      needsConfirm={asks}
      disabled={!!result?.busy}
      styleOverride={{ mode: c.confirm, holdMs: c.holdMs, allowArmed: c.allowArmed }}
      onConfirm={() => void (c.type === "button" ? pressButton(c.id) : setSwitch(c.id, "toggle"))}
    />
  );
}
