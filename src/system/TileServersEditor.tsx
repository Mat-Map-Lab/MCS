// SYSTEM > Online services, the "Your tile servers" group: the user's own tile servers
// (panels/map/customTiles.ts). Each becomes a map type, or an entry of the maps' overlay menu
// ("Overlay (static)", "Overlay (loop)": time-stamped frames looped). Rust checks each address
// (set_custom_tile_servers) and downloads through the gate like any other service.
import { useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useStore } from "../core/store";
import type { TimeFormat } from "../core/types";
import { useUiLocked } from "../shell/uiLock";
import { type CustomServer, DEFAULT_LOOP, type ServerKind, customServersStore, isOverlayKind, newServerId, saveCustomServers } from "../panels/map/customTiles";
import { MAP_KINDS } from "../panels/map/mapTypes";
import "./system.css";

/** The Kind menu: the map kinds, then the two overlay kinds. */
const serverKinds = (): { id: ServerKind; label: string }[] => [
  ...MAP_KINDS,
  { id: "overlay", label: t`Overlay (static)` },
  { id: "overlayLoop", label: t`Overlay (loop)` },
];
/** How a loop server writes a frame's time in `{time}` (always UTC). */
const timeFormats = (): { id: TimeFormat; label: string }[] => [
  { id: "iso", label: "ISO 8601 (2026-12-05T03:40:00Z)" },
  { id: "compact", label: "YYYYMMDDHHmm (202612050340)" },
  { id: "unixSeconds", label: t`Unix seconds (1796442000)` },
  { id: "unixMs", label: t`Unix milliseconds (1796442000000)` },
];

const EMPTY = {
  name: "",
  kind: "satellite" as ServerKind,
  url: "",
  maxZoom: "18",
  attribution: "",
  overlay: false,
  timeFormat: DEFAULT_LOOP.timeFormat,
  stepMinutes: String(DEFAULT_LOOP.stepMinutes),
  frames: String(DEFAULT_LOOP.frames),
  delayMinutes: String(DEFAULT_LOOP.delayMinutes),
};

