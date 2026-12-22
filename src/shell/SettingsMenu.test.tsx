// ⚙ > Report an issue when the dialog's code can't be loaded (e.g. the dev server went away): an
// error dialog in its place, the rest of MCS still there, and Try again / reopen load it afresh
// (React.lazy alone would keep the failure until a reload).
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { startApp } from "../test/harness";

describe("SettingsMenu: Report an issue", () => {
  it("shows an error dialog when the dialog fails to load, and Try again loads it afresh", async () => {
    await startApp();
    vi.spyOn(console, "error").mockImplementation(() => {});
    let fail = true;
    vi.doMock("../debug/ReportIssueDialog", () => {
      if (fail) throw new TypeError("Failed to fetch dynamically imported module: ReportIssueDialog.tsx");
      return { ReportIssueDialog: () => <div role="dialog" aria-label="Report an issue" /> };
    });
    const { SettingsMenu } = await import("./SettingsMenu");
    render(
      <div>
        <span>rest of MCS</span>
        <SettingsMenu />
      </div>,
    );

    fireEvent.click(screen.getByTitle("Settings"));
    fireEvent.click(screen.getByText("Report an issue…"));
    // (Vitest words the failed import its own way: the dialog is what matters.)
    await screen.findByRole("alertdialog", { name: "Report an issue couldn't open" });
    expect(screen.getByText("rest of MCS")).toBeInTheDocument();

    // Escape closes it, like the dialog it stands in for.
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("alertdialog")).toBeNull();

    // Reopened while still failing: the error again; then the server is back and Try again works.
    fireEvent.click(screen.getByTitle("Settings"));
    fireEvent.click(screen.getByText("Report an issue…"));
    await screen.findByRole("alertdialog");
    fail = false;
    fireEvent.click(screen.getByText("Try again"));
    expect(await screen.findByRole("dialog", { name: "Report an issue" })).toBeInTheDocument();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    vi.doUnmock("../debug/ReportIssueDialog");
  });

  it("About MCS opens when chosen (its code is loaded then) and closes", async () => {
    const { SettingsMenu } = await import("./SettingsMenu");
    render(<SettingsMenu />);
    fireEvent.click(screen.getByTitle("Settings"));
    fireEvent.click(screen.getByText("About MCS…"));
    expect(await screen.findByRole("dialog", { name: "About MCS" })).toBeInTheDocument();
    fireEvent.click(screen.getByText("Close"));
    expect(screen.queryByRole("dialog", { name: "About MCS" })).toBeNull();
  });
});
