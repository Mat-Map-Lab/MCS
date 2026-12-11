// A component loaded with import() that tries the import again after a failure: React.lazy keeps
// a rejected load forever, so a failed load gets a fresh lazy component, used by the next render
// (PanelErrorBoundary's Reload panel, the next panel or visit that shows it).
import { Suspense, createElement, lazy, type ComponentType, type FunctionComponent, type LazyExoticComponent, type ReactNode } from "react";

export interface LazyRetry {
  component: FunctionComponent;
  /** Start loading now (preloading); a failure is left for the next render to show. */
  load: () => Promise<unknown>;
}

export function lazyRetry(load: () => Promise<ComponentType>, fallback: ReactNode = null): LazyRetry {
  let loading: Promise<{ default: ComponentType }> | undefined;
  let Lazy: LazyExoticComponent<ComponentType>;
  const get = () =>
    (loading ??= load().then(
      (c) => ({ default: c }),
      (e) => {
        loading = undefined;
        Lazy = lazy(get);
        throw e;
      },
    ));
  Lazy = lazy(get);
  return {
    component: () => createElement(Suspense, { fallback }, createElement(Lazy)),
    load: () => get().catch(() => {}),
  };
}
