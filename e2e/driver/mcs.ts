// Page object for MCS's own UI, written against what a user sees and the readiness markers MCS
// puts in its DOM (e2e/README.md), never against its source modules: the same calls work on the
// web demo, the web planner, a dev build and a release. When the UI changes, this file changes and
// every test and drive script follows.
import { type Browser, type Locator, type Page, expect } from "@playwright/test";
import { attachTarget, popoutTargets } from "./attach.ts";

/** The built-in screens' English names, as the catalog has them (context "screen name"). */
export const SCREEN_NAMES: Record<string, string> = {
  data: "FLIGHT",
  plan: "MISSION",
  logReview: "REVIEW",
  sim: "SIMULATE",
  vehicle: "VEHICLE",
  system: "SETTINGS",
};

/** `text` as a literal in a RegExp. */
export const literal = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

export class Mcs {
  readonly page: Page;
  /** The app's debug port (attached over CDP); undefined in a web build. */
  readonly cdpPort?: number;
  /** Extra connections made for pop-out windows, closed by dispose(). */
  private readonly extra: Browser[] = [];

  constructor(page: Page, opts: { cdpPort?: number } = {}) {
    this.page = page;
    this.cdpPort = opts.cdpPort;
  }

  /** Close the connections made for pop-out windows (MCS keeps running). */
  async dispose() {
    await Promise.all(this.extra.splice(0).map((b) => b.close()));
  }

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

  /** Back to MCS's defaults: every setting cleared, the page loaded again. Only with a throwaway
   *  profile (the launcher's, or a test's browser), never the user's own MCS. */
  async reset() {
    await this.page.evaluate(() => localStorage.clear());
    await this.page.reload();
    await expect(this.page.locator("header .menu-strip")).toBeVisible();
  }

  /** The panel tab titled `title` (the tab text: "Map", "Quick 2"…), in any window of this page. */
  tab(title: string): Locator {
    // Visible only: the screens not shown stay mounted, and may have a panel of the same name.
    return this.page.locator(".dv-tab:visible").filter({ hasText: new RegExp(`^\\s*${literal(title)}\\s*$`) });
  }

  /** The group (tab bar and content) holding the panel titled `title`. */
  group(title: string): Locator {
    return this.page.locator(".dv-groupview").filter({ has: this.tab(title) });
  }

  /** The tab titles on screen `id`, in the order shown. */
  panelTitles(id: string): Promise<string[]> {
    return this.screenContent(id).locator(".dv-tab").allInnerTexts();
  }

  /** Open the window menu (▾) of the group holding `title`; returns the menu. */
  async windowMenu(title: string): Promise<Locator> {
    await this.group(title).locator(".group-actions button", { hasText: "▾" }).click();
    return this.openMenu();
  }

  /** Right-click the tab titled `title`; returns its menu. */
  async tabMenu(title: string): Promise<Locator> {
    await this.tab(title).click({ button: "right" });
    return this.openMenu();
  }

  /** The open context menu (the top one). */
  openMenu(): Locator {
    return this.page.locator('[role="menu"]').last();
  }

  /** Close an open menu (Escape, as a user would). */
  async closeMenu() {
    await this.page.keyboard.press("Escape");
    await expect(this.page.locator('[role="menu"]')).toHaveCount(0);
  }

  /** Pop the group holding `title` out into its own window; returns that window. */
  async popOut(title: string): Promise<Page> {
    const button = this.group(title).locator(".group-actions button", { hasText: "⇱" });
    let win: Page;
    if (this.cdpPort === undefined) {
      // A browser: window.open, announced as a new page.
      const opened = this.page.context().waitForEvent("page", (p) => p.url().includes("popout.html"));
      await button.click();
      win = await opened;
    } else {
      // The app: a new WebView2 window, found in CDP's target list (attach.ts).
      const port = this.cdpPort;
      const before = new Set(await popoutTargets(port));
      await button.click();
      let id: string | undefined;
      await expect.poll(async () => (id = (await popoutTargets(port)).find((t) => !before.has(t))), { message: "a pop-out window opens" }).toBeTruthy();
      const found = await attachTarget(port, id!);
      this.extra.push(found.browser);
      win = found.page;
    }
    await expect(win.locator(".dv-tab").first()).toBeVisible();
    return win;
  }

