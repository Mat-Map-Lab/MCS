// A typed position, for the Mission panel's modes (a ground station's, a survey's center). A file of
// its own: those panels are loaded when opened (WaypointTablePanel), not with each other.
import { t } from "@lingui/core/macro";
import { useEffect, useRef, useState } from "react";
import { formatPosition, parsePosition, useCoordFormat } from "../../core/coords";

/** A ground station's position (or a survey's center), in any format MCS reads (taken on Enter or blur; a bad one is
 *  marked, not taken). */
export function PositionInput(props: { name: string; title?: string; at: { lat: number; lon: number }; onSet: (lat: number, lon: number) => void }) {
  const name = props.name;
  const format = useCoordFormat();
  const shownText = formatPosition(props.at.lat, props.at.lon, 6, format);
  const [draft, setDraft] = useState<string | null>(null);
  const [bad, setBad] = useState(false);
  const cancelled = useRef(false);
  // Another position (picked, dragged): what was being typed goes.
  useEffect(() => {
    setDraft(null);
    setBad(false);
  }, [shownText]);
  const commit = () => {
    // Escape blurs before its draft is cleared: the blur that follows isn't a commit.
    if (cancelled.current) {
      cancelled.current = false;
      return;
    }
    if (draft === null) return;
    const typed = draft.trim();
    if (typed === shownText || typed === "") {
      setDraft(null);
      setBad(false);
      return;
    }
    const p = parsePosition(typed);
    if (!p) return setBad(true);
    props.onSet(p.lat, p.lon);
    setDraft(null);
    setBad(false);
  };
  return (
    <input
      type="text"
      aria-label={t`${name} position`}
      aria-invalid={bad || undefined}
      className={bad ? "invalid" : undefined}
      title={props.title ?? t`The antenna's position, in any format MCS reads (decimal degrees, degrees-minutes-seconds, UTM, MGRS); Enter sets it`}
      value={draft ?? shownText}
      onFocus={() => setDraft(shownText)}
      onChange={(e) => {
        setDraft(e.target.value);
        setBad(false);
      }}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") commit();
        if (e.key === "Escape") {
          cancelled.current = true;
          setDraft(null);
          setBad(false);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}
