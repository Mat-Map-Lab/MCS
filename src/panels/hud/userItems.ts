// User items: HUD elements made by the user (LAYOUT > AHRS / HUD > Add user item). Each is a line of
// the user's own text with a live value in it: one of the readouts (core/fields.ts), one of the
// extra sources (Rust's sources.rs: hundreds, so the list is loaded when first needed and only the
// ones in use are sent), or a value the vehicle sends by name. Their place and size are in the
// HUD layout, like every element's; drawing is in hudWidgets.ts.
import { t } from "@lingui/core/macro";
import { api } from "../../core/api";
import { FIELDS, FIELD_BY_ID, type FieldDef, fieldUnit } from "../../core/fields";
import { getSetting, setSetting, subscribeSetting } from "../../core/settings";
import { currentSourceId } from "../../core/sourceRenames";
import { createStore } from "../../core/store";
import { linkStore, vehicleStore } from "../../core/telemetry";
import { tlogStore } from "../../core/tlog";
import type { VehicleState } from "../../core/types";
import { METRIC, type Units, convert, decimalsFor } from "../../core/units";
import { readParamsByName } from "../../vehicle/paramStore";

export const USER_ITEMS_KEY = "hud.userItems.v1";
/** HUD element ids of user items start with this. */
export const USER_PREFIX = "user:";
/** Source ids of the values a vehicle sends by name (NAMED_VALUE_FLOAT / INT), as in sources.rs. */
export const NAMED_PREFIX = "named:";
/** Where the value goes in an item's text; without it the value follows the text. */
export const VALUE_MARK = "{value}";
export const MAX_TEXT = 80;
export const MAX_DECIMALS = 7;

export type ItemAlign = "left" | "center" | "right";

export interface UserItem {
  /** Its HUD element id. */
  id: string;
  text: string;
  /** A readout, extra source or `named:` id; "" = text only. */
  source: string;
  showUnit: boolean;
  /** null: as many as the source usually has. */
  decimals: number | null;
  align: ItemAlign;
  color: string;
}

export const NEW_ITEM: Omit<UserItem, "id"> = { text: "", source: "", showUnit: true, decimals: null, align: "left", color: "#ffffff" };

const ALIGNS: ItemAlign[] = ["left", "center", "right"];

/** The user's items; anything malformed (an edited profile) is put right or left out. */
export function getUserItems(): UserItem[] {
  const saved = getSetting<unknown>(USER_ITEMS_KEY, []);
  if (!Array.isArray(saved)) return [];
  const seen = new Set<string>();
  return (saved as Partial<UserItem>[]).flatMap((s) => {
    if (typeof s?.id !== "string" || !s.id.startsWith(USER_PREFIX) || seen.has(s.id)) return [];
    seen.add(s.id);
    const d = s.decimals;
    return [
      {
        id: s.id,
        text: typeof s.text === "string" ? s.text.slice(0, MAX_TEXT) : "",
        source: typeof s.source === "string" ? currentSourceId(s.source) : "",
        showUnit: s.showUnit !== false,
        decimals: typeof d === "number" && Number.isInteger(d) && d >= 0 && d <= MAX_DECIMALS ? d : null,
        align: ALIGNS.includes(s.align!) ? s.align! : "left",
        color: typeof s.color === "string" && /^#[0-9a-f]{6}$/i.test(s.color) ? s.color : NEW_ITEM.color,
      },
    ];
  });
}

/** Add an item (hidden until the HUD layout places it); returns its id. */
export function addUserItem(): string {
  const id = USER_PREFIX + Math.random().toString(36).slice(2, 10);
  setSetting(USER_ITEMS_KEY, [...getUserItems(), { ...NEW_ITEM, id }]);
  return id;
}

export function changeUserItem(id: string, patch: Partial<Omit<UserItem, "id">>) {
  setSetting(
    USER_ITEMS_KEY,
    getUserItems().map((i) => (i.id === id ? { ...i, ...patch } : i)),
  );
}

export function deleteUserItem(id: string) {
  setSetting(
    USER_ITEMS_KEY,
    getUserItems().filter((i) => i.id !== id),
  );
}

// ---------------------------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------------------------

export interface SourceInfo extends FieldDef {
  group: string;
  /** Parameters Rust works it out with (read by name while an item shows it). */
  params?: string[];
}

/** The readouts as sources (made when asked for: their labels and group are in the language shown). */
const readoutSources = (): SourceInfo[] => {
  const group = t`Main readouts`;
  return FIELDS.map((f) => ({ ...f, group }));
};

/** The extra sources, once loaded (null before). */
export const extraSourcesStore = createStore<{ list: SourceInfo[]; byId: Map<string, SourceInfo> } | null>(null);

let loading = false;
/** Load the list of extra sources, once; a failure is tried again at the next call. */
export function loadExtraSources() {
  if (loading || extraSourcesStore.get()) return;
  loading = true;
  import("../../core/generated/sources")
    .then(({ SOURCES }) => {
      const list = SOURCES.map((s) => ({
        id: s.id,
        label: s.label,
        group: s.group,
        quantity: s.quantity ?? undefined,
        unit: s.unit ?? undefined,
        decimals: s.decimals,
        text: s.text,
        params: s.params,
        get: (v: VehicleState) => v.sources[s.id] ?? null,
      }));
      extraSourcesStore.set({ list, byId: new Map(list.map((s) => [s.id, s])) });
    })
    .catch((e) => console.error("HUD sources not loaded", e))
    .finally(() => (loading = false));
}

/** Every source with a fixed id, in the order the picker lists them. */
export const allSources = (): SourceInfo[] => [...readoutSources(), ...(extraSourcesStore.get()?.list ?? [])];

