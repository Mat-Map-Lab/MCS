// Vitest setup (vite.config.ts `test.setupFiles`): runs before every test file.
// The UI runs in jsdom, and Tauri's backend is replaced by @tauri-apps/api/mocks (Tauri's
// recommended way to test a frontend without the Rust side): each test that talks to the backend
// installs `mockIPC` itself (see src/test/harness.ts) and it is cleared after every test.
import "@testing-library/jest-dom/vitest";
import { clearMocks } from "@tauri-apps/api/mocks";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
// English active (Lingui's `t` and <Trans>) for every test, as at startup.
import "../core/i18n";

// jsdom has no layout: panels that watch their size get an observer that never fires.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;
// jsdom's Range has no layout either: text measured with a range (the waypoint table fitting its
// columns, on a timer that may fire as a test ends) is 0 wide.
Range.prototype.getBoundingClientRect ??= () => new DOMRect(0, 0, 0, 0);
// Pointer events made by a test have no active pointer behind them, which jsdom's setPointerCapture
// (31.1 and later) refuses with an exception: a drag captures nothing here.
Element.prototype.setPointerCapture = () => {};

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
  document.body.innerHTML = "";
});
