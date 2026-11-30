// HUD panel: a canvas redrawn on animation frames only when telemetry changed, so it costs
// nothing while idle and never blocks other panels.
import { useEffect, useRef } from "react";
import { messagesStore, vehicleStore } from "../../core/telemetry";
import { getUnitSystem } from "../../core/units";
import { drawHud } from "./drawHud";

const MESSAGE_SHOW_MS = 8000;

export function HudPanel() {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const wrap = wrapRef.current!;
    const canvas = canvasRef.current!;
    const ctx = canvas.getContext("2d")!;
    let dirty = true;
    let raf = 0;
    let size = { w: 0, h: 0 };

    const resize = () => {
      const dpr = window.devicePixelRatio || 1;
      size = { w: wrap.clientWidth, h: wrap.clientHeight };
      canvas.width = Math.max(1, Math.round(size.w * dpr));
      canvas.height = Math.max(1, Math.round(size.h * dpr));
      canvas.style.width = `${size.w}px`;
      canvas.style.height = `${size.h}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      dirty = true;
    };
    const ro = new ResizeObserver(resize);
    ro.observe(wrap);
    resize();

    const markDirty = () => (dirty = true);
    const unsubs = [vehicleStore.subscribe(markDirty), messagesStore.subscribe(markDirty)];

    const frame = () => {
      raf = requestAnimationFrame(frame);
      if (!dirty || size.w === 0 || size.h === 0) return;
      dirty = false;
      const latest = messagesStore.get().find((m) => m.source === "vehicle");
      const message =
        latest && Date.now() - latest.time < MESSAGE_SHOW_MS
          ? { text: latest.text, severity: latest.severity }
          : null;
      drawHud(ctx, size.w, size.h, vehicleStore.get(), { units: getUnitSystem(), message });
    };
    raf = requestAnimationFrame(frame);
    // Telemetry arrives at least twice a second, which also expires old HUD messages.

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      unsubs.forEach((u) => u());
    };
  }, []);

  return (
    <div ref={wrapRef} className="hud-panel">
      <canvas ref={canvasRef} />
    </div>
  );
}
