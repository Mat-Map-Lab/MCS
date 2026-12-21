// Minimal observable store + React hooks. No framework lock-in: the HUD and map subscribe
// directly (outside React) so 30 Hz telemetry never forces React re-renders it doesn't need.
import { useEffect, useState, useSyncExternalStore } from "react";

export interface Store<T> {
  get(): T;
  set(value: T): void;
  update(fn: (prev: T) => T): void;
  subscribe(fn: () => void): () => void;
}

export function createStore<T>(initial: T): Store<T> {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set(v) {
      value = v;
      listeners.forEach((l) => l());
    },
    update(fn) {
      this.set(fn(value));
    },
    subscribe(fn) {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
  };
}

/** Re-render on every change. */
export function useStore<T>(store: Store<T>): T {
  return useSyncExternalStore(store.subscribe, store.get);
}

/** Re-render only when what `select` takes from the store changes (a plain value, compared with
 *  Object.is): for the one slow fact of a store that changes with every telemetry message. */
export function useStoreValue<T, V extends string | number | boolean | null | undefined>(store: Store<T>, select: (value: T) => V): V {
  return useSyncExternalStore(store.subscribe, () => select(store.get()));
}

/** Re-render at most every `ms` (for text readouts that don't need 30 Hz); the latest value at once
 *  when `ms` changes. */
export function useThrottledStore<T>(store: Store<T>, ms: number): T {
  const [value, setValue] = useState(store.get());
  useEffect(() => {
    let timer: number | undefined;
    let pending = false;
    const unsub = store.subscribe(() => {
      if (timer !== undefined) {
        pending = true;
        return;
      }
      setValue(store.get());
      timer = window.setTimeout(function tick() {
        if (pending) {
          pending = false;
          setValue(store.get());
          timer = window.setTimeout(tick, ms);
        } else {
          timer = undefined;
        }
      }, ms);
    });
    setValue(store.get());
    return () => {
      unsub();
      if (timer !== undefined) clearTimeout(timer);
    };
  }, [store, ms]);
  return value;
}