  /** The connection controls (top right); `data-state`: disconnected, connected, reconnecting. */
  connection(): Locator {
    return this.page.locator("header .conn");
  }

  /** Connect over UDP, listening on `port` (a fake vehicle sends there). Parameters aren't pulled
   *  on connect (a test asks for them when it wants them). */
  async connectUdp(port: number) {
    const conn = this.connection();
    await conn.locator(".conn-port").selectOption("UDP");
    await conn.locator(".conn-portnum").fill(String(port));
    await conn.getByRole("checkbox", { name: "Pull params on connect" }).uncheck();
    await conn.locator(".conn-button").click();
    await expect(conn).toHaveAttribute("data-state", "connected");
    // "connected" is the open port; a vehicle is there once it is picked (its first heartbeat).
    await expect(conn.locator(".conn-vehicle")).not.toHaveValue("");
  }

  /** Click a risky button with the "double" confirmation: its name becomes "Confirm <label>?"
   *  while it asks. */
  async confirmTwice(label: string) {
    await this.page.getByRole("button", { name: label, exact: true }).click();
    await this.page.getByRole("button", { name: `Confirm ${label}?`, exact: true }).click();
  }

  /** Disconnect. DISCONNECT asks only while the vehicle is armed (or a reconnect is waited for):
   *  then it takes a second click, on the button that now asks. */
  async disconnect() {
    const conn = this.connection();
    await conn.locator(".conn-button").click();
    const asking = conn.locator(".conn-button", { hasText: "DISCONNECT?" });
    await expect(conn.and(this.page.locator('[data-state="disconnected"]')).or(asking)).toBeVisible();
    if (await asking.isVisible()) await asking.click();
    await expect(conn).toHaveAttribute("data-state", "disconnected");
  }

  /** The value a Quick panel cell shows for `label` ("Altitude", "Ground Speed"…). */
  quickValue(label: string): Locator {
    return this.page
      .locator(".quick-cell")
      .filter({ has: this.page.locator(".quick-label", { hasText: new RegExp(`^${literal(label)}\\b`) }) })
      .locator(".quick-value");
  }

  /** The network state's choice named `name` ("Offline", "Mirrors only", "Online") on SETTINGS >
   *  Online services, which must be open. */
  private networkChoice(name: string): Locator {
    return this.screenContent("system").getByRole("radiogroup", { name: "Network" }).getByRole("radio", { name });
  }

  /** Is MCS offline (the portable zip starts so)? Opens SETTINGS > Online services. */
  async isOffline(): Promise<boolean> {
    await this.settingsPage("Online services");
    await expect(this.networkChoice("Offline")).toBeVisible();
    return this.networkChoice("Offline").isChecked();
  }

  /** Choose the network state on SETTINGS > Online services. A reset keeps it (network.json). */
  async setNetwork(name: "Offline" | "Mirrors only" | "Online") {
    await this.settingsPage("Online services");
    await this.networkChoice(name).click();
    await expect(this.networkChoice(name)).toBeChecked();
  }

  /** Add a map tile server on SETTINGS > Online services (a base map, listed as a satellite source
   *  named `name`). */
  async addTileServer(name: string, template: string) {
    await this.settingsPage("Online services");
    const page = this.screenContent("system");
    await page.getByRole("button", { name: "Add a tile server…" }).click();
    await page.getByLabel("Name", { exact: true }).fill(name);
    await page.getByLabel("Address", { exact: true }).fill(template);
    await page.getByLabel("Attribution", { exact: true }).fill(`© ${name}`);
    await page.getByRole("button", { name: "Add server" }).click();
    await expect(page.getByText(template)).toBeVisible();
  }

  /** On screen `id`'s map, pick the base map: its kind (Layers > Map; a tile server added in
   *  SETTINGS is a satellite map unless given another kind) and the source named `source`. */
  async setMapSource(id: string, source: string, kind = "satellite") {
    await this.screen(id);
    const layers = this.screenContent(id).locator(".map-panel:visible").first().getByRole("button", { name: "Layers" }).first();
    await layers.click();
    const fields = this.page.locator(".layers-fields:visible").first();
    await fields.getByLabel("Base map").selectOption(kind);
    await fields.getByLabel("Map source").selectOption({ label: source });
    await layers.click();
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

  /** SETTINGS > General > Language (en, es, he, zh-Hans, pt-BR, uk, ja, de); SETTINGS > General must be open. */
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
