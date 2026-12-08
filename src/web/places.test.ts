// The web planner's place search (places.ts): Nominatim's answer read as the desktop app reads it
// (crates/mcs-map/src/places.rs), one request a second, searches remembered.
import { afterEach, describe, expect, it, vi } from "vitest";

const ANSWER = [
  { lat: "41.8755616", lon: "-87.6244212", display_name: "Chicago, Illinois", boundingbox: ["41.6443350", "42.0230600", "-87.9401140", "-87.5240900"] },
  { lat: "bad", lon: "1", display_name: "unreadable" },
  { lat: "10.5", lon: "20.25", display_name: "A point", boundingbox: ["10.5", "10.5", "20.25", "20.25"] },
];

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe("web place search", () => {
  it("reads Nominatim's results", async () => {
    vi.resetModules();
    const { parseResults } = await import("./places");
    expect(parseResults(ANSWER)).toEqual([
      { name: "Chicago, Illinois", lat: 41.8755616, lon: -87.6244212, bounds: [41.644335, -87.940114, 42.02306, -87.52409] },
      { name: "A point", lat: 10.5, lon: 20.25, bounds: null },
    ]);
    expect(() => parseResults({ error: "x" })).toThrow();
  });

  it("asks once a second and remembers", async () => {
    vi.resetModules();
    const asked: { url: string; at: number }[] = [];
    vi.stubGlobal("fetch", async (url: string) => {
      asked.push({ url, at: Date.now() });
      return new Response(JSON.stringify(ANSWER), { status: 200 });
    });
    const { placeSearch } = await import("./places");
    expect(await placeSearch("  ")).toEqual([]);
    expect((await placeSearch(" Chicago  IL ")).length).toBe(2);
    expect(asked[0].url).toBe("https://nominatim.openstreetmap.org/search?q=Chicago+IL&format=jsonv2&limit=8");
    await placeSearch("chicago il"); // remembered
    expect(asked.length).toBe(1);
    await placeSearch("Paris");
    expect(asked.length).toBe(2);
    expect(asked[1].at - asked[0].at).toBeGreaterThanOrEqual(990);
  });

  it("explains a refusal", async () => {
    vi.resetModules();
    vi.stubGlobal("fetch", async () => new Response("", { status: 429 }));
    const { placeSearch } = await import("./places");
    await expect(placeSearch("Chicago")).rejects.toMatch(/too many/);
  });
});
