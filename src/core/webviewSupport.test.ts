import { describe, expect, it } from "vitest";
import { missingFeatures, oldWebViewWarning, webviewVersion } from "./webviewSupport";

describe("WebView support check", () => {
  it("names what an old runtime lacks, and nothing on a current one", () => {
    expect(missingFeatures(() => true)).toEqual([]);
    expect(missingFeatures((t) => !t.includes("color-mix") && !t.includes("cqw"))).toEqual(["color-mix()", "container units"]);
  });

  it("reads the WebView2 version from the user agent", () => {
    const ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/98.0.4758.102 Safari/537.36 Edg/98.0.1108.50";
    expect(webviewVersion(ua)).toBe("98.0.1108.50");
    expect(webviewVersion("Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0")).toBeNull();
  });

  it("warns only when something is missing, naming the version", () => {
    expect(oldWebViewWarning([], "98.0.1108.50", false)).toBeNull();
    expect(oldWebViewWarning(["color-mix()"], "98.0.1108.50", false)).toContain("WebView2 (98.0.1108.50) is too old");
    expect(oldWebViewWarning(["color-mix()"], null, true)).toContain("This browser is too old");
  });
});
