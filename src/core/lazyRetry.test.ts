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
