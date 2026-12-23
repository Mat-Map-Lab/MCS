import { act, render, screen } from "@testing-library/react";
import { i18n } from "@lingui/core";
import { afterEach, describe, expect, it } from "vitest";
import { activateLocale, resolveLocale } from "./i18n";
import { LanguageSetting } from "../system/LanguageSetting";

afterEach(() => act(() => activateLocale("en")));

describe("language", () => {
  it("picks a supported locale from the system's languages", () => {
    expect(resolveLocale("system", ["zh-CN", "en-US"])).toBe("zh-Hans");
    expect(resolveLocale("system", ["zh-TW", "es-MX"])).toBe("es");
    expect(resolveLocale("system", ["iw-IL"])).toBe("he");
    expect(resolveLocale("system", ["pt-BR"])).toBe("pt-BR");
    expect(resolveLocale("system", ["pt-PT"])).toBe("pt-BR");
    expect(resolveLocale("system", ["fr-FR", "uk-UA"])).toBe("uk");
    expect(resolveLocale("system", ["ja-JP"])).toBe("ja");
    expect(resolveLocale("system", ["de-AT"])).toBe("de");
    expect(resolveLocale("system", ["fr-FR"])).toBe("en");
    expect(resolveLocale("es")).toBe("es");
  });

  it("renders English by default, without an I18nProvider", () => {
    render(<LanguageSetting />);
    expect(screen.getAllByText("Language").length).toBeGreaterThan(0);
    expect(document.documentElement.dir).toBe("ltr");
  });

  it("switches the text and the direction", async () => {
    render(<LanguageSetting />);
    await act(() => activateLocale("he"));
    expect(i18n.locale).toBe("he");
    expect(document.documentElement.dir).toBe("rtl");
    expect(document.documentElement.lang).toBe("he");
  });

  it("loads every folder's catalog", async () => {
    const { catalogs } = await import("../locales/es");
    // Panels have a catalog each; the other folders of src/ one.
    expect(Object.keys(catalogs)).toEqual(expect.arrayContaining(["./panels/plan.po", "./panels/map.po", "./vehicle.po", "./system.po"]));
    await act(() => activateLocale("es"));
    for (const messages of Object.values(catalogs)) expect(i18n.messages).toMatchObject(messages);
  });
});
