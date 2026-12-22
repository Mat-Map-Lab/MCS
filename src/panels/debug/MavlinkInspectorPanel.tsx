// "MAVLink Inspector" panel (Debug column of the add-panel menu): every message type on the link,
// per sending component, with its rate and bandwidth; click one to see its latest field values.
// Rust keeps the messages (mcs-vehicle inspector.rs); this polls it while the panel is open.
import { type MutableRefObject, useEffect, useMemo, useRef, useState } from "react";
import { plural, t } from "@lingui/core/macro";
import { Plural, Trans } from "@lingui/react/macro";
import { api } from "../../core/api";
import { useSetting } from "../../core/settings";
import type { InspectorComponent, InspectorKey, InspectorMessage, InspectorSnapshot } from "../../core/types";

const POLL_MS = 250;
/** Not seen for this long: shown dimmed, with its age instead of a rate. */
const STALE_MS = 3000;
/** Values longer than this take a whole row of the field grid. */
const WIDE_VALUE = 22;

const keyText = (k: InspectorKey) => `${k.sysid}/${k.compid}/${k.id}`;
const compText = (c: { sysid: number; compid: number }) => `${c.sysid}/${c.compid}`;

export function rateText(hz: number): string {
  return hz >= 100 ? hz.toFixed(0) : hz.toFixed(1);
}

export function bytesText(bps: number): string {
  return bps >= 1000 ? `${(bps / 1000).toFixed(1)} kB/s` : `${Math.round(bps)} B/s`;
}

export function ageText(ms: number): string {
  const s = ms / 1000;
  if (s < 60) {
    const secs = s.toFixed(0);
    return t`${secs} s ago`;
  }
  if (s < 3600) {
    const mins = (s / 60).toFixed(0);
    return t`${mins} min ago`;
  }
  const hours = (s / 3600).toFixed(0);
  return t`${hours} h ago`;
}

function componentTitle(c: InspectorComponent): string {
  if (c.ours) return t`MCS (sent)`;
  const { sysid, compid, component } = c;
  const parts = [t`System ${sysid}`, component ? t`${component} (comp ${compid})` : t`Comp ${compid}`];
  if (c.mavType) parts.push(c.mavType);
  return parts.join(" · ");
}

/** Poll the inspector while mounted; `open` is read on each poll (no restart when it changes). */
function useInspector(open: Set<string>, all: MutableRefObject<InspectorMessage[]>) {
  const [snap, setSnap] = useState<InspectorSnapshot>({ components: [], messages: [] });
  const openRef = useRef(open);
  openRef.current = open;
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      const keys = all.current.filter((m) => openRef.current.has(keyText(m.key))).map((m) => m.key);
      try {
        const s = await api.mavlinkInspector(keys);
        if (alive) setSnap(s);
      } catch {
        /* not running under Tauri (tests) or the command failed: keep what we have */
      }
      if (alive) timer = setTimeout(poll, POLL_MS);
    };
    poll();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [all]);
  return snap;
}

