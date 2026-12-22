// The two setup screens' shared frame: VEHICLE (VehicleView: the aircraft) and SETTINGS
// (SystemView: this program, on this PC). Pages in named groups on the left, the chosen one on the
// right. Each screen says at the top of its list what it changes and has its own color, so the two
// are never mistaken for each other. The list scrolls by itself and never moves the top bar
// (issue #200). Find is REVIEW's search (core/fuzzy.ts).
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { searchItems } from "../core/fuzzy";
import type { PageStatus } from "../vehicle/setupStatus";
import { onThePc } from "../core/platform";
import { NotInDemoTag, OnThePcTag, notInDemoTitle } from "./NotInDemo";
import { PanelErrorBoundary } from "./PanelErrorBoundary";
import "./setupScreen.css";

export interface SetupPage {
  id: string;
  label: string;
  /** Its tooltip, searched too; shown above the page unless the page has its own title. */
  description: string;
  /** More words Find looks for (what is on the page). */
  keywords?: string;
  page: () => ReactNode;
  /** The page shows its own title and introduction. */
  ownTitle?: boolean;
  /** The web demo's mark; `closed`: listed, not opened. */
  notInDemo?: boolean;
  /** The mark in a web browser showing a PC's MCS: set on that PC (core/platform.ts REMOTE). */
  onThePc?: boolean;
  closed?: boolean;
}

export interface SetupGroup {
  label: string;
  pages: SetupPage[];
}

export const STATUS_MARK = { ok: "✓", warn: "⚠", off: "–" } as const;

export function SetupScreen(props: {
  kind: "vehicle" | "mcs";
  title: string;
  /** What this screen changes: the connected vehicle, or MCS on this PC. */
  subject: string;
  groups: SetupGroup[];
  /** The chosen page's id; one that isn't there (or is closed) shows the first page. */
  current: string;
  onSelect: (id: string) => void;
  status?: (id: string) => PageStatus | null;
}) {
  const { groups, status } = props;
  const [find, setFind] = useState("");
  const all = useMemo(() => groups.flatMap((g) => g.pages.map((p) => ({ p, group: g.label }))), [groups]);
  const open = all.filter((x) => !x.p.closed);
  const page = (open.find((x) => x.p.id === props.current) ?? open[0]).p;
  const Page = page.page;
  const hits = useMemo(
    () =>
      find.trim()
        ? searchItems(all, find, ({ p, group }) => ({ name: p.label, id: `${group}.${p.label}`, doc: `${p.description} ${p.keywords ?? ""}` }))
        : null,
    [all, find],
  );
  const select = (id: string) => {
    props.onSelect(id);
    setFind("");
  };

  // The chosen page's row is in view (chosen from a link elsewhere, or after a search).
  const listRef = useRef<HTMLDivElement>(null);
  const searching = hits !== null;
  useEffect(() => {
    if (!searching) listRef.current?.querySelector(".layout-nav-item.active")?.scrollIntoView?.({ block: "nearest" });
  }, [page.id, searching]);

  const row = (p: SetupPage) => {
    const s = status?.(p.id) ?? null;
    return (
      <button
        key={p.id}
        className={`layout-nav-item ${p.id === page.id ? "active" : ""}`}
        aria-current={p.id === page.id ? "page" : undefined}
        disabled={p.closed}
        title={p.closed ? (p.onThePc ? onThePc() : notInDemoTitle()) : s ? `${p.description}\n${s.text}` : p.description}
        onClick={() => select(p.id)}
      >
        <span className="setup-nav-row">
          <span className="layout-nav-label">{p.label}</span>
          {s && (
            <span className={`setup-nav-status ${s.level}`} role="img" aria-label={s.text}>
              {STATUS_MARK[s.level]}
            </span>
          )}
        </span>
        {p.notInDemo && <NotInDemoTag />}
        {p.onThePc && <OnThePcTag />}
      </button>
    );
  };

  const now = status?.(page.id) ?? null;
  const screenTitle = props.title;
  return (
    <div className={`layout-screen setup-screen ${props.kind}`}>
      <nav className="layout-nav setup-nav" aria-label={props.title}>
        <div className="setup-nav-head">
          <div className="layout-nav-title">{props.title}</div>
          <div className="setup-nav-subject">{props.subject}</div>
          {all.length > 1 && (
            <input
              type="search"
              placeholder={t`Find a page…`}
              aria-label={t`Find a page in ${screenTitle}`}
              value={find}
              onChange={(e) => setFind(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setFind("");
                const best = hits?.find((h) => !h.p.closed);
                if (e.key === "Enter" && best) select(best.p.id);
              }}
            />
          )}
        </div>
        <div className="setup-nav-list" ref={listRef}>
          {hits
            ? hits.map((h) => row(h.p))
            : groups.map((g) => (
                <div key={g.label} role="group" aria-label={g.label}>
                  <div className="setup-nav-group-title">{g.label}</div>
                  {g.pages.map(row)}
                </div>
              ))}
          {hits?.length === 0 && (
            <div className="layout-nav-desc setup-nav-none">
              <Trans>No page matches.</Trans>
            </div>
          )}
        </div>
      </nav>
      <section className="setup-main">
        {!page.ownTitle && (
          <header className="setup-page-head">
            <h2>{page.label}</h2>
            <span className="muted small">{page.description}</span>
            {now && (
              <span className={`setup-nav-status ${now.level}`}>
                {STATUS_MARK[now.level]} {now.text}
              </span>
            )}
          </header>
        )}
        <div className="layout-body">
          <PanelErrorBoundary name={page.label} key={page.id}>
            <Page />
          </PanelErrorBoundary>
        </div>
      </section>
    </div>
  );
}
