// The flight track's controls, the same on the Flight Map and the 3D Flight Map: clear it, and how
// many points it keeps. One setting for both maps (see track.ts).
import { useSetting } from "../../core/settings";
import { DEFAULT_TRACK_LENGTH, TRACK_LENGTHS, TRACK_LENGTH_KEY, trackStore } from "./track";

export function TrackControls() {
  const [length, setLength] = useSetting<number>(TRACK_LENGTH_KEY, DEFAULT_TRACK_LENGTH);
  // A value saved by hand or by a newer MCS stays shown rather than jumping to another choice.
  const choices = TRACK_LENGTHS.includes(length) ? TRACK_LENGTHS : [...TRACK_LENGTHS, length].sort((a, b) => a - b);
  return (
    <>
      <button onClick={() => trackStore.clear()} title="Clear the flight track (on every map)">
        Clear track
      </button>
      <label title="How many points the flight track keeps, on every map; the oldest go first">
        Track{" "}
        <select aria-label="Track length" value={length} onChange={(e) => setLength(Number(e.target.value))}>
          {choices.map((n) => (
            <option key={n} value={n}>
              {n.toLocaleString("en-US")} pts
            </option>
          ))}
        </select>
      </label>
    </>
  );
}
