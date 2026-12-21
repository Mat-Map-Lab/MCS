// REVIEW field search: fuzzy, as in a fuzzy finder (core/fuzzy.ts). Each word typed matches when its letters
// appear in order anywhere in a field's name, its full id ("gpsalt" and "gps.alt" find
// GPS[0].Alt), its unit, or what ArduPilot's log documentation says it is ("elevator" finds
// AETR.Elev); letters together, at the start of a word or a capital score more, gaps less. A word
// with a typo ("airsped") or one that means the same ("altitude" for Alt) matches too. Every word
// must match; the best matches first.
import { type Haystack, KEEP, matchAll, queryTerms, words } from "../core/fuzzy";
import type { LogDocs, ReviewMessage } from "../core/types";

/** A field found: how well, and whether its documentation was why (shown under it then). */
export interface FieldHit {
  name: string;
  unit?: string;
  /** What ArduPilot's documentation says the field is. */
  doc?: string;
  byDoc: boolean;
  score: number;
}

export interface MessageHit {
  m: ReviewMessage;
  /** What the message is (documentation). */
  doc?: string;
  fields: FieldHit[];
  score: number;
}

/** The messages and fields that match `query`, the best first (all of them, in order, for none). */
export function searchFields(messages: ReviewMessage[], docs: LogDocs | null, query: string): MessageHit[] {
  const withFields = messages.filter((m) => m.fields.length);
  const docOf = (m: ReviewMessage) => docs?.messages[m.kind];
  const terms = queryTerms(query);
  if (!terms.length)
    return withFields.map((m) => ({
      m,
      doc: docOf(m)?.description,
      fields: m.fields.map((f) => ({ ...f, doc: docOf(m)?.fields[f.name], byDoc: false, score: 0 })),
      score: 0,
    }));
  const out: MessageHit[] = [];
  for (const m of withFields) {
    const md = docOf(m);
    const fields: FieldHit[] = [];
    for (const f of m.fields) {
      const doc = md?.fields[f.name] ?? "";
      const h: Haystack = { name: f.name, id: `${m.name}.${f.name}`, unit: f.unit ?? "", doc, msgDoc: md?.description ?? "", docWords: words(doc) };
      const { score, byDoc } = matchAll(terms, h);
      if (score > 0) fields.push({ ...f, doc: doc || undefined, byDoc, score });
    }
    if (fields.length) out.push({ m, doc: md?.description, fields, score: Math.max(...fields.map((f) => f.score)) });
  }
  const cut = KEEP * Math.max(0, ...out.map((h) => h.score));
  return out
    .map((h) => ({ ...h, fields: h.fields.filter((f) => f.score >= cut) }))
    .filter((h) => h.score >= cut)
    .sort((a, b) => b.score - a.score); // the best first; equal ones as the log lists them
}
