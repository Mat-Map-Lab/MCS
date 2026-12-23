// Lingui (https://lingui.dev): the UI's text in other languages. The English text in the source is
// the message; `npm run i18n:extract` collects it into src/locales/<locale>/, a file for
// each folder of src/ and each panel folder (scripts/lib/i18n-catalogs.mjs); translators fill those in, and the Vite plugin compiles a catalog when the UI loads it (src/core/i18n.ts).
// `npm run check:i18n` (part of `npm run check`) fails when a catalog is out of date. A message with no
// translation is shown in English; a release needs them all (`npm run check:i18n:release`). Rust's log lines and the vehicle's own text (parameters, modes, messages) are not
// translated. See .agents/skills/mcs-i18n/SKILL.md.
import { defineConfig } from "@lingui/cli";
import { formatter } from "@lingui/format-po";
import { catalogGroups } from "./scripts/lib/i18n-catalogs.mjs";

export default defineConfig({
  sourceLocale: "en",
  // Keep in step with LANGUAGES in src/core/i18n.ts.
  locales: ["en", "es", "he", "zh-Hans", "pt-BR", "uk", "ja", "de", "pseudo"],
  // Text stretched and accented (dev builds only, SETTINGS > General > Language): shows text that
  // isn't translated yet and layouts that break with longer text.
  pseudoLocale: { locale: "pseudo", prepend: "⟦", append: "⟧", extend: 0.3 },
  fallbackLocales: { default: "en" },
  // The English message stays in the code (production builds too), so English needs no catalog at
  // startup: only the message ids are added to the startup bundle (src/core/i18n.ts compiles a
  // message when it is first shown).
  descriptorFields: "message",
  catalogs: catalogGroups().map(({ name, include }) => ({
    path: `<rootDir>/src/locales/{locale}/${name}`,
    include: include.map((p) => `<rootDir>/${p}`),
    exclude: ["**/*.test.ts", "**/*.test.tsx", "**/generated/**"],
  })),
  format: formatter({ lineNumbers: false }),
  // <Trans> and useLingui() read the global i18n, without an <I18nProvider> (src/core/i18nReact.tsx).
  runtimeConfigModule: { Trans: ["mcs-i18n-react", "Trans"], useLingui: ["mcs-i18n-react", "useLingui"] },
  orderBy: "messageId",
});
