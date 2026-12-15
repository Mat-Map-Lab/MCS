import { beforeEach, describe, expect, it, vi } from "vitest";

const moveCursorBy = vi.fn((_dx: number, _dy: number) => Promise.resolve());
vi.mock("../../core/api", () => ({ api: { moveCursorBy: (dx: number, dy: number) => moveCursorBy(dx, dy) } }));

const { CursorWrap } = await import("./dragWrap");

const win = { devicePixelRatio: 1.5 } as Window;

describe("CursorWrap", () => {
  beforeEach(() => moveCursorBy.mockClear());

  it("does nothing away from the edges", () => {
    const w = new CursorWrap(win);
    expect(w.move(400, 300, 800, 600, { x: 390, y: 300 })).toBeNull();
    expect(moveCursorBy).not.toHaveBeenCalled();
  });

  it("jumps from the right edge to just inside the left, in device pixels", () => {
    const w = new CursorWrap(win);
    expect(w.move(798, 300, 800, 600, { x: 790, y: 300 })).toBeNull();
    // Lands just inside the left edge, at x = 10: a jump of 10 - 798.
    expect(moveCursorBy).toHaveBeenCalledWith(-788 * 1.5, 0);
  });

  it("hands the jump to the drag once the cursor has arrived, so it is no movement", () => {
    const w = new CursorWrap(win);
    w.move(798, 300, 800, 600, { x: 790, y: 300 });
    // A move from before the jump took effect: ordinary movement, no jump yet.
    expect(w.move(799, 300, 800, 600, { x: 798, y: 300 })).toBeNull();
    // The cursor is now at the left edge: the drag's last point moves by the jump.
    expect(w.move(11, 301, 800, 600, { x: 799, y: 300 })).toEqual({ dx: -788, dy: 0 });
    // And it wraps again only at an edge.
    expect(w.move(20, 301, 800, 600, { x: 11, y: 301 })).toBeNull();
    expect(moveCursorBy).toHaveBeenCalledTimes(1);
  });

  it("wraps at the top and bottom too", () => {
    const w = new CursorWrap(win);
    w.move(400, 1, 800, 600, { x: 400, y: 10 });
    expect(moveCursorBy).toHaveBeenCalledWith(0, (589 - 1) * 1.5);
  });

  it("forgets a jump on reset, and never wraps a tiny area", () => {
    const w = new CursorWrap(win);
    w.move(798, 300, 800, 600, { x: 790, y: 300 });
    w.reset();
    expect(w.move(7, 300, 800, 600, { x: 799, y: 300 })).toBeNull();
    expect(new CursorWrap(win).move(1, 1, 20, 20, { x: 5, y: 5 })).toBeNull();
  });
});
