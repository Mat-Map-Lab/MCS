// The HUD canvas, shared by the DATA screen's HUD panel and the LAYOUT editor. Redraws on
// animation frames only when something changed (telemetry, layout, size, or the clock's second),
// so it costs nothing while idle and never blocks other panels.
import { useEffect, useRef, useState } from "react";
import { getSetting, subscribeSetting } from "../../core/settings";
import { createStore } from "../../core/store";
import { MOTION_SMOOTHING_KEY, motionSmoothing } from "../../core/motionSmoothing";
import { messagesStore, vehicleStore } from "../../core/telemetry";
import { getUnits, subscribeUnits } from "../../core/units";
import { hudTextStore } from "../../logic/engine";
import { paramStore, singleParamStore } from "../../vehicle/paramStore";
import { AOA_ZONES_KEY, getAoaZones } from "./aoaZones";
import { armedBannerVisible } from "./armTimer";
import { hudClockTime } from "./clockTime";
import { AttitudeSmoother, FlightPathSmoother } from "./hudSmooth";
import { TLOG_SMOOTH_DEFAULT, TLOG_SMOOTH_KEY, playbackRate, tlogStore } from "../../core/tlog";
import { drawHud } from "./drawHud";
import { HUD_LAYOUT_KEY, type HudLayout, type WidgetBox, WIDGET_BY_ID, getHudLayout, hudWidgets } from "./hudWidgets";
import { DEMO_VEHICLE } from "./hudDemo";
import { limitSpeeds, startSpeedParamReads } from "./speedParams";
import {
  ALT_SOURCE_KEY,
  SPEED_BANDS_KEY,
  SPEED_SOURCE_KEY,
  TARGETS_KEY,
  getAltTapeSource,
  getSpeedBands,
  getSpeedTapeSource,
  getTargetStyles,
} from "./tapeStyle";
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
  /** The first HUD panel: the LAYOUT editor previews at its size. */
  main?: boolean;
  /** Drawn over a scene (the 3D Flight Map's Cockpit camera, a video stream): no sky or ground,
   *  see-through. */
  overlay?: boolean;
  /** The attitude the scene under the overlay is drawn at (degrees), read every frame, so the
   *  pitch ladder stays on its horizon; telemetry's otherwise. */
  attitude?: () => { roll: number; pitch: number } | null;
  /** The view needs the vehicle's position (Synthetic Vision): "NO POSITION" while its position is lost (noPosition). */
  positionNeeded?: boolean;
  /** Overlay only, read every frame: true while there is no scene to draw over (Synthetic Vision
   *  without a position, a video without a picture), so the HUD draws its own sky and ground, a full attitude indicator. */
  noScene?: () => boolean;
}

