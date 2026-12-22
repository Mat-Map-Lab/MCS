// Page object for MCS's own UI, written against what a user sees and the readiness markers MCS
// puts in its DOM (e2e/README.md), never against its source modules: the same calls work on the
// web demo, the web planner, a dev build and a release. When the UI changes, this file changes and
// every test and drive script follows.
import { type Locator, type Page, expect } from "@playwright/test";

/** The built-in screens' English names, as the catalog has them (context "screen name"). */
export const SCREEN_NAMES: Record<string, string> = {
  data: "FLIGHT",
  plan: "MISSION",
  logReview: "REVIEW",
  sim: "SIMULATE",
  vehicle: "VEHICLE",
  system: "SETTINGS",
};

export class Mcs {
  constructor(readonly page: Page) {}

  /** The top menu's button for screen `id` (data, plan, sim, system, … or a user screen's id). */
  screenButton(id: string): Locator {
    return this.page.locator(`header .menu-strip button[data-screen="${id}"]`);
  }

  /** The screens offered in the top menu, in order. */
  async screenIds(): Promise<string[]> {
    const buttons = this.page.locator("header .menu-strip button[data-screen]");
    await expect(buttons.first()).toBeVisible();
    return buttons.evaluateAll((els) => els.map((e) => e.getAttribute("data-screen")!));
  }

  /** Screen `id`'s content. */
  screenContent(id: string): Locator {
    return this.page.locator(`main .screen[data-screen="${id}"]`);
  }

  /** Show screen `id` from its button and wait until it is ready. */
  async screen(id: string) {
    await this.screenButton(id).click();
    await expect(this.screenButton(id)).toHaveAttribute("aria-current", "page");
    await this.ready(id);
  }

  /**
   * Screen `id` is ready: shown, laid out (a workspace's data-ready), no code still loading
   * (aria-busy), and every visible map drawn (data-ready; "error" counts, a missing tile is the
   * test's to judge with `mapsDrawn`).
   */
  async ready(id: string) {
    const content = this.screenContent(id);
    await expect(content).toBeVisible();
    const workspace = content.locator(".workspace");
    if (await workspace.count()) await expect(workspace).toHaveAttribute("data-ready", "true");
    await expect(content.locator('[aria-busy="true"]')).toHaveCount(0);
    for (const map of await content.locator(".map-canvas:visible").all()) await expect(map).toHaveAttribute("data-ready", /^(true|error)$/);
  }

  /** The visible maps on screen `id` have drawn every tile with no source failing. */
  async mapsDrawn(id: string) {
    const maps = this.screenContent(id).locator(".map-canvas:visible");
    await expect(maps.first()).toBeVisible();
    for (const map of await maps.all()) await expect(map).toHaveAttribute("data-ready", "true");
  }

  /** Panels that crashed and show their error boundary. */
  errorBoundaries(): Locator {
    return this.page.locator(".panel-error");
  }

  /** Open a page of SETTINGS by its name in the page list (in the UI's current language). */
  async settingsPage(name: string) {
    await this.screen("system");
    const item = this.screenContent("system").getByRole("button", { name, exact: true });
    await item.click();
    await expect(item).toHaveAttribute("aria-current", "page");
  }

  /** SETTINGS > General > Language (en, es, he, zh-Hans); SETTINGS > General must be open. */
  async setLanguage(locale: string) {
    await this.page.locator('main select:has(option[value="zh-Hans"])').selectOption(locale);
    await expect(this.page.locator("html")).toHaveAttribute("lang", locale);
  }

  /**
   * Every text a user can see or hover on the page now: visible text nodes, and the title,
   * aria-label and placeholder of visible elements.
   */
  visibleTexts(): Promise<string[]> {
    return this.page.evaluate(() => {
      const out: string[] = [];
      const shown = (el: Element) => el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true });
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        const text = n.textContent?.trim();
        const parent = n.parentElement;
        if (text && parent && !parent.closest("script, style") && shown(parent)) out.push(text);
      }
      for (const el of document.body.querySelectorAll("[title], [aria-label], [placeholder]")) {
        if (!shown(el)) continue;
        for (const a of ["title", "aria-label", "placeholder"]) {
          const v = el.getAttribute(a)?.trim();
          if (v) out.push(v);
        }
      }
      return out;
    });
  }
}
