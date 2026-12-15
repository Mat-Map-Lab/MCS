// The HUD canvas, shared by the DATA screen's HUD panel and the LAYOUT editor. Redraws on
// animation frames only when something changed (telemetry, layout, size, or the clock's second),
// so it costs nothing while idle and never blocks other panels.
import { useEffect, useRef } from "react";
import { subscribeSetting } from "../../core/settings";
import { createStore } from "../../core/store";
import { messagesStore, vehicleStore } from "../../core/telemetry";
import { getUnits, subscribeUnits } from "../../core/units";
import { hudTextStore } from "../../logic/engine";
import { paramStore, singleParamStore } from "../../vehicle/paramStore";
import { AOA_ZONES_KEY, getAoaZones } from "./aoaZones";
import { armedBannerVisible } from "./armTimer";
import { drawHud } from "./drawHud";
import { HUD_LAYOUT_KEY, type HudLayout, type WidgetBox, WIDGET_BY_ID, getHudLayout, hudWidgets } from "./hudWidgets";
import { DEMO_VEHICLE } from "./hudDemo";
import { limitSpeeds, startSpeedParamReads } from "./speedParams";
import { ALT_SOURCE_KEY, SPEED_BANDS_KEY, SPEED_SOURCE_KEY, TARGETS_KEY, getAltTapeSource, getSpeedBands, getSpeedTapeSource, getTargetStyles } from "./tapeStyle";
import { USER_ITEMS_KEY, extraSourcesStore, startSourceWatch } from "./userItems";
import { HORIZON_KEY, type HorizonStyle, getHorizonStyle, horizonImage } from "./horizonStyle";

const MESSAGE_SHOW_MS = 8000;

/** Size of the real (DATA screen) HUD, so the LAYOUT editor can preview at exactly that size. */
export const dataHudSizeStore = createStore<{ w: number; h: number } | null>(null);

export interface HudCanvasProps {
  /** "demo" draws the sample vehicle (layout editor without a vehicle). */
  source?: "live" | "demo";
  /** Layout editor: show conditional widgets and hide the NO VEHICLE overlay. */
  editing?: boolean;
  /** Click on a clickable widget (EKF, VIBE, Not Ready to Arm). */
  onWidgetClick?: (id: string, box: WidgetBox) => void;
  /** After each draw: HUD size and where each widget landed. */
  onLayout?: (W: number, H: number, boxes: WidgetBox[]) => void;
  /** Bumped by the editor to force a redraw (e.g. preview source changed). */
  redrawKey?: unknown;
  /** Extra pixel density, for a preview that is drawn at the real HUD's size and then zoomed
   *  with CSS (keeps it sharp). */
  resolution?: number;
  /** Drawn over a scene (the 3D Flight Map's Cockpit camera): no sky or ground, see-through, and
   *  not the DATA screen's HUD (the LAYOUT editor keeps that one's size). */
  overlay?: boolean;
  /** The attitude the scene under the overlay is drawn at (degrees), read every frame, so the
   *  pitch ladder stays on its horizon; telemetry's otherwise. */
  attitude?: () => { roll: number; pitch: number } | null;
}

