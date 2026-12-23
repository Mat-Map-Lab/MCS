// Types of i18n-catalogs.mjs, for e2e/driver/catalog.ts.
export interface CatalogEntry {
  context?: string;
  message: string;
  translation: string;
  raw: string;
  block: string;
}
export function catalogNames(locale: string): string[];
export function readCatalog(locale: string, name: string): CatalogEntry[];
