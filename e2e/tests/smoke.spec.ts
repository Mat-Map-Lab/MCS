// What every pull request and every release checks on a production build: it starts, each screen
// opens, it shows real text in each language, and nothing throws. Runs on every target.
import { test, expect } from "../driver/fixtures.ts";
import { messageIds, translate } from "../driver/catalog.ts";
import { SCREEN_NAMES } from "../driver/mcs.ts";

test.describe("@smoke", () => {
  test("each screen opens and is ready", async ({ mcs }) => {
    const ids = await mcs.screenIds();
    expect(ids.length).toBeGreaterThan(1);
    for (const id of ids) await test.step(id, () => mcs.screen(id));
  });

  // Tiles from 127.0.0.1 (the `tiles` fixture): the same on every run, online or not.
  test("the first screen's map is drawn", async ({ mcs, tiles }) => {
    const first = await mcs.page.locator("header .menu-strip button[aria-current=page]").getAttribute("data-screen");
    await mcs.screen(first!);
    await mcs.mapsDrawn(first!);
    expect(tiles.requests()).toBeGreaterThan(0);
  });

  test("every visible text is real text", async ({ mcs }) => {
    const ids = messageIds();
    for (const screen of await mcs.screenIds()) {
      await test.step(screen, async () => {
        await mcs.screen(screen);
        const bad = (await mcs.visibleTexts()).filter(
          (text) => text.split(/\s+/).some((word) => ids.has(word)) || /[⟦⟧]|\bundefined\b|\bNaN\b|\[object Object\]/.test(text),
        );
        expect(bad, `text on ${screen} that is a message id, a pseudo-locale mark or a value gone wrong`).toEqual([]);
      });
    }
  });

  for (const locale of ["es", "he", "zh-Hans", "pt-BR", "uk", "ja", "de"]) {
    test(`switching to ${locale} shows its catalog's text, and back to English`, async ({ mcs }) => {
      const ids = await mcs.screenIds();
      const labels = () => Promise.all(ids.map((id) => mcs.screenButton(id).locator(".menu-label").innerText()));
      const builtIn = ids.filter((id) => id in SCREEN_NAMES);
      await mcs.settingsPage("General");
      await mcs.setLanguage(locale);
      expect(await labels()).toEqual(ids.map((id) => (id in SCREEN_NAMES ? translate(locale, SCREEN_NAMES[id], "screen name") : expect.any(String))));
      await expect(mcs.page.locator("html")).toHaveAttribute("dir", locale === "he" ? "rtl" : "ltr");
      await mcs.setLanguage("en");
      expect((await labels()).filter((_, i) => builtIn.includes(ids[i]))).toEqual(builtIn.map((id) => SCREEN_NAMES[id]));
      await expect(mcs.page.locator("html")).toHaveAttribute("dir", "ltr");
    });
  }
});
