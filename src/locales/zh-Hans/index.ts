// Every catalog of this language, in one chunk (src/core/i18n.ts).
export const catalogs = import.meta.glob<Record<string, unknown>>("./**/*.po", { eager: true, import: "messages" });
