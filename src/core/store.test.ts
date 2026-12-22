import { act, renderHook } from "@testing-library/react";
import { expect, it } from "vitest";
import { createStore, useStoreValue } from "./store";

it("useStoreValue renders only when the value taken changes", () => {
  const store = createStore({ kind: "plane", alt: 0 });
  let renders = 0;
  const { result } = renderHook(() => (renders++, useStoreValue(store, (v) => v.kind)));
  act(() => {
    for (let alt = 1; alt < 50; alt++) store.set({ kind: "plane", alt });
  });
  expect(renders).toBe(1);
  act(() => store.set({ kind: "copter", alt: 0 }));
  expect(result.current).toBe("copter");
  expect(renders).toBe(2);
});
