// Speech queue: one line at a time, repeats and floods skipped, and the spoken alerts' lines taken
// back (waiting and being said) without touching a logic function's.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

interface Utterance {
  text: string;
  onend: (() => void) | null;
  onerror: (() => void) | null;
}

let started: Utterance[];
let canceled: number;

beforeEach(() => {
  vi.resetModules();
  localStorage.clear();
  started = [];
  canceled = 0;
  vi.stubGlobal(
    "SpeechSynthesisUtterance",
    class {
      text: string;
      onend: (() => void) | null = null;
      onerror: (() => void) | null = null;
      rate = 1;
      constructor(t: string) {
        this.text = t;
      }
    },
  );
  // Like the browser: a line goes on until it ends; cancel ends it with an error.
  vi.stubGlobal("speechSynthesis", {
    getVoices: () => [],
    speak: (u: Utterance) => started.push(u),
    cancel: () => {
      canceled++;
      started.at(-1)?.onerror?.();
    },
  });
});
afterEach(() => vi.unstubAllGlobals());

const texts = () => started.map((u) => u.text);
const end = () => started.at(-1)?.onend?.();

describe("speech", () => {
  it("says one line at a time, skips a repeat within 3 s and lines past 4 waiting", async () => {
    const { speak } = await import("./speech");
    expect(speak("one", "other", 0)).toBe(true);
    expect(speak("one", "other", 1000)).toBe(false);
    for (const t of ["two", "three", "four", "five"]) expect(speak(t, "other", 1000)).toBe(true);
    expect(speak("six", "other", 1000)).toBe(false);
    expect(texts()).toEqual(["one"]);
    end();
    end();
    expect(texts()).toEqual(["one", "two", "three"]);
  });

  it("takes back the alerts' lines and goes on with the others", async () => {
    const { speak, stopSpeaking } = await import("./speech");
    speak("Mode Loiter", "alert", 0);
    speak("Battery low, 20 percent", "alert", 0);
    speak("Logic says hello", "other", 0);
    speak("Armed", "alert", 0);
    expect(texts()).toEqual(["Mode Loiter"]);
    stopSpeaking("alert");
    expect(canceled).toBe(1);
    expect(texts()).toEqual(["Mode Loiter", "Logic says hello"]);
    // A logic function's line being said isn't canceled.
    stopSpeaking("alert");
    expect(canceled).toBe(1);
    end();
    expect(texts()).toEqual(["Mode Loiter", "Logic says hello"]);
  });

  it("uses the default rate for a broken saved one, and keeps it in range", async () => {
    const { setSetting } = await import("./settings");
    const { VOICE_KEY, getVoiceSetting } = await import("./speech");
    setSetting(VOICE_KEY, { voice: null, rate: null });
    expect(getVoiceSetting()).toEqual({ voice: "", rate: 1 });
    setSetting(VOICE_KEY, { voice: "Zira", rate: 9 });
    expect(getVoiceSetting()).toEqual({ voice: "Zira", rate: 2 });
  });

  it("picks a voice that speaks the UI's language when none is chosen", async () => {
    const { voiceForLocale, voiceSpeaks } = await import("./speech");
    const v = (name: string, lang: string, isDefault = false) => ({ name, lang, default: isDefault }) as SpeechSynthesisVoice;
    const list = [v("David", "en-US", true), v("Huihui", "zh-CN"), v("Asaf", "iw-IL"), v("Helena", "es-ES"), v("Helia", "pt-PT"), v("Maria", "pt-BR")];
    expect(voiceForLocale("en", list)).toBeUndefined(); // the default voice speaks it: left to the browser
    expect(voiceForLocale("zh-Hans", list)?.name).toBe("Huihui");
    expect(voiceForLocale("he", list)?.name).toBe("Asaf");
    expect(voiceForLocale("es", list)?.name).toBe("Helena");
    expect(voiceForLocale("pt-BR", list)?.name).toBe("Maria");
    expect(voiceSpeaks(v("x", "en_GB"), "en")).toBe(true);
    expect(voiceSpeaks(v("x", "es-ES"), "en")).toBe(false);
  });
});
