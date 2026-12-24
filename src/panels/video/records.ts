// What `video_take` brings: the records of crates/mcs-video/src/session.rs, little-endian:
// kind u8, key u8, 0 u16, length u32, time f64 (µs), then `length` bytes.
import type { VideoConfig, VideoEnd, WebStreamKind } from "../../core/types";

export type VideoRecord =
  | { kind: "config"; config: VideoConfig }
  | { kind: "frame"; key: boolean; timeUs: number; data: Uint8Array<ArrayBuffer> }
  /** The WebView plays this one itself. */
  | { kind: "play"; stream: WebStreamKind }
  | { kind: "end"; end: VideoEnd };

const HEAD = 16;

export function readRecords(buffer: ArrayBuffer): VideoRecord[] {
  const view = new DataView(buffer);
  const out: VideoRecord[] = [];
  for (let at = 0; at + HEAD <= buffer.byteLength;) {
    const length = view.getUint32(at + 4, true);
    const data = new Uint8Array(buffer, at + HEAD, length);
    const json = () => JSON.parse(new TextDecoder().decode(data));
    switch (view.getUint8(at)) {
      case 1:
        out.push({ kind: "config", config: json() });
        break;
      case 2:
        out.push({ kind: "frame", key: view.getUint8(at + 1) === 1, timeUs: view.getFloat64(at + 8, true), data });
        break;
      case 3:
        out.push({ kind: "play", stream: json() });
        break;
      case 4:
        out.push({ kind: "end", end: json() });
        break;
    }
    at += HEAD + length;
  }
  return out;
}
