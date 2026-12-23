// The UI's language (SETTINGS > General > Language), with Lingui (lingui.config.ts,
// .agents/skills/mcs-i18n/SKILL.md).
//
// The English text stays in the code as each message's default, so English needs no catalog; another
// language's catalogs (src/locales/<locale>/**/*.po, compiled by @lingui/vite-plugin; its index.ts
// makes them one chunk) load with import() before the first render (main.tsx) and when the language is changed. The whole UI is
// drawn again on a change (main.tsx keys the root on the locale), so text from `t` in plain
// functions changes too, in the main window and every pop-out.
//
// Hebrew is written right to left: the <html> of each window gets dir="rtl"; maps, the HUD, charts,
// numbers and code keep left to right (`.ltr` in styles.css).
import { i18n } from "@lingui/core";
import { compileMessage } from "@lingui/message-utils/compileMessage";
import { useSyncExternalStore } from "react";
import { getSetting, setSetting } from "./settings";

export type Locale = "en" | "es" | "he" | "zh-Hans" | "pt-BR" | "uk" | "ja" | "de" | "pseudo";

/** The languages offered, each named in itself (a user who can't read the current language still
 *  finds theirs). Keep in step with `locales` in lingui.config.ts. */
export const LANGUAGES: { id: Locale; name: string; english: string; rtl?: boolean; devOnly?: boolean }[] = [
  { id: "en", name: "English", english: "English" },
  { id: "es", name: "Español", english: "Spanish" },
  { id: "he", name: "עברית", english: "Hebrew", rtl: true },
  { id: "zh-Hans", name: "简体中文", english: "Chinese (Simplified)" },
  { id: "pt-BR", name: "Português (Brasil)", english: "Brazilian Portuguese" },
  { id: "uk", name: "Українська", english: "Ukrainian" },
  { id: "ja", name: "日本語", english: "Japanese" },
  { id: "de", name: "Deutsch", english: "German" },
  { id: "pseudo", name: "Pseudo (testing)", english: "Pseudo-locale", devOnly: true },
];

export const LANGUAGE_KEY = "ui.language.v1";
/** "system": the first of Windows' (the browser's) languages that MCS has, else English. */
export type LanguageSetting = Locale | "system";

export function offeredLanguages() {
  return LANGUAGES.filter((l) => !l.devOnly || import.meta.env.DEV);
}

const known = (id: unknown): id is Locale => offeredLanguages().some((l) => l.id === id);

/** The locale a setting stands for: "system" picks from navigator.languages (zh-CN, zh-SG and
 *  plain zh read as Simplified Chinese; iw is Hebrew's old code; any Portuguese is read as Brazilian). */
export function resolveLocale(setting: LanguageSetting, preferred: readonly string[] = navigator.languages ?? [navigator.language]): Locale {
  if (setting !== "system") return known(setting) ? setting : "en";
  for (const tag of preferred) {
    const lower = tag.toLowerCase();
    const lang = lower.split("-")[0];
    if (lang === "zh" && !/-(hant|tw|hk|mo)\b/.test(lower)) return "zh-Hans";
    if (lang === "iw" || lang === "he") return "he";
    if (lang === "pt") return "pt-BR";
    if (lang === "es" || lang === "uk" || lang === "ja" || lang === "de") return lang;
    if (lang === "en") return "en";
  }
  return "en";
}

export function getLanguageSetting(): LanguageSetting {
  const v = getSetting<LanguageSetting>(LANGUAGE_KEY, "en");
  return v === "system" || known(v) ? v : "en";
}

// Messages compiled once each: Lingui would compile a default (English) message on every call.
const compiled = new Map<string, ReturnType<typeof compileMessage>>();
i18n.setMessagesCompiler((message: string) => {
  let c = compiled.get(message);
  if (c === undefined) {
    c = compileMessage(message);
    compiled.set(message, c);
  }
  return c;
});
// English is ready before anything is drawn (tests, and a language whose catalog failed to load).
i18n.loadAndActivate({ locale: "en", messages: {} });
applyDirection(document, "en");

/** A language's catalogs as one. A message in several of them has one translation (check:i18n). */
const merged = (language: { catalogs: Record<string, Record<string, unknown>> }): Record<string, unknown> =>
  Object.assign({}, ...Object.values(language.catalogs));

async function loadCatalog(locale: Locale): Promise<Record<string, unknown>> {
  switch (locale) {
    case "en":
      return {};
    case "es":
      return merged(await import("../locales/es"));
    case "he":
      return merged(await import("../locales/he"));
    case "zh-Hans":
      return merged(await import("../locales/zh-Hans"));
    case "pt-BR":
      return merged(await import("../locales/pt-BR"));
    case "uk":
      return merged(await import("../locales/uk"));
    case "ja":
      return merged(await import("../locales/ja"));
    case "de":
      return merged(await import("../locales/de"));
    case "pseudo":
      // Dev only: the check keeps the 0.5 MB catalog out of the shipped build.
      if (!import.meta.env.DEV) return {};
      return merged(await import("../locales/pseudo"));
  }
}

/** Sets lang and dir on a window's <html> (the main window, and each pop-out as it opens). */
export function applyDirection(doc: Document, locale: Locale = i18n.locale as Locale) {
  const el = doc.documentElement;
  el.lang = locale === "pseudo" ? "en" : locale;
  el.dir = LANGUAGES.find((l) => l.id === locale)?.rtl ? "rtl" : "ltr";
}

const windows = new Set<Window>();
/** Keeps a pop-out window's lang / dir in step with the language while it is open. */
export function localizeWindow(win: Window): () => void {
  windows.add(win);
  applyDirection(win.document);
  return () => windows.delete(win);
}

/** Loads the locale's catalog and switches the UI to it; English if the catalog can't load. */
export async function activateLocale(locale: Locale): Promise<void> {
  let messages: Record<string, unknown> = {};
  try {
    messages = await loadCatalog(locale);
  } catch (e) {
    console.error(`language ${locale}: the catalog failed to load, showing English`, e);
    locale = "en";
  }
  i18n.loadAndActivate({ locale, messages: messages as never });
  applyDirection(document, locale);
  for (const w of windows) {
    if (w.closed) windows.delete(w);
    else applyDirection(w.document, locale);
  }
}

/** The saved language, before the first render (main.tsx). */
export function startLanguage(): Promise<void> {
  const locale = resolveLocale(getLanguageSetting());
  return locale === "en" ? Promise.resolve() : activateLocale(locale);
}

export async function setLanguage(setting: LanguageSetting): Promise<void> {
  setSetting(LANGUAGE_KEY, setting);
  await activateLocale(resolveLocale(setting));
}

const subscribe = (cb: () => void) => i18n.on("change", cb);
/** The active locale; re-renders on a change. */
export function useLocale(): Locale {
  return useSyncExternalStore(subscribe, () => i18n.locale as Locale);
}

export function isRtl(locale: string = i18n.locale): boolean {
  return !!LANGUAGES.find((l) => l.id === locale)?.rtl;
}