export function TileServersEditor() {
  const servers = useStore(customServersStore);
  const uiLocked = useUiLocked();
  const [draft, setDraft] = useState(EMPTY);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);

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
    if (!name) return setError(t`Give the server a name.`);
    if (!Number.isInteger(maxZoom) || maxZoom < 1) return setError(t`The highest level is a whole number (e.g. 18).`);
    const looped = draft.kind === "overlayLoop";
    const [stepMinutes, frames, delayMinutes] = [draft.stepMinutes, draft.frames, draft.delayMinutes].map(Number);
    if (looped && ![stepMinutes, frames, delayMinutes].every((n) => Number.isInteger(n) && n >= 0)) {
      return setError(t`A loop's minutes and number of frames are whole numbers.`);
    }
    const server: CustomServer = {
      id: newServerId(
        name,
        servers.map((s) => s.id),
      ),
      name,
      kind: draft.kind,
      url: draft.url.trim(),
      maxZoom,
      attribution: draft.attribution.trim(),
      overlay: !isOverlayKind(draft.kind) && draft.overlay,
      ...(looped ? { loop: { timeFormat: draft.timeFormat, stepMinutes, frames, delayMinutes } } : {}),
    };
    save([...servers, server], () => {
      setDraft(EMPTY);
      setAdding(false);
    });
  };
  const kinds = serverKinds();
  const timeTag = "{time}";
  const timeSelect = (
    <select value={draft.timeFormat} onChange={(e) => setDraft({ ...draft, timeFormat: e.target.value as TimeFormat })}>
      {timeFormats().map((f) => (
        <option key={f.id} value={f.id}>
          {f.label}
        </option>
      ))}
    </select>
  );
  return (
    <div className="tile-servers">
      <p className="muted small">
        <Trans>
          Map imagery from any tile server you may use (your organization's, or one on your own network): a source of the kind of map you choose on every map,
          cached for offline use like the others, or an overlay. Make sure the server's terms allow this use.
        </Trans>
      </p>
      {servers.length > 0 && (
        <table className="custom-servers">
          <tbody>
            {servers.map((s) => {
              const level = s.maxZoom;
              return (
                <tr key={s.id}>
                  <td>
                    <b>{s.name}</b>
                    <span className="muted small"> · {kinds.find((k) => k.id === s.kind)?.label}</span>
                    {s.overlay && (
                      <span className="muted small">
                        {" "}
                        <Trans>(over satellite)</Trans>
                      </span>
                    )}
                    {s.kind === "overlayLoop" && s.loop && <LoopSummary {...s.loop} />}
                    <div className="muted small system-path-text">{s.url}</div>
                    {s.attribution && <div className="muted small">{s.attribution}</div>}
                  </td>
                  <td className="muted small">
                    <Trans>to level {level}</Trans>
                  </td>
                  <td>
                    <button disabled={busy || uiLocked} onClick={() => save(servers.filter((o) => o.id !== s.id))}>
                      <Trans>Remove</Trans>
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {!adding ? (
        <button className="tile-servers-add" disabled={uiLocked} onClick={() => setAdding(true)}>
          <Trans>Add a tile server…</Trans>
        </button>
      ) : (
        <div className="custom-server-form">
          <label className="csf-field">
            <span>
              <Trans>Name</Trans>
            </span>
            <input type="text" value={draft.name} aria-label={t`Name`} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          </label>
          <label className="csf-field" title={t`Which map menu it is listed under (its name is the source), or an overlay: in the maps' overlay menu`}>
            <span>
              <Trans context="kind of map">Kind</Trans>
            </span>
            <select value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value as ServerKind })}>
              {kinds.map((k) => (
                <option key={k.id} value={k.id}>
                  {k.label}
                </option>
              ))}
            </select>
          </label>
          <label className="csf-field csf-wide">
            <span>
              <Trans>Address</Trans>
            </span>
            <input
              type="text"
              className="system-path-text"
              placeholder="https://tiles.example.org/{z}/{x}/{y}.png"
              aria-label={t`Address`}
              spellCheck={false}
              value={draft.url}
              onChange={(e) => setDraft({ ...draft, url: e.target.value })}
            />
          </label>
          <details className="csf-wide csf-help">
            <summary className="muted small">
              <Trans>What the address may hold</Trans>
            </summary>
            <AddressHelp />
          </details>
          <label className="csf-field csf-wide">
            <span>
              <Trans>Attribution</Trans>
            </span>
            <input
              type="text"
              placeholder={t`Shown on the map, e.g. © Example Imagery`}
              aria-label={t`Attribution`}
              value={draft.attribution}
              onChange={(e) => setDraft({ ...draft, attribution: e.target.value })}
            />
          </label>
          <label className="csf-field" title={t`The highest tile level the server has; maps enlarge it beyond`}>
            <span>
              <Trans>Max level</Trans>
            </span>
            <input type="number" min={1} max={22} value={draft.maxZoom} onChange={(e) => setDraft({ ...draft, maxZoom: e.target.value })} />
          </label>
          {!isOverlayKind(draft.kind) ? (
            <label className="csf-check" title={t`A see-through layer (labels, charts) drawn over the open satellite imagery`}>
              <input type="checkbox" checked={draft.overlay} onChange={(e) => setDraft({ ...draft, overlay: e.target.checked })} />{" "}
              <Trans>Over satellite</Trans>
            </label>
          ) : (
            <span />
          )}
          {draft.kind === "overlayLoop" && (
            <div className="custom-server-loop csf-wide">
              <label title={t`How the server writes a frame's time where ${timeTag} is in the address (UTC)`}>
                <Trans>Time {timeSelect}</Trans>
              </label>
              <label title={t`Minutes between frames (frames fall on this step from midnight UTC)`}>
                <Trans>
                  Every{" "}
                  <input type="number" min={1} max={1440} value={draft.stepMinutes} onChange={(e) => setDraft({ ...draft, stepMinutes: e.target.value })} /> min
                </Trans>
              </label>
              <label title={t`How many frames the loop shows (2 to 48)`}>
                <Trans>
                  Frames <input type="number" min={2} max={48} value={draft.frames} onChange={(e) => setDraft({ ...draft, frames: e.target.value })} />
                </Trans>
              </label>
              <label title={t`How long after a frame's time the server has it: the newest frame asked for is at least this old`}>
                <Trans>
                  Delay{" "}
                  <input type="number" min={0} max={1440} value={draft.delayMinutes} onChange={(e) => setDraft({ ...draft, delayMinutes: e.target.value })} />{" "}
                  min
                </Trans>
              </label>
            </div>
          )}
          <div className="csf-wide csf-buttons">
            <button disabled={busy || uiLocked} onClick={add}>
              <Trans>Add server</Trans>
            </button>
            <button
              onClick={() => {
                setAdding(false);
                setDraft(EMPTY);
                setError(null);
              }}
            >
              <Trans>Cancel</Trans>
            </button>
          </div>
        </div>
      )}
      <div className="system-status">{error && <div className="warn">⚠ {error}</div>}</div>
    </div>
  );
}

/** " (12 frames, 5 min apart, 10 min delay)": a loop server's frames. */
function LoopSummary({ frames, stepMinutes: step, delayMinutes: delay }: { frames: number; stepMinutes: number; delayMinutes: number }) {
  return (
    <span className="muted small">
      {" "}
      <Trans>
        ({frames} frames, {step} min apart, {delay} min delay)
      </Trans>
    </span>
  );
}

/** What a tile server's address may hold (its placeholders are typed as they are). */
function AddressHelp() {
  const [z, x, y, quadkey, bbox, sub, time] = ["{z}", "{x}", "{y}", "{quadkey}", "{bbox}", "{s}", "{time}"];
  return (
    <p className="muted small">
      <Trans>
        <code>{z}</code>, <code>{x}</code> and <code>{y}</code> (or <code>{quadkey}</code>, or <code>{bbox}</code>: the tile's box in web mercator, for
        WMS-style servers); <code>{sub}</code> becomes a, b or c. An <b>Overlay (loop)</b> server has time-stamped frames: its address holds <code>{time}</code>
        , and the maps loop its last frames like the radar (kept in memory only, never cached).
      </Trans>
    </p>
  );
}
