// "Fly To Here" / "Fly To Here Alt" on the DATA map's right-click menu (Mission Planner's
// entries of the same names): the selected vehicle is switched to Guided and flies to where
// the map was right-clicked, then holds there (Plane circles it). "Fly To Here" keeps the
// current altitude (relative to home); "Fly To Here Alt" asks for an altitude and its frame,
// the frame starting as the Waypoints tab's ("plan.defaultFrame").
import { useEffect, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { createPortal } from "react-dom";
import { api } from "../../core/api";
import { getSetting } from "../../core/settings";
import { useThrottledStore } from "../../core/store";
import { logMessage, vehicleStore } from "../../core/telemetry";
import type { VehicleState } from "../../core/types";
import { convert, decimalsFor, toSI, unit, useUnits } from "../../core/units";
import { formatPosition } from "../../core/coords";
import { ALT_FRAMES } from "../../mission/catalog";
import { ConfirmButton } from "../../shell/ConfirmButton";
import { MenuItem } from "../../shell/ContextMenu";
import { setGuidedTarget } from "./guidedTarget";

/** Where to fly: the point that was right-clicked. */
export interface FlyToPoint {
  lat: number;
  lon: number;
}

const frameLabel = (frame: number) => ALT_FRAMES.find((f) => f.id === frame)?.label ?? t`frame ${frame}`;
const where = (p: FlyToPoint) => formatPosition(p.lat, p.lon);

/** Why the selected vehicle can't be sent somewhere now; null = it can. */
export function flyToBlocked(v: VehicleState | null): string | null {
  if (!v) return t`No vehicle selected`;
  if (!v.connected) return t`The vehicle isn't connected`;
  if (v.firmware === "Px4" || v.firmware === "Unknown") return t`Fly To Here works with ArduPilot vehicles only for now`;
  return null;
}

/** Send the vehicle there (Guided), logging what happened in Messages. */
export async function flyTo(v: VehicleState, p: FlyToPoint, alt: number, frame: number) {
  // Display units; no "-0" for a vehicle a hair below its home altitude.
  const altText = `${convert("alt", alt)
    .toFixed(decimalsFor("alt", 0))
    .replace(/^-(?=0(\.0*)?$)/, "")} ${unit("alt").label}`;
  const position = where(p);
  const altFrame = frameLabel(frame);
  const what = t`Fly to ${position} at ${altText} (${altFrame})`;
  let mode: number;
  try {
    mode = await api.flyTo(v.sysid, p.lat, p.lon, alt, frame);
  } catch (e) {
    const error = String(e);
    logMessage(t`${what} failed: ${error}`, 3);
    return;
  }
  logMessage(t`Sent: ${what}, Guided`);
  setGuidedTarget({ sysid: v.sysid, lat: p.lat, lon: p.lon, alt, frame, mode }); // the map's green pin
}

/** The two menu entries. `onAskAlt` opens the altitude window; `done` closes the menu. */
export function FlyToMenuItems(props: { point: FlyToPoint; onAskAlt: () => void; done: () => void }) {
  const v = useThrottledStore(vehicleStore, 250);
  const blocked = flyToBlocked(v);
  return (
    <>
      <hr />
      <ConfirmButton
        role="menuitem"
        label={t`Fly To Here`}
        confirmLabel={t`Fly here? Click again`}
        confirmId="flyToHere"
        armed={!!v?.armed}
        disabled={!!blocked}
        title={blocked ?? t`Switch to Guided and fly here at the current altitude, then hold here`}
        onConfirm={() => {
          if (v) void flyTo(v, props.point, v.altRel, 3);
          props.done();
        }}
      />
      <MenuItem
        disabled={!!blocked}
        title={blocked ?? t`Switch to Guided and fly here at an altitude you choose, then hold here`}
        onClick={() => {
          props.onAskAlt();
          props.done();
        }}
      >
        <Trans>Fly To Here Alt…</Trans>
      </MenuItem>
    </>
  );
}

/** The vehicle's current altitude in `frame` (SI), when MCS knows it. */
function currentAlt(v: VehicleState | null, frame: number): number | null {
  if (!v) return null;
  if (frame === 3) return v.altRel;
  if (frame === 0) return v.altMsl;
  return null; // above terrain: the vehicle's terrain height isn't known here
}

/**
 * "Fly To Here Alt": a window asking for the altitude and its frame. The frame starts as the
 * Waypoints tab's; the altitude starts as the vehicle's current one in that frame (selected, so
 * typing replaces it). Enter flies, Esc cancels.
 */
export function FlyToAltDialog(props: { point: FlyToPoint; doc: Document; onClose: () => void }) {
  const v = useThrottledStore(vehicleStore, 250);
  const units = useUnits();
  const [frame, setFrame] = useState(() => {
    const f = getSetting<number>("plan.defaultFrame", 3);
    return ALT_FRAMES.some((x) => x.id === f) ? f : 3;
  });
  const shownFor = (f: number) => {
    const a = currentAlt(vehicleStore.get(), f);
    return a === null ? "" : convert("alt", a, units).toFixed(0);
  };
  const [text, setText] = useState(() => shownFor(frame));
  /** The user typed: changing the frame no longer refills the box. */
  const typed = useRef(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  const n = Number(text.trim().replace(",", "."));
  const valid = text.trim() !== "" && Number.isFinite(n);
  const blocked = flyToBlocked(v);
  const u = unit("alt", units).label;
  const fly = () => {
    if (!valid || blocked || !v) return;
    void flyTo(v, props.point, toSI("alt", n, units), frame);
    props.onClose();
  };
  const now = currentAlt(v, frame);
  const nowText = now === null ? null : convert("alt", now, units).toFixed(0);
  const altFrame = frameLabel(frame);

  return createPortal(
    <div className="modal-backdrop" onMouseDown={props.onClose}>
      <div
        className="modal fly-to-modal"
        role="dialog"
        aria-label={t`Fly To Here Alt`}
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onClose();
        }}
      >
        <div className="modal-head">
          <Trans>Fly To Here</Trans>
        </div>
        <div className="fly-to-body">
          <div className="muted">{where(props.point)}</div>
          <label className="fly-to-row">
            <span>
              <Trans>Altitude</Trans>
            </span>
            <input
              ref={input}
              className="num"
              inputMode="decimal"
              aria-label={t`Altitude`}
              value={text}
              onChange={(e) => {
                typed.current = true;
                setText(e.target.value);
              }}
              onKeyDown={(e) => {
                // Through the Fly button, so its confirmation style (LAYOUT > Confirmations) applies.
                if (e.key === "Enter") e.currentTarget.closest(".modal")?.querySelector<HTMLButtonElement>(".fly-to-go")?.click();
              }}
            />
            <span className="muted">{u}</span>
            <select
              aria-label={t`Altitude frame`}
              value={frame}
              onChange={(e) => {
                const f = Number(e.target.value);
                setFrame(f);
                if (!typed.current) setText(shownFor(f));
              }}
              title={t`Starts as the Waypoints tab's altitude frame`}
            >
              {ALT_FRAMES.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.label}
                </option>
              ))}
            </select>
          </label>
          <div className="muted fly-to-note">
            {nowText !== null ? `${t`Now: ${nowText} ${u} (${altFrame}).`} ` : ""}
            <Trans>The vehicle switches to Guided, flies here and holds here.</Trans>
          </div>
          {blocked && <div className="warn-text">{blocked}</div>}
        </div>
        <div className="modal-actions">
          <span className="grow" />
          <ConfirmButton
            label={t({ message: "Fly", context: "button: fly to the point" })}
            confirmId="flyToHereAlt"
            armed={!!v?.armed}
            className="primary fly-to-go"
            disabled={!valid || !!blocked}
            title={valid ? undefined : t`Type an altitude`}
            onConfirm={fly}
          />
          <button onClick={props.onClose}>
            <Trans>Cancel</Trans>
          </button>
        </div>
      </div>
    </div>,
    props.doc.body,
  );
}
