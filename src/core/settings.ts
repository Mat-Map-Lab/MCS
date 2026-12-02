// Persistent user settings (localStorage), shared live between components.
import { useCallback, useSyncExternalStore } from "react";

const PREFIX = "mcs.";
const listeners = new Map<string, Set<() => void>>();
const cache = new Map<string, unknown>();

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
  try {
    localStorage.setItem(PREFIX + key, JSON.stringify(value));
  } catch {
    /* storage full / unavailable: keep in memory */
  }
  listeners.get(key)?.forEach((l) => l());
}

/** Every saved setting key (without the prefix). */
function savedKeys(): string[] {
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
