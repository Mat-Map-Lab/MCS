// SETTINGS > General > Map and terrain data > 3D terrain radius: how far around the vehicle the
// 3D views show terrain, the 3D Flight Map (every Map tab's 3D view) and Synthetic Vision each
// their own (panels/map3d/terrainRadius.ts). The only place it is edited; an open view follows a
// change at once. Shown in km, or miles / nautical miles with those distance units.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useRef, useState } from "react";
import { useUnits } from "../core/units";
import { TERRAIN_RADIUS, type TerrainView, formatRadius, radiusUnit, setTerrainRadius, useTerrainRadius } from "../panels/map3d/terrainRadius";
import "./system.css";

const VIEWS: { view: TerrainView; label: string; hint: string }[] = [
  {
    view: "map3d",
    get label() {
      return t`3D Flight Map`;
    },
    get hint() {
      return t`The 3D view of every Map tab (its 3D button)`;
    },
  },
  {
    view: "synthVision",
    get label() {
      return t`Synthetic Vision`;
    },
    get hint() {
      return t`The HUD's Synthetic Vision background`;
    },
  },
];

/** Slider steps, m: fine enough for a close look, few enough to drag across. */
const STEP_M = 1_000;

function RadiusRow({ view, label, hint }: (typeof VIEWS)[number]) {
  const units = useUnits();
  const u = radiusUnit(units);
  const radius = useTerrainRadius(view);
  const fallback = formatRadius(TERRAIN_RADIUS.default, units);
  const unit = u.label;
  const shown = String(Number((radius / u.m).toFixed(u.decimals)));
  /** What is being typed, until Enter or leaving the box. */
  const [draft, setDraft] = useState<string | null>(null);
  /** Escape blurs the box: the blur that follows isn't a commit. */
  const cancelled = useRef(false);
  const commit = () => {
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
    if (draft === null) return;
    const n = Number(draft.trim().replace(",", "."));
    if (draft.trim() !== shown && draft.trim() !== "" && Number.isFinite(n)) setTerrainRadius(view, Math.round((n * u.m) / 100) * 100);
    setDraft(null);
  };
  return (
    <div className="system-unit-row">
      <span className="system-unit-label">
        {label}
        <span className="muted small">{hint}</span>
      </span>
      <span className="system-caution">
        <input
          type="range"
          aria-label={t`${label} terrain radius`}
          min={TERRAIN_RADIUS.min}
          max={TERRAIN_RADIUS.max}
          step={STEP_M}
          value={radius}
          onChange={(e) => setTerrainRadius(view, Number(e.target.value))}
        />
        <input
          type="text"
          inputMode="decimal"
          className="num"
          aria-label={t`${label} terrain radius (${unit})`}
          style={{ width: 60 }}
          value={draft ?? shown}
          onFocus={() => setDraft(shown)}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              cancelled.current = true;
              setDraft(null);
              e.currentTarget.blur();
            }
          }}
        />
        <span className="muted">{u.label}</span>
        <button
          disabled={radius === TERRAIN_RADIUS.default}
          onClick={() => setTerrainRadius(view, TERRAIN_RADIUS.default)}
          title={t`Back to the default radius`}
        >
          <Trans>Default ({fallback})</Trans>
        </button>
      </span>
      <span />
    </div>
  );
}

export function TerrainRadiusSetting() {
  const units = useUnits();
  const min = formatRadius(TERRAIN_RADIUS.min, units);
  const max = formatRadius(TERRAIN_RADIUS.max, units);
  return (
    <>
      <h4 className="ctl-sub">
        <Trans>3D terrain radius</Trans>
      </h4>
      <p className="muted small">
        <Trans>
          How far around the vehicle (or home) the 3D views show terrain, from {min} to {max}; beyond it the ground is flat. A larger radius reads and, while
          Online, downloads more terrain, and takes longer to fill in.
        </Trans>
      </p>
      <div className="system-units">
        {VIEWS.map((v) => (
          <RadiusRow key={v.view} {...v} />
        ))}
      </div>
    </>
  );
}
