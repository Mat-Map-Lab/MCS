// The flight track's controls, the same on the Flight Map and the 3D Flight Map: Clear track in
// the map's Tools, and how many points it keeps in its Layers panel, by the Track switch. One
// setting for both maps (see track.ts).
import { useSetting } from "../../core/settings";
import { IconClear, ToolButton } from "./MapControls";
import { DEFAULT_TRACK_LENGTH, TRACK_LENGTHS, TRACK_LENGTH_KEY, trackStore } from "./track";

/** Tools: clears every vehicle's track, on every map. */
export function ClearTrackTool() {
  return <ToolButton icon={<IconClear />} label="Clear track" title="Clear the flight track (on every map)" onClick={() => trackStore.clear()} />;
}

/** Layers: how many points the track keeps. */
export function TrackLengthField() {
  const [length, setLength] = useSetting<number>(TRACK_LENGTH_KEY, DEFAULT_TRACK_LENGTH);
  // A value saved by hand or by a newer MCS stays shown rather than jumping to another choice.
  const choices = TRACK_LENGTHS.includes(length) ? TRACK_LENGTHS : [...TRACK_LENGTHS, length].sort((a, b) => a - b);
  return (
    <div className="layers-fields">
      <span className="layers-field-label">Track length</span>
      <select
        aria-label="Track length"
        title="How many points the flight track keeps, on every map; the oldest go first"
        value={length}
        onChange={(e) => setLength(Number(e.target.value))}
      >
        {choices.map((n) => (
          <option key={n} value={n}>
            {n.toLocaleString("en-US")} points
          </option>
        ))}
      </select>
    </div>
  );
}