export function HudCanvas({
  source = "live",
  editing = false,
  onWidgetClick,
  onLayout,
  redrawKey,
  resolution = 1,
  main = false,
  overlay = false,
  attitude,
  positionNeeded = false,
  noScene,
}: HudCanvasProps) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const boxesRef = useRef<WidgetBox[]>([]);
  const markDirtyRef = useRef<() => void>(() => {});
  /** Overlay only: the overlay lets the pointer through to the scene under it (dragging the
   *  view), so its clickable widgets get their own hit areas. */
  const [hotspots, setHotspots] = useState<WidgetBox[]>([]);
  // Latest callbacks / resolution without re-running the drawing effect.
  const cb = useRef({ onWidgetClick, onLayout, resolution, attitude, positionNeeded, noScene });
  cb.current = { onWidgetClick, onLayout, resolution, attitude, positionNeeded, noScene };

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
    let lastClockSecond = -1;
    const fpm = new FlightPathSmoother();
    const attSmooth = new AttitudeSmoother();
    let smoothedSysid: number | undefined;
    /** The marker or the attitude hasn't reached its latest value yet. */
    let settling = false;
    // The sample HUD (demo) keeps the time of day.
    const clockTime = (now: Date) => (source === "demo" ? now : hudClockTime(now));
    let lastArmedBanner = false;
    let hotspotKey = "";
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
      if (main && size.w > 0 && size.h > 0 && (last?.w !== size.w || last?.h !== size.h)) {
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
      subscribeSetting(TLOG_SMOOTH_KEY, markDirty),
      subscribeSetting(MOTION_SMOOTHING_KEY, markDirty),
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
        lastSecond = now.getSeconds(); // expires old HUD messages
        dirty = true;
      }
      // The clock widget: its own second (a log's moment while it plays, at any speed).
      const clockSecond = Math.floor(clockTime(now).getTime() / 1000);
      if (clockSecond !== lastClockSecond) {
        lastClockSecond = clockSecond;
        dirty = true;
      }
      const armedBanner = source !== "demo" && armedBannerVisible(now.getTime());
      if (armedBanner !== lastArmedBanner) {
        lastArmedBanner = armedBanner; // "ARMED" goes away 5 s after arming, not at the next second tick
        dirty = true;
      }
      if (cb.current.attitude) dirty = true; // follows the scene's camera, which moves every frame
      if (settling) dirty = true;
      if (dirty) paint();
    };
    // Draws now. Setting canvas.width clears the canvas, so resize() paints straight away: waiting
    // for the next frame shows one blank (black) frame on every resize step.
    function paint() {
      if (size.w === 0 || size.h === 0) return;
      dirty = false;
      settling = false;
      const demo = source === "demo";
      const now = new Date();
      const armedBanner = !demo && armedBannerVisible(now.getTime());
      const live = demo ? DEMO_VEHICLE : vehicleStore.get();
      // Smoothing (hudSmooth.ts): on a live link the marker, if Motion smoothing is on; while a log
      // plays, the marker and the attitude if "Smooth playback" is ticked. Another vehicle starts afresh.
      const playing = !demo && tlogStore.get().playback !== null;
      const smoothing = playing ? getSetting(TLOG_SMOOTH_KEY, TLOG_SMOOTH_DEFAULT) : motionSmoothing();
      if (live?.sysid !== smoothedSysid) {
        smoothedSysid = live?.sysid;
        fpm.reset();
        attSmooth.reset();
      }
      const t = performance.now();
      const rate = playbackRate();
      // No scene under the overlay now: a plain HUD, its own sky and ground at telemetry's attitude.
      const bare = overlay && !!cb.current.noScene?.();
      const scene = live && !bare && cb.current.attitude?.();
      let posed = live;
      if (live && scene) {
        posed = { ...live, roll: scene.roll, pitch: scene.pitch }; // the scene's own (smoothed) attitude
        attSmooth.reset();
      } else if (live && playing && smoothing) {
        posed = { ...live, ...attSmooth.update({ roll: live.roll, pitch: live.pitch, heading: live.heading }, t, rate) };
        if (attSmooth.settling) settling = true; // still gliding: draw the next frame too
      } else {
        attSmooth.reset();
      }
      let flightPath = live?.flightPath ?? null;
      if (live && posed && smoothing) {
        // The drift against the vehicle's heading, drawn against the heading shown.
        flightPath = fpm.update(live.flightPath, live.heading, t, rate, posed.heading);
        if (fpm.settling) settling = true;
      } else {
        fpm.reset();
      }
      const v = posed ? { ...posed, flightPath } : posed;
      const latest = demo ? null : messagesStore.get().find((m) => m.source === "vehicle");
      const message = latest && Date.now() - latest.time < MESSAGE_SHOW_MS ? { text: latest.text, severity: latest.severity } : null;
      // The image decodes asynchronously; redraw once it is ready.
      const horizonImg = horizonImage(horizon.image, markDirty);
      boxesRef.current = drawHud(
        ctx,
        size.w,
        size.h,
        layout,
        {
          v,
          units: getUnits(),
          message,
          now: clockTime(now),
          armedBanner,
          logicTexts: demo ? [] : hudTextStore.get(),
          aoaZones: getAoaZones(),
          speedBands: { style: getSpeedBands(), speeds: limitSpeeds(demo) },
          targets: getTargetStyles(),
          speedSource: getSpeedTapeSource(),
          altSource: getAltTapeSource(),
          sample: demo,
          editing,
          horizon,
          horizonImage: horizonImg,
          overlay: overlay && !bare,
          positionNeeded: cb.current.positionNeeded,
        },
        widgets,
      );
      cb.current.onLayout?.(size.w, size.h, boxesRef.current);
      if (overlay && cb.current.onWidgetClick) {
        const spots = boxesRef.current.filter((b) => WIDGET_BY_ID.get(b.id)?.clickable);
        const key = spots.map((b) => `${b.id}:${Math.round(b.x)},${Math.round(b.y)},${Math.round(b.w)},${Math.round(b.h)}`).join("|");
        if (key !== hotspotKey) {
          hotspotKey = key; // the overlay repaints every frame: re-render only when a spot moves
          setHotspots(spots);
        }
      }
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
  }, [source, editing, overlay, main]);

  useEffect(() => {
    markDirtyRef.current();
  }, [redrawKey]);

  /** Topmost clickable widget under the pointer. */
  const hit = (e: React.MouseEvent): WidgetBox | undefined => {
    const r = canvasRef.current!.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    return [...boxesRef.current].reverse().find((b) => WIDGET_BY_ID.get(b.id)?.clickable && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h);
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
      {overlay &&
        onWidgetClick &&
        hotspots.map((b) => (
          <div
            key={b.id}
            className="hud-hotspot"
            style={{ left: b.x, top: b.y, width: b.w, height: b.h }}
            onClick={() => cb.current.onWidgetClick?.(b.id, b)}
          />
        ))}
    </div>
  );
}
