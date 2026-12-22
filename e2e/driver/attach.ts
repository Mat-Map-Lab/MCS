// Attach to a running MCS over CDP: its windows are WebView2 (Chromium), so Playwright drives the
// real app with no browser of its own. Each window is a page; pop-out windows load popout.html.
import { type Browser, type Page, chromium } from "@playwright/test";

export const isPopout = (p: Page) => p.url().includes("popout.html");

/** The app on debug port `port` (the launcher's 9334; the user's own `tauri dev` is 9333) and its
 *  main window. */
export async function attach(port = 9334): Promise<{ browser: Browser; page: Page }> {
  let browser: Browser;
  try {
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  } catch (e) {
    throw new Error(`No MCS on debug port ${port}: start one with node .agents/skills/drive-mcs/launch.mjs <scratch folder>`, { cause: e });
  }
  const page = browser
    .contexts()
    .flatMap((c) => c.pages())
    .find((p) => /^(http:\/\/localhost:1420|http:\/\/tauri\.localhost|tauri:)/.test(p.url()) && !isPopout(p));
  if (!page) {
    await browser.close();
    throw new Error(`Port ${port} has no MCS main window`);
  }
  return { browser, page };
}

/** The ids of the app's pop-out windows open now (CDP's target list). */
export async function popoutTargets(port: number): Promise<string[]> {
  const list = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()) as { id: string; type: string; url: string }[];
  return list.filter((t) => t.type === "page" && t.url.includes("popout.html")).map((t) => t.id);
}

/**
 * The window of pop-out target `id`, through a connection of its own: WebView2 doesn't announce a
 * window opened after Playwright attached, but a new connection lists it. Close `browser` when done
 * (MCS keeps running).
 */
export async function attachTarget(port: number, id: string): Promise<{ browser: Browser; page: Page }> {
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  for (const page of browser.contexts().flatMap((c) => c.pages())) {
    const session = await page.context().newCDPSession(page);
    const { targetInfo } = (await session.send("Target.getTargetInfo")) as { targetInfo: { targetId: string } };
    await session.detach();
    if (targetInfo.targetId === id) return { browser, page };
  }
  await browser.close();
  throw new Error(`No window for CDP target ${id}`);
}
