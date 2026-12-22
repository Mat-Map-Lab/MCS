// What Lingui's React macros (`<Trans>`, `useLingui` from "@lingui/react/macro") compile to in MCS
// (lingui.config.ts `runtimeConfigModule`, the "mcs-i18n-react" alias in vite.config.ts): the one
// global i18n (src/core/i18n.ts), with no <I18nProvider> needed, so a component renders the same in
// a test, a pop-out or a plain-DOM dialog. Never imported by hand: write the macros.
import { i18n } from "@lingui/core";
import { TransNoContext, type TransProps } from "@lingui/react/server";
import { useLocale } from "./i18n";

const context = () => ({ i18n, _: i18n._.bind(i18n) });

export function Trans(props: TransProps) {
  useLocale();
  return <TransNoContext {...props} lingui={context()} />;
}

export function useLingui() {
  useLocale();
  return { ...context(), defaultComponent: undefined };
}
