// Vitest setup (vite.config.ts `test.setupFiles`): runs before every test file.
// The UI runs in jsdom, and Tauri's backend is replaced by @tauri-apps/api/mocks (Tauri's
// recommended way to test a frontend without the Rust side): each test that talks to the backend
// installs `mockIPC` itself (see src/test/harness.ts) and it is cleared after every test.
import "@testing-library/jest-dom/vitest";
import { clearMocks } from "@tauri-apps/api/mocks";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";

// jsdom has no layout: panels that watch their size get an observer that never fires.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  clearMocks();
  vi.useRealTimers();
  document.body.innerHTML = "";
});
