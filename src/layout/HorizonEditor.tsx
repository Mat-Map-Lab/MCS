// LAYOUT > AHRS / HUD > Horizon: the artificial horizon's colors, or an image to use as its
// background (sky above its middle, ground below). Changes show live on every HUD.
import { useRef, useState } from "react";
import { useSetting } from "../core/settings";
import {
  DEFAULT_HORIZON,
  HORIZON_KEY,
  type HorizonStyle,
  getHorizonStyle,
  imageFileToDataUrl,
  resetHorizonColors,
  setHorizonStyle,
} from "../panels/hud/horizonStyle";
import "./layout.css";

const COLORS: { key: keyof HorizonStyle; label: string }[] = [
  { key: "skyTop", label: "Sky (top)" },
  { key: "skyBottom", label: "Sky (horizon)" },
  { key: "groundTop", label: "Ground (horizon)" },
  { key: "groundBottom", label: "Ground (bottom)" },
];

export function HorizonEditor() {
  useSetting(HORIZON_KEY, {}); // re-render on change
  const s = getHorizonStyle();
  const fileRef = useRef<HTMLInputElement>(null);
  const [error, setError] = useState<string | null>(null);
  const changed = COLORS.some((c) => s[c.key] !== DEFAULT_HORIZON[c.key]) || s.horizonLine !== DEFAULT_HORIZON.horizonLine || !s.showHorizonLine;

  const onFile = async (file: File | undefined) => {
    setError(null);
    if (!file) return;
    try {
      const data = await imageFileToDataUrl(file);
      setHorizonStyle({ image: data });
      // Settings live in the browser's storage, which refuses values that are too big: check
      // it really saved, so the image doesn't silently disappear at the next start.
      const saved = JSON.parse(localStorage.getItem(`mcs.${HORIZON_KEY}`) ?? "{}") as Partial<HorizonStyle>;
      if (saved.image !== data) setError("The image is shown, but it's too large to keep after a restart. Try a smaller or JPG image.");
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    }
  };

  return (
    <details className="horizon-section" open>
      <summary>Horizon (AHI)</summary>
      <div className="horizon-body">
        {COLORS.map((c) => (
          <label key={c.key} className="color-row">
            <input type="color" value={s[c.key] as string} onChange={(e) => setHorizonStyle({ [c.key]: e.target.value })} />
            {c.label}
          </label>
        ))}
        <label className="color-row">
          <input type="color" value={s.horizonLine} disabled={!s.showHorizonLine} onChange={(e) => setHorizonStyle({ horizonLine: e.target.value })} />
          <input type="checkbox" checked={s.showHorizonLine} onChange={(e) => setHorizonStyle({ showHorizonLine: e.target.checked })} />
          Horizon line
        </label>
        <button onClick={() => resetHorizonColors()} disabled={!changed} title="Back to the default colors">Default colors</button>

        <div className="detail-title">Background image</div>
        <div className="muted small">
          A .png or .jpg used instead of the colors: its middle is the horizon (sky above, ground below). It rolls and
          pitches with the vehicle; the pitch ladder and all HUD elements are drawn on top.
        </div>
        {s.image && <img className="horizon-thumb" src={s.image} alt="Horizon background" />}
        <div className="detail-actions">
          <button onClick={() => fileRef.current?.click()}>{s.image ? "Change image…" : "Upload image…"}</button>
          {s.image && <button onClick={() => setHorizonStyle({ image: null })}>Remove image</button>}
        </div>
        <input
          ref={fileRef}
          type="file"
          accept="image/png,image/jpeg"
          style={{ display: "none" }}
          onChange={(e) => {
            onFile(e.target.files?.[0]);
            e.target.value = ""; // choosing the same file again still triggers a change
          }}
        />
        {error && <div className="bad-text small">{error}</div>}
      </div>
    </details>
  );
}
