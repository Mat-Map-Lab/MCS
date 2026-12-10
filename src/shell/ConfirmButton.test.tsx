// Component test: a button's confirm window goes with the button, or with its turning off, so a
// question left open can't act later on another link or item.
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";

async function ask() {
  localStorage.clear();
  await startApp();
  const { ConfirmButton } = await import("./ConfirmButton");
  const onConfirm = vi.fn();
  const button = (off: boolean) => <ConfirmButton styleOverride={{ mode: "dialog", holdMs: 3000 }} disabled={off} label="Reboot" onConfirm={onConfirm} />;
  const view = render(button(false));
  fireEvent.click(screen.getByRole("button", { name: "Reboot" }));
  await act(() => new Promise((r) => setTimeout(r, 450)));
  return { view, button, onConfirm, ok: screen.getByRole("button", { name: "Confirm" }) };
}

describe("the confirm window", () => {
  it("acts once confirmed", async () => {
    const { ok, onConfirm } = await ask();
    fireEvent.click(ok);
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("closes unanswered when the button goes away or turns off", async () => {
    for (const end of ["unmount", "off"]) {
      const { view, button, ok, onConfirm } = await ask();
      if (end === "unmount") view.unmount();
      else view.rerender(button(true));
      expect(screen.queryByRole("alertdialog")).toBeNull();
      fireEvent.click(ok);
      expect(onConfirm).not.toHaveBeenCalled();
      view.unmount();
    }
  });
});
