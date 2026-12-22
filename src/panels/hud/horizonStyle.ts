// The HUD's artificial horizon look (LAYOUT > AHRS / HUD > Horizon): sky / ground colors, the
// horizon line, and an optional user image used as the horizon background. The image's vertical
// middle is the horizon; it rolls and pitches with the attitude and the pitch ladder, roll arc and
// every widget are drawn on top. Saved in settings (the image as a data URL, scaled down first).
import { t } from "@lingui/core/macro";
import { getSetting, setSetting } from "../../core/settings";

export interface HorizonStyle {
  skyTop: string;
  skyBottom: string;
  groundTop: string;
  groundBottom: string;
  horizonLine: string;
  showHorizonLine: boolean;
  /** Background image (data URL), or null for the colors. */
  image: string | null;
}

export const DEFAULT_HORIZON: HorizonStyle = {
  skyTop: "#0f4fa8",
  skyBottom: "#5aa0f0",
  groundTop: "#9a6a33",
  groundBottom: "#4a3014",
  horizonLine: "#ffffff",
  showHorizonLine: true,
  image: null,
};

export const HORIZON_KEY = "hud.horizon.v1";

export function getHorizonStyle(): HorizonStyle {
  return { ...DEFAULT_HORIZON, ...getSetting<Partial<HorizonStyle>>(HORIZON_KEY, {}) };
}

export function setHorizonStyle(patch: Partial<HorizonStyle>) {
  const cur = getSetting<Partial<HorizonStyle>>(HORIZON_KEY, {});
  setSetting(HORIZON_KEY, { ...cur, ...patch });
}

/** Back to the default colors (keeps the image unless `andImage`). */
export function resetHorizonColors(andImage = false) {
  const cur = getSetting<Partial<HorizonStyle>>(HORIZON_KEY, {});
  setSetting(HORIZON_KEY, andImage ? {} : { image: cur.image ?? null });
}

// ---------------------------------------------------------------------------------------------
// The decoded image, shared by every HUD canvas (DATA, pop-outs, the LAYOUT preview).
// ---------------------------------------------------------------------------------------------

let cache: { src: string; img: HTMLImageElement; ready: boolean } | null = null;
const waiting = new Set<() => void>();

/** The loaded image for `src`, or null while it loads (`onReady` is called once it has). */
export function horizonImage(src: string | null, onReady: () => void): HTMLImageElement | null {
  if (!src) return null;
  if (cache?.src === src) {
    if (!cache.ready) waiting.add(onReady);
    return cache.ready ? cache.img : null;
  }
  const img = new Image();
  const entry = { src, img, ready: false };
  cache = entry;
  waiting.add(onReady);
  img.onload = () => {
    entry.ready = true;
    waiting.forEach((f) => f());
    waiting.clear();
  };
  img.src = src;
  return null;
}

/** Largest side kept, so the image fits comfortably in the settings store. */
const MAX_SIDE = 2048;
/** Largest stored image (characters of data URL, ~2.2 MB of image). */
const MAX_DATA_URL = 3_000_000;

/** Read a .png / .jpg file into a data URL, scaled down to MAX_SIDE (PNG keeps transparency). */
export async function imageFileToDataUrl(file: File): Promise<string> {
  if (!/^image\/(png|jpeg)$/.test(file.type)) throw new Error(t`Please choose a .png or .jpg image`);
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    await new Promise<void>((resolve, reject) => {
      img.onload = () => resolve();
      img.onerror = () => reject(new Error(t`That file isn't a readable image`));
      img.src = url;
    });
    // Settings live in the browser's storage (a few MB in all): shrink until it fits comfortably.
    let scale = Math.min(1, MAX_SIDE / Math.max(img.naturalWidth, img.naturalHeight));
    for (;;) {
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
      canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
      canvas.getContext("2d")!.drawImage(img, 0, 0, canvas.width, canvas.height);
      const data = file.type === "image/png" ? canvas.toDataURL("image/png") : canvas.toDataURL("image/jpeg", 0.9);
      if (data.length <= MAX_DATA_URL || canvas.width <= 256) return data;
      scale *= 0.75;
    }
  } finally {
    URL.revokeObjectURL(url);
  }
}
