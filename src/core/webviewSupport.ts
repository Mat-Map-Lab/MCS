// Whether the WebView (or, on the web, the browser) has the CSS MCS's pages rely on. An older one
// drops those declarations: the stylesheets have plain fallbacks for them (core/theme.test.ts),
// but some screens still look wrong, so the user is told once at start (App), and Report an
// issue names the version. MCS needs WebView2 111 or newer (color-mix(); container units and
// :has() need 105).
import { t } from "@lingui/core/macro";

/** What is missing, by name ([] when nothing is). */
export function missingFeatures(
  // No CSS.supports at all (jsdom in tests): nothing to report.
  supports: (text: string) => boolean = (t) => typeof CSS === "undefined" || typeof CSS.supports !== "function" || CSS.supports(t),
): string[] {
  const need: [string, string][] = [
    ["color-mix()", "color: color-mix(in srgb, red 50%, blue)"],
    ["container units", "width: 1cqw"],
    [":has()", "selector(:has(a))"],
  ];
  return need.filter(([, test]) => !supports(test)).map(([name]) => name);
}

/** The WebView2 (Chromium Edge) version from a user agent: "Edg/159.0.4402.78" → "159.0.4402.78". */
export function webviewVersion(userAgent: string = navigator.userAgent): string | null {
  return userAgent.match(/\bEdg\/([\d.]+)/)?.[1] ?? null;
}

/** The warning for the user, or null when nothing is missing. */
export function oldWebViewWarning(missing: string[], version: string | null, web: boolean): string | null {
  if (!missing.length) return null;
  if (web) return t`This browser is too old for MCS: some screens will look wrong. Update it, or use a current Edge, Chrome or Firefox.`;
  if (version)
    return t`This PC's WebView2 (${version}) is too old for MCS: some screens will look wrong. Update the Microsoft Edge WebView2 Runtime (Windows Update, or Microsoft's standalone installer on a PC without internet).`;
  return t`This PC's WebView2 is too old for MCS: some screens will look wrong. Update the Microsoft Edge WebView2 Runtime (Windows Update, or Microsoft's standalone installer on a PC without internet).`;
}
