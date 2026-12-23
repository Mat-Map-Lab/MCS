// The flight track's controls, the same on the Flight Map and the 3D Flight Map: Clear track in
// the map's Tools and right-click menu, and how many points it keeps at the right of the Track switch in Layers. One
// setting for both maps (see track.ts).
import { t } from "@lingui/core/macro";
import { useSetting } from "../../core/settings";
import { MenuItem } from "../../shell/ContextMenu";
import { IconClear, ToolButton } from "./MapControls";
import { DEFAULT_TRACK_LENGTH, TRACK_LENGTHS, TRACK_LENGTH_KEY, normalTrackLength, trackStore } from "./track";

/** Tools: clears every vehicle's track, on every map. */
export function ClearTrackTool() {
  return <ToolButton icon={<IconClear />} label={t`Clear track`} title={t`Clear the flight track (on every map)`} onClick={() => trackStore.clear()} />;
}

/** The same in a map's right-click menu; `done` closes it. */
export function ClearTrackMenuItem({ done }: { done: () => void }) {
  return (
    <MenuItem
      title={t`Clear the flight track (on every map)`}
      onClick={() => {
        trackStore.clear();
        done();
      }}
    >
      {t`Clear track`}
    </MenuItem>
  );
}

/** Layers, on the Track switch's row: how many points the track keeps. */
export function TrackLengthOption() {
  const [saved, setLength] = useSetting<unknown>(TRACK_LENGTH_KEY, DEFAULT_TRACK_LENGTH);
  // The length as used (track.ts); one saved by hand or by a newer MCS that isn't a choice stays
  // shown rather than jumping to another.
  const length = normalTrackLength(saved);
  const choices = TRACK_LENGTHS.includes(length) ? TRACK_LENGTHS : [...TRACK_LENGTHS, length].sort((a, b) => a - b);
  return (
    <select
      aria-label={t`Track length`}
      title={t`How many points the flight track keeps, on every map; the oldest go first`}
      value={length}
      onChange={(e) => setLength(Number(e.target.value))}
    >
      {choices.map((n) => {
        const count = n.toLocaleString("en-US");
        return (
          <option key={n} value={n}>
            {t({ message: `${count} pts`, comment: "track length: number of points" })}
          </option>
        );
      })}
    </select>
  );
}
