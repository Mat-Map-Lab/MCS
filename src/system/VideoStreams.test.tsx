// Component test: SETTINGS > Video streams adds, renames and deletes the streams the Video panel and
// the HUD pick from.
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { startApp } from "../test/harness";

it("adds a stream, renames it and deletes it, without showing its login", async () => {
  await startApp();
  const { VideoStreams } = await import("./VideoStreams");
  const { videoStreams } = await import("../panels/video/source");
  render(<VideoStreams />);
  fireEvent.click(screen.getByRole("button", { name: "Add a stream" }));
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  fireEvent.change(screen.getByRole("textbox", { name: "Address" }), { target: { value: "rtsp://me:SECRET@10.0.0.2/main" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(screen.getByRole("table")).toHaveTextContent("RTSP camera");
  expect(document.body.textContent).not.toContain("SECRET");

  fireEvent.click(screen.getByRole("button", { name: /^Edit / }));
  fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: " Nose " } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(videoStreams().map((s) => [s.name, s.rtsp.url])).toEqual([["Nose", "rtsp://me:SECRET@10.0.0.2/main"]]);

  fireEvent.click(screen.getByRole("button", { name: "Edit Nose" }));
  const del = screen.getByRole("button", { name: "Delete" });
  fireEvent.click(del);
  fireEvent.click(del); // "Delete it?"
  expect(videoStreams()).toEqual([]);
  expect(screen.queryByRole("table")).toBeNull();
});
