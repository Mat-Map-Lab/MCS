// Component test: the Quick tab's boxes scale their text to fill the box (CSS size containers,
// driven by --chars and --quick-scale), and right-click › "Text size…" adjusts and saves the scale.
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { startApp } from "../../test/harness";

let Panel: typeof import("./QuickPanel").QuickPanel;

beforeEach(async () => {
  localStorage.clear();
  await startApp();
  Panel = (await import("./QuickPanel")).QuickPanel;
});

const grid = (c: HTMLElement) => c.querySelector<HTMLElement>(".quick-grid")!;

describe("Quick panel", () => {
  it("gives each label and value its length, so the CSS can fit it to the box", () => {
    const { container } = render(<Panel />);
    expect(grid(container).style.getPropertyValue("--quick-scale")).toBe("1");
    const values = [...container.querySelectorAll<HTMLElement>(".quick-value")];
    expect(values).toHaveLength(6);
    for (const v of values) {
      const chars = Number(v.style.getPropertyValue("--chars"));
      expect(chars).toBeGreaterThanOrEqual(Math.max(4, v.textContent!.length));
    }
    // Labels share one size, set by the longest ("Vertical Speed (m/s)").
    const longest = Math.max(...[...container.querySelectorAll(".quick-label")].map((l) => l.textContent!.trim().length));
    expect(Number(grid(container).style.getPropertyValue("--label-chars"))).toBe(longest);
  });

  it("Text size… steps the scale within 50–200 % and keeps it", () => {
    const { container, unmount } = render(<Panel />);
    fireEvent.contextMenu(grid(container));
    fireEvent.click(screen.getByText("Text size…"));
    const input = screen.getByLabelText("Text size %") as HTMLInputElement;
    expect(input.value).toBe("100");
    fireEvent.click(screen.getByTitle("Larger text"));
    expect(input.value).toBe("110");
    expect(grid(container).style.getPropertyValue("--quick-scale")).toBe("1.1");
    fireEvent.change(input, { target: { value: "500" } });
    expect(input.value).toBe("200");
    fireEvent.change(input, { target: { value: "5" } });
    expect(input.value).toBe("50");
    expect(screen.getByTitle("Smaller text")).toBeDisabled();
    fireEvent.click(screen.getByTitle("Larger text"));
    unmount();

    const again = render(<Panel />);
    expect(grid(again.container).style.getPropertyValue("--quick-scale")).toBe("0.6");
  });
});