export function MavlinkInspectorPanel() {
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  const [folded, setFolded] = useState<Set<string>>(() => new Set());
  const [filter, setFilter] = useState("");
  const [showGcs, setShowGcs] = useSetting<boolean>("debug.inspector.gcs", false);
  const all = useRef<InspectorMessage[]>([]);
  const snap = useInspector(open, all);
  all.current = snap.messages;

  const toggle = (set: Set<string>, id: string) => {
    const next = new Set(set);
    if (!next.delete(id)) next.add(id);
    return next;
  };

  const groups = useMemo(() => {
    const f = filter.trim().toLowerCase();
    const matches = (m: InspectorMessage) => !f || m.name.toLowerCase().includes(f) || String(m.key.id) === f;
    return snap.components
      .filter((c) => showGcs || !c.gcs)
      .map((c) => {
        const msgs = snap.messages.filter((m) => m.key.sysid === c.sysid && m.key.compid === c.compid);
        return {
          comp: c,
          messages: msgs.filter(matches),
          bytesPerSec: msgs.reduce((sum, m) => sum + m.bytesPerSec, 0),
        };
      })
      .filter((g) => g.messages.length > 0);
  }, [snap, filter, showGcs]);

  const hiddenGcs = showGcs ? 0 : snap.components.filter((c) => c.gcs).length;
  const shownTypes = groups.reduce((n, g) => n + g.messages.length, 0);
  const totalBps = groups.reduce((n, g) => n + g.bytesPerSec, 0);

  return (
    <div className="inspector">
      <div className="panel-toolbar">
        <input className="inspector-filter" placeholder={t`Filter by name or id…`} value={filter} onChange={(e) => setFilter(e.target.value)} />
        <label title={t`Messages from ground stations: what MCS sends, and any other GCS on the link`}>
          <input type="checkbox" checked={showGcs} onChange={(e) => setShowGcs(e.target.checked)} /> <Trans>GCS traffic</Trans>
        </label>
        <button onClick={() => setOpen(new Set())} disabled={open.size === 0} title={t`Close every open message`}>
          <Trans>Collapse all</Trans>
        </button>
        <span
          className="inspector-summary muted small"
          title={hiddenGcs ? plural(hiddenGcs, { one: "# ground station component hidden", other: "# ground station components hidden" }) : undefined}
        >
          <Plural value={shownTypes} one="# type" other="# types" /> · {bytesText(totalBps)}
        </span>
      </div>
      <div className="inspector-body">
        {groups.length === 0 ? (
          <div className="panel-empty">
            {snap.messages.length
              ? t`No messages match.`
              : t`No MAVLink messages yet. Connect to a vehicle: every message type it sends is listed here with its rate; click one to see its values.`}
          </div>
        ) : (
          groups.map(({ comp, messages, bytesPerSec }) => {
            const cid = compText(comp);
            const isFolded = folded.has(cid);
            return (
              <section key={cid} className="inspector-comp">
                <div className="inspector-comp-head" onClick={() => setFolded(toggle(folded, cid))}>
                  <span className="inspector-caret">{isFolded ? "▸" : "▾"}</span>
                  <span className="inspector-comp-title">{componentTitle(comp)}</span>
                  <span className="muted small">
                    {messages.length} · {bytesText(bytesPerSec)}
                  </span>
                </div>
                {!isFolded && (
                  <>
                    <div className="inspector-row inspector-colhead muted small">
                      <span />
                      <span>
                        <Trans>Message</Trans>
                      </span>
                      <span>
                        <Trans context="message id column">ID</Trans>
                      </span>
                      <span>Hz</span>
                      <span>
                        <Trans>Bandwidth</Trans>
                      </span>
                    </div>
                    {messages.map((m) => (
                      <MessageRow key={keyText(m.key)} m={m} isOpen={open.has(keyText(m.key))} onToggle={() => setOpen(toggle(open, keyText(m.key)))} />
                    ))}
                  </>
                )}
              </section>
            );
          })
        )}
      </div>
    </div>
  );
}

function MessageRow({ m, isOpen, onToggle }: { m: InspectorMessage; isOpen: boolean; onToggle: () => void }) {
  const stale = m.ageMs > STALE_MS;
  const count = m.count;
  const age = ageText(m.ageMs);
  return (
    <>
      <div
        className={`inspector-row inspector-msg${stale ? " stale" : ""}${isOpen ? " open" : ""}`}
        onClick={onToggle}
        title={t`${count} received · last ${age}`}
      >
        <span className="inspector-caret">{isOpen ? "▾" : "▸"}</span>
        <span className="inspector-name">{m.name}</span>
        <span className="inspector-num muted">#{m.key.id}</span>
        <span className="inspector-num">{stale ? ageText(m.ageMs) : rateText(m.rateHz)}</span>
        <span className="inspector-num muted">{stale ? "" : bytesText(m.bytesPerSec)}</span>
      </div>
      {isOpen && (
        <div className="inspector-fields">
          {m.fields === null ? (
            <span className="muted small">…</span>
          ) : m.fields.length === 0 ? (
            <span className="muted small">
              <Trans>No fields</Trans>
            </span>
          ) : (
            m.fields.map((f) => (
              <div key={f.name} className={`inspector-field${f.value.length > WIDE_VALUE ? " wide" : ""}`}>
                <span className="inspector-field-name">{f.name}</span>
                <span className="inspector-field-value">{f.value}</span>
              </div>
            ))
          )}
        </div>
      )}
    </>
  );
}
