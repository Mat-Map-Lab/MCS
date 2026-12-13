// Speech for the whole UI: the spoken alerts (core/spokenAlerts.ts) and logic functions' "Say"
// action. One voice and rate, chosen on SYSTEM > Settings > Spoken alerts. A burst of lines
// (a flood of STATUSTEXT) doesn't pile up: the same line again within a few seconds is skipped,
// and past MAX_QUEUED waiting lines new ones are dropped.
import { getSetting, setSetting, useSetting } from "./settings";

export const VOICE_KEY = "speech.voice.v1";

export interface VoiceSetting {
  /** SpeechSynthesisVoice.name; "" = the system's default voice. */
  voice: string;
  /** 0.5 – 2, 1 = normal. */
  rate: number;
}

export const VOICE_DEFAULT: VoiceSetting = { voice: "", rate: 1 };

export const getVoiceSetting = () => ({ ...VOICE_DEFAULT, ...getSetting<Partial<VoiceSetting>>(VOICE_KEY, VOICE_DEFAULT) });
export const setVoiceSetting = (v: VoiceSetting) => setSetting(VOICE_KEY, v);
export function useVoiceSetting(): [VoiceSetting, (v: VoiceSetting) => void] {
  const [v, set] = useSetting<Partial<VoiceSetting>>(VOICE_KEY, VOICE_DEFAULT);
  return [{ ...VOICE_DEFAULT, ...v }, set];
}

const MAX_QUEUED = 4;
const REPEAT_MS = 3000;
let queued = 0;
const lastSaid = new Map<string, number>();

export const canSpeak = () => typeof window !== "undefined" && "speechSynthesis" in window;

/** The voices Windows offers (empty until WebView2 has loaded them: `voiceschanged`). */
export function voices(): SpeechSynthesisVoice[] {
  return canSpeak() ? window.speechSynthesis.getVoices() : [];
}

/** Say `text` in the chosen voice; false when it was skipped (no speech, a repeat, too many waiting). */
export function speak(text: string, now = Date.now()): boolean {
  const t = text.trim();
  if (!t || !canSpeak()) return false;
  const last = lastSaid.get(t);
  if (last !== undefined && now - last < REPEAT_MS) return false;
  // Nothing speaking or waiting: an utterance whose end event never came isn't counted.
  if (!window.speechSynthesis.speaking && !window.speechSynthesis.pending) queued = 0;
  if (queued >= MAX_QUEUED) return false;
  lastSaid.set(t, now);
  if (lastSaid.size > 100) for (const [k, at] of lastSaid) if (now - at >= REPEAT_MS) lastSaid.delete(k);
  const { voice, rate } = getVoiceSetting();
  const u = new SpeechSynthesisUtterance(t);
  const chosen = voice ? voices().find((x) => x.name === voice) : undefined;
  if (chosen) u.voice = chosen;
  u.rate = Math.min(2, Math.max(0.5, rate || 1));
  queued++;
  let done = false;
  const finish = () => {
    if (done) return;
    done = true;
    queued = Math.max(0, queued - 1);
  };
  u.onend = finish;
  u.onerror = finish;
  try {
    window.speechSynthesis.speak(u);
  } catch {
    finish();
    return false;
  }
  return true;
}
