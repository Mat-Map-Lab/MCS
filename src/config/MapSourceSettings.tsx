// CONFIG > System: where map imagery may come from.
//  - Google and Bing: downloading missing tiles is off until the user turns it on after a notice
//    (their tile servers are not offered for other programs), and can be locked off for the PC
//    by an administrator (registry; see panels/map/tilePolicy.ts). Cached tiles always show.
//  - The user's own tile servers (panels/map/customTiles.ts): each becomes a map type.
import { useEffect, useState } from "react";
import { useStore } from "../core/store";
import { useUiLocked } from "../shell/uiLock";
import { type CustomServer, customServersStore, newServerId, saveCustomServers } from "../panels/map/customTiles";
import { MAP_KINDS, type MapKind } from "../panels/map/mapTypes";
import { applyCommercialTiles, setCommercialTiles, tilePolicyStore } from "../panels/map/tilePolicy";

export function MapSourceSettings() {
  return (
    <>
      <CommercialTilesSection />
      <CustomServersSection />
    </>
  );
}

function CommercialTilesSection() {
  const policy = useStore(tilePolicyStore);
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!tilePolicyStore.get()) applyCommercialTiles().catch((e) => setError(String(e)));
  }, []);
  const on = policy?.commercialDownloads ?? false;
  const locked = policy?.lockedOff ?? false;
  const choose = (enabled: boolean) => {
    setAsking(false);
    setError(null);
    setCommercialTiles(enabled).catch((e) => setError(String(e)));
  };
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>Google and Bing maps</h3>
      </div>
      <p className="muted small">
        The open map sources (Sentinel-2 and USGS satellite, OpenStreetMap, USGS Topo, FAA VFR Sectional) download
        freely. Google and Bing appear in the map menus only where the map cache already has their tiles (from Mission
        Planner or MPDataFetcher, for example), unless you turn on downloading them here.
      </p>
      <div className="system-choices">
        <label className="system-choice" title={locked ? "Turned off for this PC by your administrator" : undefined}>
          <input
            type="checkbox"
            checked={on}
            disabled={locked || !policy}
            onChange={(e) => (e.target.checked ? setAsking(true) : choose(false))}
          />
          <span className="system-choice-text">
            <b>Download Google and Bing tiles</b>
            <span className="muted small">Saved into the map cache, like every other downloaded tile.</span>
          </span>
        </label>
        {asking && !on && (
          <div className="system-notice" role="alertdialog" aria-label="Google and Bing tiles">
            <p>
              Google and Microsoft offer their map imagery to other programs only through their own paid, keyed APIs.
              MCS would download from the tile servers their own maps use, as Mission Planner does; their terms of
              service do not allow that. <b>You are responsible for complying with Google's and Microsoft's terms.</b>{" "}
              These downloads may also stop working at any time.
            </p>
            <div className="system-notice-buttons">
              <button onClick={() => choose(true)}>I understand, turn on</button>
              <button onClick={() => setAsking(false)}>Cancel</button>
            </div>
          </div>
        )}
      </div>
      <div className="system-status">
        {locked && (
          <div className="warn">
            ⚠ Turned off for this PC by your administrator (registry <code>HKLM\Software\MCS</code>{" "}
            <code>CommercialTileDownloads</code> = 0).
          </div>
        )}
        {error && <div className="warn">⚠ {error}</div>}
      </div>
    </section>
  );
}

const EMPTY = { name: "", kind: "satellite" as MapKind, url: "", maxZoom: "18", attribution: "", overlay: false };

function CustomServersSection() {
  const servers = useStore(customServersStore);
  const uiLocked = useUiLocked();
  const [draft, setDraft] = useState(EMPTY);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const save = (list: CustomServer[], after?: () => void) => {
    setBusy(true);
    setError(null);
    saveCustomServers(list)
      .then(after)
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  const add = () => {
    const name = draft.name.trim();
    const maxZoom = Number(draft.maxZoom);
    if (!name) return setError("Give the server a name.");
    if (!Number.isInteger(maxZoom) || maxZoom < 1) return setError("The highest level is a whole number (e.g. 18).");
    const server: CustomServer = {
      id: newServerId(name, servers.map((s) => s.id)),
      name,
      kind: draft.kind,
      url: draft.url.trim(),
      maxZoom,
      attribution: draft.attribution.trim(),
      overlay: draft.overlay,
    };
    save([...servers, server], () => setDraft(EMPTY));
  };
  return (
    <section className="system-section">
      <div className="system-head">
        <h3>Custom tile servers</h3>
      </div>
      <p className="muted small">
        Add map imagery from any tile server you may use: your organisation's, or one on your own network. Each becomes
        a source of the kind of map you choose (on every map), and its tiles are cached for offline use like the others. The address holds{" "}
        <code>{"{z}"}</code>, <code>{"{x}"}</code> and <code>{"{y}"}</code> (or <code>{"{quadkey}"}</code>);{" "}
        <code>{"{s}"}</code> becomes a, b or c. Make sure the server's terms allow this use.
      </p>
      {servers.length > 0 && (
        <table className="custom-servers">
          <tbody>
            {servers.map((s) => (
              <tr key={s.id}>
                <td>
                  <b>{s.name}</b>
                  <span className="muted small"> · {MAP_KINDS.find((k) => k.id === s.kind)?.label}</span>
                  {s.overlay && <span className="muted small"> (over satellite)</span>}
                  <div className="muted small system-path-text">{s.url}</div>
                  {s.attribution && <div className="muted small">{s.attribution}</div>}
                </td>
                <td className="muted small">to level {s.maxZoom}</td>
                <td>
                  <button disabled={busy || uiLocked} onClick={() => save(servers.filter((o) => o.id !== s.id))}>
                    Remove
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="custom-server-form">
        <input type="text" placeholder="Name" value={draft.name} aria-label="Name" onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
        <label title="Which map menu it is listed under; its name is the source">
          Kind{" "}
          <select value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value as MapKind })}>
            {MAP_KINDS.map((k) => (
              <option key={k.id} value={k.id}>{k.label}</option>
            ))}
          </select>
        </label>
        <label title="The highest tile level the server has; maps enlarge it beyond">
          Max level{" "}
          <input type="number" min={1} max={22} value={draft.maxZoom} onChange={(e) => setDraft({ ...draft, maxZoom: e.target.value })} />
        </label>
        <input
          type="text"
          className="system-path-text"
          placeholder="https://tiles.example.org/{z}/{x}/{y}.png"
          aria-label="Address"
          spellCheck={false}
          value={draft.url}
          onChange={(e) => setDraft({ ...draft, url: e.target.value })}
        />
        <input
          type="text"
          placeholder="Attribution (shown on the map), e.g. © Example Imagery"
          aria-label="Attribution"
          value={draft.attribution}
          onChange={(e) => setDraft({ ...draft, attribution: e.target.value })}
        />
        <label title="A see-through layer (labels, charts) drawn over the open satellite imagery">
          <input type="checkbox" checked={draft.overlay} onChange={(e) => setDraft({ ...draft, overlay: e.target.checked })} /> Over satellite
        </label>
        <button disabled={busy || uiLocked} onClick={add}>
          Add server
        </button>
      </div>
      <div className="system-status">{error && <div className="warn">⚠ {error}</div>}</div>
    </section>
  );
}
