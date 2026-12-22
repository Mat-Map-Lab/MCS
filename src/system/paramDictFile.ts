// Parameter dictionary files (SYSTEM > Online services > Parameter dictionaries, Export… / Import…): every
// dictionary on a PC in one JSON document, for another PC used offline. The same entries travel in
// a UI profile's "Parameter dictionary" part (profiles/profile.ts), so Import… takes either file.
// Each entry is one ArduPilot apm.pdef.xml, gzip + base64 (mcs_vehicle::param_meta::export); Rust
// checks every one when it is imported.
import { t } from "@lingui/core/macro";
import type { DocsFile } from "../core/types";

export const DICT_FORMAT = "mcs-param-dictionary";
export const DICT_EXT = "mcsdict";

export interface DictFile {
  format: typeof DICT_FORMAT;
  version: 1;
  createdAt: string;
  files: DocsFile[];
}

export const dictToText = (files: DocsFile[]): string =>
  JSON.stringify({ format: DICT_FORMAT, version: 1, createdAt: new Date().toISOString(), files } satisfies DictFile);

const isObj = (x: unknown): x is Record<string, unknown> => !!x && typeof x === "object" && !Array.isArray(x);

/** The well-formed entries of a list (others left out). */
export function docsFilesOf(list: unknown): DocsFile[] {
  return (Array.isArray(list) ? list : []).filter(
    (f): f is DocsFile =>
      isObj(f) &&
      typeof f.firmware === "string" &&
      typeof f.date === "string" &&
      typeof f.data === "string" &&
      (f.version == null || typeof f.version === "string"),
  );
}

/** The dictionaries in a dictionary file or a UI profile's "Parameter dictionary" part; throws a
 *  readable error for anything else. */
export function parseDictText(text: string): DocsFile[] {
  let d: unknown;
  try {
    d = JSON.parse(text);
  } catch {
    throw new Error(t`this isn't a parameter dictionary file (not JSON)`);
  }
  if (isObj(d) && d.format === DICT_FORMAT) return docsFilesOf(d.files);
  if (isObj(d) && d.format === "mcs-ui-profile" && Array.isArray(d.parts)) {
    const part = d.parts.find((p) => isObj(p) && p.id === "paramDocs") as Record<string, unknown> | undefined;
    if (!part) throw new Error(t`this UI profile has no parameter dictionary (it was exported without one)`);
    return docsFilesOf(part.paramDocs);
  }
  throw new Error(t`this isn't a parameter dictionary file or a UI profile`);
}
