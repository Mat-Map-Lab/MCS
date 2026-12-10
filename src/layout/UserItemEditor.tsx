// LAYOUT > AHRS / HUD: the settings of one user item (a line of text with a live value), shown with
// its size and place when it is selected. The source list opens inside the panel.
import { useEffect, useState } from "react";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { SourcePicker } from "../panels/hud/SourcePicker";
import {
  type ItemAlign, MAX_DECIMALS, MAX_TEXT, USER_ITEMS_KEY, VALUE_MARK, changeUserItem,
  extraSourcesStore, getUserItems, loadExtraSources, sourceInfo,
} from "../panels/hud/userItems";
import "../panels/hud/sourcePicker.css";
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
          chosen={[item.source]}
          none="None (text only)"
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
