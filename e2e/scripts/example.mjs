// A drive script (e2e/drive.ts): screenshots of FLIGHT, a window menu, a tab menu and a pop-out.
//   node e2e/drive.ts --reset e2e/scripts/example.mjs <out folder>
// Copy it to the scratchpad to make your own; it uses only the page object, so it runs on a dev
// build, a release and the web demo alike.
export default async ({ mcs, shot, expect, args }) => {
  const out = args[0] ?? "shots";
  await mcs.screen("data"); // shown, laid out, code loaded, maps drawn
  await shot(mcs.page, `${out}/flight.png`);

  const menu = await mcs.windowMenu("Quick"); // the ▾ menu of the group holding Quick
  await expect(menu.getByRole("menuitem").first()).toBeVisible();
  await shot(mcs.page, `${out}/window-menu.png`, { clip: { x: 0, y: 0, width: 800, height: 500 } });
  await mcs.closeMenu();

  await mcs.tabMenu("Quick"); // right-click on the tab
  await shot(mcs.page, `${out}/tab-menu.png`);
  await mcs.closeMenu();

  console.log("FLIGHT panels:", await mcs.panelTitles("data"));

  const win = await mcs.popOut("Quick"); // its own window: a page of its own
  await win.setViewportSize({ width: 600, height: 500 });
  await shot(win, `${out}/popout.png`);
  await win.close(); // the panel goes back to the main window
};
