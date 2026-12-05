// A panel or a dialog that throws while rendering (or whose code fails to load) shows an error in
// its place; the rest of MCS keeps running.
import { render, screen } from "@testing-library/react";
import { Suspense, lazy } from "react";
import { describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";

describe("PanelErrorBoundary", () => {
  it("draws a dialog's error in its place when the dialog's code can't be loaded", async () => {
    await startApp();
    const { PanelErrorBoundary } = await import("./PanelErrorBoundary");
    vi.spyOn(console, "error").mockImplementation(() => {});
    const Broken = lazy(() => Promise.reject(new TypeError("Failed to fetch dynamically imported module: http://localhost:1420/src/debug/ReportIssueDialog.tsx")));
    render(
      <div>
        <span>rest of MCS</span>
        <PanelErrorBoundary name="Report an issue" renderError={(e) => <div role="alert">{e.message}</div>}>
          <Suspense fallback={null}>
            <Broken />
          </Suspense>
        </PanelErrorBoundary>
      </div>,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("Failed to fetch dynamically imported module");
    expect(screen.getByText("rest of MCS")).toBeInTheDocument();
  });
});
