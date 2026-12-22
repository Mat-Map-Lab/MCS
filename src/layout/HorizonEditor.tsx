// LAYOUT > AHRS / HUD > Horizon: the artificial horizon's colors, or an image to use as its
// background (sky above its middle, ground below). Changes show live on every HUD.
import { useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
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

// Labels are getters: read when shown, in the language of the moment.
const COLORS: { key: keyof HorizonStyle; label: string }[] = [
  {
    key: "skyTop",
    get label() {
      return t`Sky (top)`;
    },
  },
  {
    key: "skyBottom",
    get label() {
      return t`Sky (horizon)`;
    },
  },
  {
    key: "groundTop",
    get label() {
      return t`Ground (horizon)`;
    },
  },
  {
    key: "groundBottom",
    get label() {
      return t`Ground (bottom)`;
    },
  },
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
      if (saved.image !== data) setError(t`The image is shown, but it's too large to keep after a restart. Try a smaller or JPG image.`);
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    }
  };

  return (
    <details className="horizon-section" open>
      <summary>
        <Trans>Horizon (AHI)</Trans>
      </summary>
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
          <Trans>Horizon line</Trans>
        </label>
        <button onClick={() => resetHorizonColors()} disabled={!changed} title={t`Back to the default colors`}>
          <Trans>Default colors</Trans>
        </button>

        <div className="detail-title">
          <Trans>Background image</Trans>
        </div>
        <div className="muted small">
          <Trans>
            A .png or .jpg used instead of the colors: its middle is the horizon (sky above, ground below). It rolls and pitches with the vehicle; the pitch
            ladder and all HUD elements are drawn on top.
          </Trans>
        </div>
        {s.image && <img className="horizon-thumb" src={s.image} alt={t`Horizon background`} />}
        <div className="detail-actions">
          <button onClick={() => fileRef.current?.click()}>{s.image ? t`Change image…` : t`Upload image…`}</button>
          {s.image && (
            <button onClick={() => setHorizonStyle({ image: null })}>
              <Trans>Remove image</Trans>
            </button>
          )}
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
