// `@tauri-apps/api/event` in the web planner: no Rust process sends events, so listeners wait
// for events sent in this page (`emit`) only. Only src/core/events.ts calls listen.

export type UnlistenFn = () => void;
export interface Event<T> {
  event: string;
  id: number;
  payload: T;
}

const listeners = new Map<string, Set<(e: Event<unknown>) => void>>();
let nextId = 1;

export function listen<T>(event: string, handler: (e: Event<T>) => void): Promise<UnlistenFn> {
  const set = listeners.get(event) ?? new Set();
  listeners.set(event, set);
  const h = handler as (e: Event<unknown>) => void;
  set.add(h);
  return Promise.resolve(() => void set.delete(h));
}

export function emit(event: string, payload?: unknown): Promise<void> {
  for (const h of [...(listeners.get(event) ?? [])]) h({ event, id: nextId++, payload });
  return Promise.resolve();
}
