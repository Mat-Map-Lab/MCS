// Speech for the whole UI: the spoken alerts (core/spokenAlerts.ts) and logic functions' "Speak"
// action. One voice and rate, chosen on SYSTEM > Settings > Spoken alerts. MCS keeps the queue
// itself and hands the browser one line at a time, so the alerts' lines can be taken back
// (`stopSpeaking("alert")`, when alerts are turned off or playback starts) without touching a
// logic function's. A burst of lines (a flood of STATUSTEXT) doesn't pile up: the same line again
// within a few seconds is skipped, and past MAX_QUEUED waiting lines new ones are dropped.
import { i18n } from "@lingui/core";
import { getSetting, setSetting, useSetting } from "./settings";

export const VOICE_KEY = "speech.voice.v1";

export interface VoiceSetting {
  /** SpeechSynthesisVoice.name; "" = the system's default voice. */
  voice: string;
  /** 0.5 – 2, 1 = normal. */
  rate: number;
}

export const VOICE_DEFAULT: VoiceSetting = { voice: "", rate: 1 };

/** A saved value made whole: a missing or broken field (an imported profile's `rate: null`) is the default. */
function voiceSetting(v: Partial<VoiceSetting> | null | undefined): VoiceSetting {
  const rate = v?.rate;
  return {
    voice: typeof v?.voice === "string" ? v.voice : VOICE_DEFAULT.voice,
    rate: typeof rate === "number" && Number.isFinite(rate) ? Math.min(2, Math.max(0.5, rate)) : VOICE_DEFAULT.rate,
  };
}

export const getVoiceSetting = () => voiceSetting(getSetting<Partial<VoiceSetting> | null>(VOICE_KEY, VOICE_DEFAULT));
export const setVoiceSetting = (v: VoiceSetting) => setSetting(VOICE_KEY, v);
export function useVoiceSetting(): [VoiceSetting, (v: VoiceSetting) => void] {
  const [v, set] = useSetting<Partial<VoiceSetting> | null>(VOICE_KEY, VOICE_DEFAULT);
  return [voiceSetting(v), set];
}

/** Who asked for a line: the spoken alerts, or anything else (logic functions, Test voice). */
export type SpeechSource = "alert" | "other";

interface Line {
  text: string;
  source: SpeechSource;
}

const MAX_QUEUED = 4;
const REPEAT_MS = 3000;
const lastSaid = new Map<string, number>();
const waiting: Line[] = [];
let current: { line: Line; done: () => void } | null = null;

export const canSpeak = () => typeof window !== "undefined" && "speechSynthesis" in window;

/** The voices Windows offers (empty until WebView2 has loaded them: `voiceschanged`). */
export function voices(): SpeechSynthesisVoice[] {
  return canSpeak() ? window.speechSynthesis.getVoices() : [];
}

/** The language tags a voice for UI locale `locale` may have (lowercase): zh-Hans is spoken by
 *  zh-CN / zh voices, Hebrew voices may still use the old code iw. */
function voiceLangs(locale: string): string[] {
  if (locale === "zh-Hans") return ["zh-cn", "zh-hans", "zh-sg", "zh"];
  if (locale === "he") return ["he", "iw"];
  if (locale === "pseudo") return ["en"];
  return [locale.toLowerCase()];
}

/** Whether `voice` speaks `locale` ("en" matches "en-US"). */
export function voiceSpeaks(voice: Pick<SpeechSynthesisVoice, "lang">, locale: string): boolean {
  const lang = (voice.lang ?? "").toLowerCase().replace(/_/g, "-");
  return voiceLangs(locale).some((l) => lang === l || lang.startsWith(`${l}-`));
}

/** The voice for the UI's language when the user hasn't chosen one: the system's default voice
 *  if it speaks it (undefined: leave the browser's choice), else the first voice that does. */
export function voiceForLocale(locale: string, list: SpeechSynthesisVoice[] = voices()): SpeechSynthesisVoice | undefined {
  if (list.some((x) => x.default && voiceSpeaks(x, locale))) return undefined;
  return list.find((x) => voiceSpeaks(x, locale));
}

/** Hand the browser the next waiting line, when it is saying none of ours. */
function next() {
  if (current || !canSpeak()) return;
  const line = waiting.shift();
  if (!line) return;
  const { voice, rate } = getVoiceSetting();
  const u = new SpeechSynthesisUtterance(line.text);
  // The user's voice, else one that speaks the UI's language (the lines are in it).
  const locale = i18n.locale || "en";
  const chosen = voice ? voices().find((x) => x.name === voice) : voiceForLocale(locale);
  if (chosen) u.voice = chosen;
  u.lang = chosen?.lang || (locale === "zh-Hans" ? "zh-CN" : locale === "pseudo" ? "en" : locale);

  u.rate = rate;
  // If the end never comes (a voice that fails silently), move on after more than the line can take.
  const watchdog = window.setTimeout(() => done(), 5000 + (line.text.length * 150) / rate);
  let ended = false;
  const done = () => {
    if (ended) return;
    ended = true;
    clearTimeout(watchdog);
    if (current?.line === line) current = null;
    next();
  };
  current = { line, done };
  u.onend = done;
  u.onerror = done;
  try {
    window.speechSynthesis.speak(u);
  } catch {
    done();
  }
}

/** Say `text` in the chosen voice; false when it was skipped (no speech, a repeat, too many waiting). */
export function speak(text: string, source: SpeechSource = "other", now = Date.now()): boolean {
  const t = text.trim();
  if (!t || !canSpeak()) return false;
  const last = lastSaid.get(t);
  if (last !== undefined && now - last < REPEAT_MS) return false;
  if (waiting.length >= MAX_QUEUED) return false;
  lastSaid.set(t, now);
  if (lastSaid.size > 100) for (const [k, at] of lastSaid) if (now - at >= REPEAT_MS) lastSaid.delete(k);
  waiting.push({ text: t, source });
  next();
  return true;
}

/** Take back `source`'s lines: the waiting ones, and the one being said. Others' lines go on. */
export function stopSpeaking(source: SpeechSource) {
  for (let i = waiting.length - 1; i >= 0; i--) if (waiting[i].source === source) waiting.splice(i, 1);
  if (current?.line.source === source && canSpeak()) {
    const { done } = current;
    // The browser is saying only this line (MCS hands it one at a time): cancel stops just that.
    window.speechSynthesis.cancel();
    done();
  }
}
