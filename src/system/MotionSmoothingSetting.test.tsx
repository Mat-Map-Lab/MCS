// Component test: SETTINGS > General > Motion smoothing is on by default, and unticking it is kept
// and reaches the maps' motion.
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { startApp } from "../test/harness";

it("is on by default; unticking it is kept and turns smoothing off", async () => {
  localStorage.clear();
  await startApp();
  const { motionSmoothing } = await import("../core/motionSmoothing");
  const { MotionSmoothingSetting } = await import("./MotionSmoothingSetting");
  render(<MotionSmoothingSetting />);
  const box = screen.getByRole("checkbox", { name: /Smooth vehicle motion/ });
  expect(box).toBeChecked();
  expect(motionSmoothing()).toBe(true);
  fireEvent.click(box);
  expect(box).not.toBeChecked();
  expect(motionSmoothing()).toBe(false);
  expect(localStorage.getItem("mcs.motion.smoothing")).toBe("false");
});
