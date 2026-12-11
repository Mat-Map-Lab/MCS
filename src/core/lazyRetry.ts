// Components loaded with import() (.agents/skills/mcs-startup/SKILL.md): not at startup, but every
// one of them as soon as startup is over (preloadAll), so nothing waits when it is first opened.
//
// lazyRetry also tries a failed import again: React.lazy keeps a rejected load forever, so a failed
// load gets a fresh lazy component, used by the next render (PanelErrorBoundary's Reload panel, the
// next panel or visit that shows it). Mounted once loaded, the component renders directly, without
// suspending (no "Loading…" flash for preloaded code); mounted before, it keeps the lazy form for
// good (switching would remount it and lose its state).
import { Suspense, createElement, lazy, useState, type ComponentType, type FunctionComponent, type LazyExoticComponent, type ReactNode } from "react";

export interface LazyRetry<P> {
  component: FunctionComponent<P>;
  /** Start loading now; a failure is left for the next render to show. */
  load: () => Promise<unknown>;
}

const loaders: (() => Promise<unknown>)[] = [];
let preloading = false;

/** Load every lazyRetry component's code now, and those created later (a loaded module's own lazy
 *  pages) as they are created. Once startup is over (App.tsx). */
export function preloadAll() {
  if (preloading) return;
  preloading = true;
  for (const load of loaders) void load();
}

export function lazyRetry<P extends object = object>(load: () => Promise<ComponentType<P>>, fallback: ReactNode = null): LazyRetry<P> {
  let loading: Promise<{ default: ComponentType<P> }> | undefined;
  let loaded: ComponentType<P> | undefined;
  let Lazy: LazyExoticComponent<ComponentType<P>>;
  const get = () =>
    (loading ??= load().then(
      (c) => {
        loaded = c;
        return { default: c };
      },
      (e) => {
        loading = undefined;
        Lazy = lazy(get);
        throw e;
      },
    ));
  Lazy = lazy(get);
  const m: LazyRetry<P> = {
    component: (props: P) => {
      const [direct] = useState(() => loaded);
      return direct ? createElement(direct, props) : createElement(Suspense, { fallback }, createElement(Lazy as ComponentType<P>, props));
    },
    load: () => get().catch(() => {}),
  };
  loaders.push(m.load);
  if (preloading) void m.load();
  return m;
}