/** A source by id; undefined: not in this version, or the list isn't loaded yet. */
export function sourceInfo(id: string): FieldDef | undefined {
  if (id.startsWith(NAMED_PREFIX)) {
    return { id, label: id.slice(NAMED_PREFIX.length), decimals: 2, text: false, get: (v) => v.sources[id] ?? null };
  }
  return FIELD_BY_ID.get(id) ?? extraSourcesStore.get()?.byId.get(id);
}

let watching = false;
/** Tell Rust which extra sources the items show, now and whenever they change (once per app). */
export function startSourceWatch() {
  if (watching) return;
  watching = true;
  let sent = "";
  const send = () => {
    const ids = [
      ...new Set(
        getUserItems()
          .map((i) => i.source)
          .filter((id) => id && !FIELD_BY_ID.has(id)),
      ),
    ].sort();
    const key = ids.join("\n");
    if (key === sent) return;
    sent = key;
    if (ids.length) loadExtraSources();
    api.watchSources(ids).catch((e) => {
      sent = "?"; // not taken: sent again at the next change
      console.error("HUD sources not sent", e);
    });
  };
  subscribeSetting(USER_ITEMS_KEY, send);
  send();
  startSourceParamReads();
}

/** The sources each graph shows now (DATA > Data Graph). */
const graphedStore = createStore<ReadonlyMap<object, string[]>>(new Map());

/** The sources graph `who` shows from now on (none: it closed): their parameters are read too. */
export function setGraphedSources(who: object, ids: string[]) {
  const next = new Map(graphedStore.get());
  if (ids.length) next.set(who, ids);
  else next.delete(who);
  graphedStore.set(next);
  startSourceParamReads();
}

let readingParams = false;
/** Read the parameters the shown sources are worked out with, once per vehicle and connection
 *  (and again when a telemetry log jumps). Rust notes the values as they arrive. */
function startSourceParamReads() {
  if (readingParams) return;
  readingParams = true;
  let sysid: number | null = null;
  let link = linkStore.get().link;
  let tried = new Set<string>();
  let busy = false;
  const check = async () => {
    const v = vehicleStore.get();
    // Rust forgets the values with the link, even when the same vehicle is back at once.
    if (!v?.connected || v.sysid !== sysid || link !== linkStore.get().link) {
      link = linkStore.get().link;
      sysid = v?.connected ? v.sysid : null;
      tried = new Set();
    }
    const extra = extraSourcesStore.get();
    if (busy || !v || sysid === null || !extra) return;
    const shown = [...getUserItems().map((i) => i.source), ...[...graphedStore.get().values()].flat()];
    const names = shown.flatMap((id) => extra.byId.get(id)?.params ?? []).filter((n) => !tried.has(n));
    if (!names.length) return;
    busy = true;
    try {
      names.forEach((n) => tried.add(n));
      await readParamsByName(v.sysid, [...new Set(names)]);
    } finally {
      busy = false;
    }
  };
  const run = () => void check().catch(() => {});
  vehicleStore.subscribe(run);
  subscribeSetting(USER_ITEMS_KEY, run);
  graphedStore.subscribe(run);
  extraSourcesStore.subscribe(run);
  let generation = tlogStore.get().playback?.generation;
  tlogStore.subscribe(() => {
    const g = tlogStore.get().playback?.generation;
    if (g === generation) return;
    generation = g;
    tried = new Set();
    run();
  });
}

// ---------------------------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------------------------

/** A source's value as the item shows it, with its unit; "--" when not known. `sample`: the
 *  editor's sample vehicle, where a source it has no value for shows a made-up one. */
function valueText(item: UserItem, v: VehicleState | null, units: Units, sample: boolean): string {
  const f = sourceInfo(item.source);
  if (!f) return "--";
  const raw = (v && f.get(v)) ?? (sample ? (f.text ? t({ message: "Text", context: "sample value of a text source" }) : 12.3) : null);
  if (raw === null) return "--";
  if (typeof raw === "string") return raw;
  const n = f.quantity ? convert(f.quantity, raw, units) : raw;
  if (!Number.isFinite(n)) return "--";
  const s = n.toFixed(item.decimals ?? (f.quantity ? decimalsFor(f.quantity, f.decimals, units) : f.decimals));
  const unit = item.showUnit ? fieldUnit(f, units) : "";
  return unit ? `${s}${unit === "°" || unit === "%" ? "" : " "}${unit}` : s;
}

/** The line an item draws. */
export function itemText(item: UserItem, v: VehicleState | null, units: Units, sample = false): string {
  if (!item.source) return item.text;
  const value = valueText(item, v, units, sample);
  if (item.text.includes(VALUE_MARK)) return item.text.replaceAll(VALUE_MARK, value);
  return item.text ? `${item.text} ${value}` : value;
}

/** A line as long as the item's usually is: its box must not change size with the live value. */
export function typicalText(item: UserItem): string {
  const f = item.source ? sourceInfo(item.source) : undefined;
  const value = !item.source
    ? ""
    : f?.text
      ? "x".repeat(10)
      : (888).toFixed(item.decimals ?? f?.decimals ?? 1) + (item.showUnit && f ? ` ${fieldUnit(f, METRIC)}` : "");
  return item.text.includes(VALUE_MARK) ? item.text.replaceAll(VALUE_MARK, value) : `${item.text} ${value}`.trim();
}

/** An item's name in lists: its text, else its source. */
export function itemLabel(item: UserItem): string {
  const text = item.text.replaceAll(VALUE_MARK, "").replace(/\s+/g, " ").trim();
  return text || (item.source && (sourceInfo(item.source)?.label ?? item.source)) || t`New item`;
}
