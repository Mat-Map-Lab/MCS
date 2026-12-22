// The list to pick a live value from: every readout, every extra source (Rust's sources.rs) and the
// values the vehicle sends by name. Shared by the HUD's user items (LAYOUT > AHRS / HUD) and the
// graphs (DATA > Data Graph); whoever shows it loads the list (loadExtraSources) and sourcePicker.css.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { api } from "../../core/api";
import { useStore } from "../../core/store";
import { linkStore, vehicleStore } from "../../core/telemetry";
import { NAMED_PREFIX, type SourceInfo, allSources, extraSourcesStore } from "./userItems";

/** Words all found in the source's label or group, in any order. */
const matches = (s: SourceInfo, words: string[]) => {
  const text = `${s.group} ${s.label}`.toLowerCase();
  return words.every((w) => text.includes(w));
};

interface SourcePickerProps {
  chosen: string[];
  onPick: (id: string) => void;
  /** The first choice, for no source at all (picks ""). */
  none?: string;
  /** Leave out sources that are words (a graph's). */
  numbersOnly?: boolean;
}

/** Every source under its heading, filtered by what is typed; the vehicle's named values last. */
export function SourcePicker({ chosen, onPick, none, numbersOnly }: SourcePickerProps) {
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
    if (sysid !== undefined)
      api.namedValues(sysid).then(
        (n) => current && setNamed(n ?? []),
        () => {},
      );
    return () => {
      current = false;
    };
  }, [link, sysid]);
  const words = find.toLowerCase().split(/\s+/).filter(Boolean);
  const groups = useMemo(() => {
    const out = new Map<string, SourceInfo[]>();
    for (const s of allSources()) if (!(numbersOnly && s.text) && matches(s, words)) out.set(s.group, [...(out.get(s.group) ?? []), s]);
    return [...out];
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [find, extra, numbersOnly]);
  const option = (id: string, label: string) => (
    <button key={id} className={`user-source ${chosen.includes(id) ? "active" : ""}`} onClick={() => onPick(id)}>
      {label}
    </button>
  );
  const namedHeading = t`Named values`;
  const heard = named.filter((n) => words.every((w) => `${namedHeading} ${n}`.toLowerCase().includes(w)));
  return (
    <div className="user-sources">
      <input type="text" autoFocus value={find} placeholder={t`Find a source…`} aria-label={t`Find a source`} onChange={(e) => setFind(e.target.value)} />
      <div className="user-source-list">
        {none !== undefined && !words.length && option("", none)}
        {groups.map(([g, list]) => (
          <div key={g}>
            <div className="user-source-group">{g}</div>
            {list.map((s) => option(s.id, s.label))}
          </div>
        ))}
        {heard.length > 0 && <div className="user-source-group">{namedHeading}</div>}
        {heard.map((n) => option(NAMED_PREFIX + n, n))}
        {!groups.length && !heard.length && (
          <div className="muted small">
            <Trans>Nothing matches.</Trans>
          </div>
        )}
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
          placeholder={t`Named value…`}
          aria-label={t`Named value`}
          title={t`A value the vehicle sends by name (NAMED_VALUE_FLOAT, for example from a Lua script). Type its name exactly; the ones heard since connecting are in the list above`}
          onChange={(e) => setName(e.target.value)}
        />
        <button type="submit" disabled={!name.trim()}>
          <Trans context="button: use this named value">Use</Trans>
        </button>
      </form>
    </div>
  );
}
