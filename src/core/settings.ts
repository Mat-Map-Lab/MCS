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

export function setSetting<T>(key: string, value: T) {
  cache.set(key, value);
  try {
    localStorage.setItem(PREFIX + key, JSON.stringify(value));
  } catch {
    /* storage full / unavailable: keep in memory */
  }
  listeners.get(key)?.forEach((l) => l());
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
