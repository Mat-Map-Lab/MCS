// lazyRetry: a failed import is tried again (React.lazy alone keeps the failure).
import { expect, it, vi } from "vitest";
import { lazyRetry } from "./lazyRetry";

it("tries a failed load again, and loads only once after success", async () => {
  const C = () => null;
  const load = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue(C);
  const m = lazyRetry(load);
  await m.load();
  await m.load();
  await m.load();
  expect(load).toHaveBeenCalledTimes(2);
});

it("doesn't remount a component that mounted before its code loaded", async () => {
  const { act, render } = await import("@testing-library/react");
  const { createElement, useState } = await import("react");
  let mounts = 0;
  const Page = ({ n }: { n: number }) => {
    useState(() => mounts++);
    return createElement("i", null, n);
  };
  let resolve!: (c: typeof Page) => void;
  const m = lazyRetry<{ n: number }>(() => new Promise((r) => (resolve = r)));
  const view = render(createElement(m.component, { n: 1 }));
  await act(async () => resolve(Page));
  view.rerender(createElement(m.component, { n: 2 }));
  expect(view.container.textContent).toBe("2");
  expect(mounts).toBe(1);
});
