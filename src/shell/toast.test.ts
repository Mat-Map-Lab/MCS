// Toasts float over the window (nothing in the layout moves), stack, don't repeat themselves,
// and show in the window the user is working in.
import { afterEach, describe, expect, it, vi } from "vitest";
import { toast } from "./toast";

const shown = (doc: Document = document) => [...doc.querySelectorAll(".toast:not(.leaving)")].map((t) => t.textContent);

afterEach(() => {
  vi.useRealTimers();
  document.querySelector(".toast-stack")?.remove();
});

describe("toast", () => {
  it("stacks in one overlay, colored by severity, and goes away on its own", () => {
    vi.useFakeTimers();
    toast("Saved", { severity: "info" });
    toast("Write failed");
    expect(document.querySelectorAll(".toast-stack")).toHaveLength(1);
    expect(shown()).toEqual(["Saved", "Write failed"]);
    expect(document.querySelector(".toast.info")).toHaveTextContent("Saved");
    expect(document.querySelector(".toast.bad")).toHaveTextContent("Write failed");
    vi.advanceTimersByTime(4000); // info's time
    expect(shown()).toEqual(["Write failed"]);
    vi.advanceTimersByTime(5000);
    expect(shown()).toEqual([]);
    vi.advanceTimersByTime(300); // faded out
    expect(document.querySelectorAll(".toast")).toHaveLength(0);
  });

  it("the same message again restarts its time instead of adding a second one", () => {
    vi.useFakeTimers();
    toast("Locked", { severity: "warn" });
    vi.advanceTimersByTime(5000);
    toast("Locked", { severity: "warn" });
    vi.advanceTimersByTime(5000);
    expect(shown()).toEqual(["Locked"]);
  });

  it("keeps at most four, the oldest going first, and closes on a click", () => {
    for (const n of [1, 2, 3, 4, 5]) toast(`m${n}`);
    expect(shown()).toEqual(["m2", "m3", "m4", "m5"]);
    (document.querySelector(".toast:not(.leaving)") as HTMLElement).click();
    expect(shown()).toEqual(["m3", "m4", "m5"]);
  });

  it("shows in the document it is given (a pop-out window's)", () => {
    const other = document.implementation.createHTMLDocument("pop-out");
    toast("Read failed", { doc: other });
    expect(shown(other)).toEqual(["Read failed"]);
    expect(shown()).toEqual([]);
  });
});
