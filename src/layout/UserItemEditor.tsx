// LAYOUT > AHRS / HUD: the settings of one user item (a line of text with a live value), shown with
// its size and place when it is selected. The source list opens inside the panel.
import { useEffect, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useSetting } from "../core/settings";
import { useStore } from "../core/store";
import { SourcePicker } from "../panels/hud/SourcePicker";
import {
  type ItemAlign,
  MAX_DECIMALS,
  MAX_TEXT,
  USER_ITEMS_KEY,
  VALUE_MARK,
  changeUserItem,
  extraSourcesStore,
  getUserItems,
  loadExtraSources,
  sourceInfo,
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
  const mark = VALUE_MARK;
  const set = (patch: Parameters<typeof changeUserItem>[1]) => changeUserItem(id, patch);
  return (
    <div className="user-item">
      <label className="user-item-row">
        <span>
          <Trans context="a HUD item's text">Text</Trans>
        </span>
        <input
          type="text"
          value={item.text}
          maxLength={MAX_TEXT}
          placeholder={item.source ? (source?.label ?? "") : t`Your text`}
          title={t`What the item says. The value goes after it, or where you write ${mark}`}
          onChange={(e) => set({ text: e.target.value })}
        />
      </label>
      <div className="muted small">
        <Trans>The value follows the text, or goes where you write {mark}.</Trans>
      </div>
      <div className="user-item-row">
        <span>
          <Trans context="where a value comes from">Source</Trans>
        </span>
        <button
          className={`user-item-source ${picking ? "active" : ""}`}
          aria-expanded={picking}
          onClick={() => setPicking(!picking)}
          title={t`Choose the value this item shows`}
        >
          {item.source ? (source?.label ?? item.source) : t`None (text only)`} ▾
        </button>
      </div>
      {picking && (
        <SourcePicker
          chosen={[item.source]}
          none={t`None (text only)`}
          onPick={(s) => {
            // The first source picked for an empty item also names it.
            const label = sourceInfo(s)?.label;
            set({ source: s, ...(item.text === "" && label ? { text: label } : {}) });
            setPicking(false);
          }}
        />
      )}
      <label className="user-item-row">
        <span>
          <Trans>Decimals</Trans>
        </span>
        <select
          value={item.decimals ?? "auto"}
          disabled={!item.source || source?.text}
          onChange={(e) => set({ decimals: e.target.value === "auto" ? null : Number(e.target.value) })}
        >
          <option value="auto">{t({ message: "Automatic", context: "number of decimals" })}</option>
          {Array.from({ length: MAX_DECIMALS + 1 }, (_, n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
        </select>
      </label>
      <label className="user-item-row">
        <span>
          <Trans>Align</Trans>
        </span>
        <select
          value={item.align}
          onChange={(e) => set({ align: e.target.value as ItemAlign })}
          title={t`Which end stays in place when the text gets longer or shorter`}
        >
          <option value="left">{t({ message: "Left", context: "text alignment" })}</option>
          <option value="center">{t({ message: "Center", context: "text alignment" })}</option>
          <option value="right">{t({ message: "Right", context: "text alignment" })}</option>
        </select>
      </label>
      <label className="user-item-row">
        <span>
          <Trans>Color</Trans>
        </span>
        <input type="color" value={item.color} onChange={(e) => set({ color: e.target.value })} />
      </label>
      <label>
        <input type="checkbox" checked={item.showUnit} disabled={!item.source} onChange={(e) => set({ showUnit: e.target.checked })} />{" "}
        <Trans>Show the unit</Trans>
      </label>
    </div>
  );
}
