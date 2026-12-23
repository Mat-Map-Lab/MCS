import { describe, expect, it } from "vitest";
import { readFetched } from "./hlsLoader";
import { readRecords } from "./records";
import { sourceName, toOpen, withDefaults } from "./source";

describe("what Rust sends the Video panel", () => {
  it("records, one after another", () => {
    const json = new TextEncoder().encode('{"codec":"avc1.42001e","description":[1,2]}');
    const buffer = new ArrayBuffer(16 + json.length + 16 + 3);
    const view = new DataView(buffer);
    view.setUint8(0, 1);
    view.setUint32(4, json.length, true);
    new Uint8Array(buffer, 16).set(json);
    const at = 16 + json.length;
    view.setUint8(at, 2);
    view.setUint8(at + 1, 1);
    view.setUint32(at + 4, 3, true);
    view.setFloat64(at + 8, 33_333, true);
    new Uint8Array(buffer, at + 16).set([7, 8, 9]);
    expect(readRecords(buffer)).toEqual([
      { kind: "config", config: { codec: "avc1.42001e", description: [1, 2] } },
      { kind: "frame", key: true, timeUs: 33_333, data: new Uint8Array([7, 8, 9]) },
    ]);
    expect(readRecords(new ArrayBuffer(0))).toEqual([]);
  });

  it("an HLS answer: its address, then its bytes", () => {
    const head = new TextEncoder().encode('{"url":"http://a/b"}');
    const answer = new Uint8Array(4 + head.length + 2);
    new DataView(answer.buffer).setUint32(0, head.length, true);
    answer.set(head, 4);
    answer.set([5, 6], 4 + head.length);
    const { url, data } = readFetched(answer.buffer);
    expect(url).toBe("http://a/b");
    expect([...new Uint8Array(data)]).toEqual([5, 6]);
  });
});

describe("the Video panel's source", () => {
  it("an address without a scheme gets its kind's; the name never shows a login or a key", () => {
    const s = withDefaults({ kind: "web", web: { url: "me:pw@cam.local/v.m3u8?key=K", username: "", password: "", stream: null } });
    expect(toOpen(s)).toMatchObject({ kind: "web", address: { url: "http://me:pw@cam.local/v.m3u8?key=K" } });
    expect(sourceName(s)).toBe("cam.local/v.m3u8");
  });
});
