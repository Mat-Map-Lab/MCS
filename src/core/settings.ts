// Persistent user settings (localStorage), shared live between components.
import { useCallback, useSyncExternalStore } from "react";

const PREFIX = "mcs.";
const listeners = new Map<string, Set<() => void>>();
const cache = new Map<string, unknown>();
/** Set by freezeSettings: no more writes to storage until the page reloads. */
let frozen = false;

export function getSetting<T>(key: string, fallback: T): T {
  if (cache.has(key)) return cache.get(key) as T;
  let value = fallback;
  try {
    const raw = localStorage.getItem(PREFIX + key);
    if (raw !== null) value = JSON.parse(raw) as T;
  } catch {
    /* corrupt value: use default */
  }
  cache.set(key, value);
  return value;
}

/** True when the setting has really been saved, not just read with a default (getSetting
 *  remembers the first default it was asked with, so it can't tell the two apart). */
export function isSettingSaved(key: string): boolean {
  try {
    return localStorage.getItem(PREFIX + key) !== null;
  } catch {
    return cache.has(key);
  }
}

export function setSetting<T>(key: string, value: T) {
  cache.set(key, value);
  if (frozen) return listeners.get(key)?.forEach((l) => l());
  try {
    localStorage.setItem(PREFIX + key, JSON.stringify(value));
  } catch {
    /* storage full / unavailable: keep in memory */
  }
  listeners.get(key)?.forEach((l) => l());
}

/** Every saved setting key (without the prefix). */
export function savedKeys(): string[] {
  const out: string[] = [];
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (k?.startsWith(PREFIX)) out.push(k.slice(PREFIX.length));
    }
  } catch {
    /* storage unavailable */
  }
  return out;
}

/** Copy every setting saved for one panel instance ("<key>@<from>") to another ("<key>@<to>"). */
export function copyInstanceSettings(from: string, to: string) {
  const suffix = `@${from}`;
  for (const k of savedKeys()) {
    if (k.endsWith(suffix)) setSetting(k.slice(0, -suffix.length) + `@${to}`, getSetting(k, null));
  }
}

/** Forget every setting saved for one panel instance, or under a key prefix. */
export function removeSettings(match: (key: string) => boolean) {
  for (const k of savedKeys()) {
    if (!match(k)) continue;
    cache.delete(k);
    try {
      localStorage.removeItem(PREFIX + k);
    } catch {
      /* ignore */
    }
  }
}

/** A saved setting's value, or undefined when it isn't saved (no default involved). */
export function savedValue(key: string): unknown {
  return isSettingSaved(key) ? getSetting<unknown>(key, null) : undefined;
}

/** From now until the page reloads, settings change only in memory. A UI profile being applied
 *  writes its settings with `writeSettings` and reloads; nothing may save over them meanwhile. */
export function freezeSettings() {
  frozen = true;
}

/** Write (or with undefined, remove) settings straight to storage, frozen or not. Throws when
 *  storage is full, after putting back what it had already changed. */
export function writeSettings(entries: [key: string, value: unknown][]) {
  const before: [string, string | null][] = [];
  try {
    for (const [k, v] of entries) {
      before.push([k, localStorage.getItem(PREFIX + k)]);
      if (v === undefined) localStorage.removeItem(PREFIX + k);
      else localStorage.setItem(PREFIX + k, JSON.stringify(v));
      cache.delete(k);
    }
  } catch (e) {
    for (const [k, old] of before.reverse()) {
      try {
        if (old === null) localStorage.removeItem(PREFIX + k);
        else localStorage.setItem(PREFIX + k, old);
      } catch {
        /* ignore */
      }
    }
    throw e;
  }
}

/** Call `fn` whenever the setting changes (for code outside React, e.g. canvas drawing). */
export function subscribeSetting(key: string, fn: () => void): () => void {
  if (!listeners.has(key)) listeners.set(key, new Set());
  listeners.get(key)!.add(fn);
  return () => listeners.get(key)!.delete(fn);
}

export function useSetting<T>(key: string, fallback: T): [T, (v: T) => void] {
  const subscribe = useCallback((fn: () => void) => subscribeSetting(key, fn), [key]);
  const value = useSyncExternalStore(subscribe, () => getSetting(key, fallback));
  const set = useCallback((v: T) => setSetting(key, v), [key]);
  return [value, set];
}
