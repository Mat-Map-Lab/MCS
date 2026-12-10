// LAYOUT > AHRS / HUD: the settings of one user item (a line of text with a live value), shown with
// its size and place when it is selected. The source list opens inside the panel.
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { api } from "../core/api";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { linkStore, vehicleStore } from "../core/telemetry";
import {
  type ItemAlign, MAX_DECIMALS, MAX_TEXT, NAMED_PREFIX, type SourceInfo, USER_ITEMS_KEY, VALUE_MARK, allSources,
  changeUserItem, extraSourcesStore, getUserItems, loadExtraSources, sourceInfo,
} from "../panels/hud/userItems";
import "./layout.css";

export function UserItemEditor({ id }: { id: string }) {
  useSetting(USER_ITEMS_KEY, []); // re-render on change
  useStore(extraSourcesStore);
  useEffect(loadExtraSources, []);
  const item = getUserItems().find((i) => i.id === id);
  const [picking, setPicking] = useState(false);
  if (!item) return null;
  const source = item.source ? sourceInfo(item.source) : undefined;
  const set = (patch: Parameters<typeof changeUserItem>[1]) => changeUserItem(id, patch);
  return (
    <div className="user-item">
      <label className="user-item-row">
        <span>Text</span>
        <input
          type="text"
          value={item.text}
          maxLength={MAX_TEXT}
          placeholder={item.source ? source?.label ?? "" : "Your text"}
          title={`What the item says. The value goes after it, or where you write ${VALUE_MARK}`}
          onChange={(e) => set({ text: e.target.value })}
        />
      </label>
      <div className="muted small">The value follows the text, or goes where you write {VALUE_MARK}.</div>
      <div className="user-item-row">
        <span>Source</span>
        <button className={`user-item-source ${picking ? "active" : ""}`} aria-expanded={picking} onClick={() => setPicking(!picking)} title="Choose the value this item shows">
          {item.source ? (source?.label ?? item.source) : "None (text only)"} ▾
        </button>
      </div>
      {picking && (
        <SourcePicker
          current={item.source}
          onPick={(s) => {
            // The first source picked for an empty item also names it.
            const label = sourceInfo(s)?.label;
            set({ source: s, ...(item.text === "" && label ? { text: label } : {}) });
            setPicking(false);
          }}
        />
      )}
      <label className="user-item-row">
        <span>Decimals</span>
        <select
          value={item.decimals ?? "auto"}
          disabled={!item.source || source?.text}
          onChange={(e) => set({ decimals: e.target.value === "auto" ? null : Number(e.target.value) })}
        >
          <option value="auto">Automatic</option>
          {Array.from({ length: MAX_DECIMALS + 1 }, (_, n) => <option key={n} value={n}>{n}</option>)}
        </select>
      </label>
      <label className="user-item-row">
        <span>Align</span>
        <select value={item.align} onChange={(e) => set({ align: e.target.value as ItemAlign })} title="Which end stays in place when the text gets longer or shorter">
          <option value="left">Left</option>
          <option value="center">Center</option>
          <option value="right">Right</option>
        </select>
      </label>
      <label className="user-item-row">
        <span>Color</span>
        <input type="color" value={item.color} onChange={(e) => set({ color: e.target.value })} />
      </label>
      <label>
        <input type="checkbox" checked={item.showUnit} disabled={!item.source} onChange={(e) => set({ showUnit: e.target.checked })} /> Show the unit
      </label>
    </div>
  );
}

/** Words all found in the source's label or group, in any order. */
const matches = (s: SourceInfo, words: string[]) => {
  const text = `${s.group} ${s.label}`.toLowerCase();
  return words.every((w) => text.includes(w));
};

/** Every source under its heading, filtered by what is typed; the vehicle's named values last. */
function SourcePicker({ current, onPick }: { current: string; onPick: (id: string) => void }) {
  const extra = useStore(extraSourcesStore);
  const [find, setFind] = useState("");
  const [named, setNamed] = useState<string[]>([]);
  const [name, setName] = useState("");
  // The vehicle shown, on this link: its names, asked for again when another one is shown.
  const link = useStore(linkStore).link;
  const sysid = useSyncExternalStore(vehicleStore.subscribe, () => vehicleStore.get()?.sysid);
  useEffect(() => {
    let current = true;
    setNamed([]);
    if (sysid !== undefined) api.namedValues(sysid).then((n) => current && setNamed(n ?? []), () => {});
    return () => {
      current = false;
    };
  }, [link, sysid]);
  const words = find.toLowerCase().split(/\s+/).filter(Boolean);
  const groups = useMemo(() => {
    const out = new Map<string, SourceInfo[]>();
    for (const s of allSources()) if (matches(s, words)) out.set(s.group, [...(out.get(s.group) ?? []), s]);
    return [...out];
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [find, extra]);
  const option = (id: string, label: string) => (
    <button key={id} className={`user-source ${id === current ? "active" : ""}`} onClick={() => onPick(id)}>{label}</button>
  );
  const heard = named.filter((n) => words.every((w) => `named values ${n}`.toLowerCase().includes(w)));
  return (
    <div className="user-sources">
      <input type="text" autoFocus value={find} placeholder="Find a source…" aria-label="Find a source" onChange={(e) => setFind(e.target.value)} />
      <div className="user-source-list">
        {!words.length && option("", "None (text only)")}
        {groups.map(([g, list]) => (
          <div key={g}>
            <div className="user-source-group">{g}</div>
            {list.map((s) => option(s.id, s.label))}
          </div>
        ))}
        {heard.length > 0 && <div className="user-source-group">Named values</div>}
        {heard.map((n) => option(NAMED_PREFIX + n, n))}
        {!groups.length && !heard.length && <div className="muted small">Nothing matches.</div>}
      </div>
      <form
        className="user-item-row"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) onPick(NAMED_PREFIX + name.trim());
        }}
      >
        <input
          type="text"
          value={name}
          maxLength={10}
          placeholder="Named value…"
          aria-label="Named value"
          title="A value the vehicle sends by name (NAMED_VALUE_FLOAT, for example from a Lua script). Type its name exactly; the ones heard since connecting are in the list above"
          onChange={(e) => setName(e.target.value)}
        />
        <button type="submit" disabled={!name.trim()}>Use</button>
      </form>
    </div>
  );
}
