// SETTINGS > General > Language: the language of MCS's own text (src/core/i18n.ts). The vehicle's
// text (parameter names and docs, flight modes, its messages) stays as the vehicle sends it.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { LANGUAGE_KEY, type LanguageSetting as Choice, offeredLanguages, resolveLocale, setLanguage, useLocale } from "../core/i18n";

export function LanguageSetting() {
  const locale = useLocale();
  const [choice] = useSetting<Choice>(LANGUAGE_KEY, "en");
  const system = offeredLanguages().find((l) => l.id === resolveLocale("system"))?.name ?? "English";
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>
          <Trans>Language</Trans>
        </h3>
      </div>
      <label className="system-unit-row" title={t`The language of MCS's menus, settings and messages`}>
        <span className="system-unit-label">
          <Trans>Language</Trans>
          {/* In English too, for someone who can't read the language shown. */}
          {locale !== "en" && <span lang="en"> (Language)</span>}
          <span className="muted small">
            <Trans>Parameter names and descriptions, flight modes and the vehicle's messages stay as the vehicle sends them.</Trans>
          </span>
        </span>
        <select value={choice} onChange={(e) => void setLanguage(e.target.value as Choice)}>
          <option value="system">{t`Same as Windows (${system})`}</option>
          {offeredLanguages().map((l) => (
            <option key={l.id} value={l.id} lang={l.id === "pseudo" ? "en" : l.id}>
              {l.name === l.english ? l.name : `${l.name} (${l.english})`}
            </option>
          ))}
        </select>
        <span />
      </label>
    </section>
  );
}