export function HudCanvas({ source = "live", editing = false, onWidgetClick, onLayout, redrawKey, resolution = 1, overlay = false, attitude }: HudCanvasProps) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const boxesRef = useRef<WidgetBox[]>([]);
  const markDirtyRef = useRef<() => void>(() => {});
  // Latest callbacks / resolution without re-running the drawing effect.
  const cb = useRef({ onWidgetClick, onLayout, resolution, attitude });
  cb.current = { onWidgetClick, onLayout, resolution, attitude };

  useEffect(() => {
    const wrap = wrapRef.current!;
    const canvas = canvasRef.current!;
    const ctx = canvas.getContext("2d")!;
    let dirty = true;
    let raf = 0;
    let size = { w: 0, h: 0 };
    let layout: HudLayout = getHudLayout();
    let widgets = hudWidgets();
    let horizon: HorizonStyle = getHorizonStyle();
    let lastSecond = -1;
    let lastArmedBanner = false;
    let dpr = 1;
    // The window this canvas is in right now: a panel popped out into its own OS window moves
    // there, and must use that window's frames (the main window's stop while it's minimized).
    const win = () => canvas.ownerDocument.defaultView ?? window;
    let rafWin = win();

    const resize = () => {
      dpr = (win().devicePixelRatio || 1) * cb.current.resolution;
      size = { w: wrap.clientWidth, h: wrap.clientHeight };
      canvas.width = Math.max(1, Math.round(size.w * dpr));
      canvas.height = Math.max(1, Math.round(size.h * dpr));
      canvas.style.width = `${size.w}px`;
      canvas.style.height = `${size.h}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const last = dataHudSizeStore.get();
      if (source === "live" && !editing && !overlay && size.w > 0 && size.h > 0 && (last?.w !== size.w || last?.h !== size.h)) {
        dataHudSizeStore.set(size);
      }
      paint();
    };

    const markDirty = () => (dirty = true);
    markDirtyRef.current = markDirty;
    startSpeedParamReads();
    startSourceWatch();
    const readLayout = () => {
      layout = getHudLayout();
      widgets = hudWidgets();
      dirty = true;
    };
    const unsubs = [
      vehicleStore.subscribe(markDirty),
      hudTextStore.subscribe(markDirty),
      messagesStore.subscribe(markDirty),
      subscribeUnits(markDirty),
      subscribeSetting(AOA_ZONES_KEY, markDirty),
      subscribeSetting(SPEED_BANDS_KEY, markDirty),
      subscribeSetting(TARGETS_KEY, markDirty),
      subscribeSetting(SPEED_SOURCE_KEY, markDirty),
      subscribeSetting(ALT_SOURCE_KEY, markDirty),
      paramStore.subscribe(markDirty),
      singleParamStore.subscribe(markDirty),
      subscribeSetting(HORIZON_KEY, () => {
        horizon = getHorizonStyle();
        dirty = true;
      }),
      subscribeSetting(HUD_LAYOUT_KEY, readLayout),
      subscribeSetting(USER_ITEMS_KEY, readLayout),
      extraSourcesStore.subscribe(readLayout),
    ];

    const frame = () => {
      rafWin = win();
      raf = rafWin.requestAnimationFrame(frame);
      // Size check every frame too: a ResizeObserver from the main window can't be relied on
      // once the panel lives in a pop-out window (also catches a move to a different-DPI monitor).
      if (wrap.clientWidth !== size.w || wrap.clientHeight !== size.h || (rafWin.devicePixelRatio || 1) * cb.current.resolution !== dpr) resize();
      const now = new Date();
      if (now.getSeconds() !== lastSecond) {
        lastSecond = now.getSeconds(); // clock widget; also expires old HUD messages
        dirty = true;
      }
      const armedBanner = source !== "demo" && armedBannerVisible(now.getTime());
      if (armedBanner !== lastArmedBanner) {
        lastArmedBanner = armedBanner; // "ARMED" goes away 5 s after arming, not at the next second tick
        dirty = true;
      }
      if (cb.current.attitude) dirty = true; // follows the scene's camera, which moves every frame
      if (dirty) paint();
    };
    // Draws now. Setting canvas.width clears the canvas, so resize() paints straight away: waiting
    // for the next frame shows one blank (black) frame on every resize step.
    function paint() {
      if (size.w === 0 || size.h === 0) return;
      dirty = false;
      const demo = source === "demo";
      const now = new Date();
      const armedBanner = !demo && armedBannerVisible(now.getTime());
      const live = demo ? DEMO_VEHICLE : vehicleStore.get();
      const att = live && cb.current.attitude?.();
      const v = live && att ? { ...live, roll: att.roll, pitch: att.pitch } : live;
      const latest = demo ? null : messagesStore.get().find((m) => m.source === "vehicle");
      const message = latest && Date.now() - latest.time < MESSAGE_SHOW_MS ? { text: latest.text, severity: latest.severity } : null;
      // The image decodes asynchronously; redraw once it is ready.
      const horizonImg = horizonImage(horizon.image, markDirty);
      boxesRef.current = drawHud(ctx, size.w, size.h, layout, { v, units: getUnits(), message, now, armedBanner, logicTexts: demo ? [] : hudTextStore.get(), aoaZones: getAoaZones(), speedBands: { style: getSpeedBands(), speeds: limitSpeeds(demo) }, targets: getTargetStyles(), speedSource: getSpeedTapeSource(), altSource: getAltTapeSource(), sample: demo, editing, horizon, horizonImage: horizonImg, overlay }, widgets);
      cb.current.onLayout?.(size.w, size.h, boxesRef.current);
    }
    const ro = new ResizeObserver(resize);
    ro.observe(wrap);
    resize();
    raf = rafWin.requestAnimationFrame(frame);

    return () => {
      rafWin.cancelAnimationFrame(raf);
      ro.disconnect();
      unsubs.forEach((u) => u());
    };
  }, [source, editing, overlay]);

  useEffect(() => {
    markDirtyRef.current();
  }, [redrawKey]);

  /** Topmost clickable widget under the pointer. */
  const hit = (e: React.MouseEvent): WidgetBox | undefined => {
    const r = canvasRef.current!.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    return [...boxesRef.current]
      .reverse()
      .find((b) => WIDGET_BY_ID.get(b.id)?.clickable && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h);
  };

  return (
    <div ref={wrapRef} className={overlay ? "hud-panel hud-overlay" : "hud-panel"}>
      <canvas
        ref={canvasRef}
        onClick={(e) => {
          const b = hit(e);
          if (b) cb.current.onWidgetClick?.(b.id, b);
        }}
        onMouseMove={(e) => {
          if (!onWidgetClick) return;
          e.currentTarget.style.cursor = hit(e) ? "pointer" : "";
        }}
      />
    </div>
  );
}
