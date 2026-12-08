// Place search in the web planner (the maps' "Jump to…"), as the desktop app does it in Rust
// (crates/mcs-map/src/places.rs): OpenStreetMap's Nominatim, which lets web pages read it.
// Its usage policy: at most one request a second, results cached, no searches as the user types
// (the UI searches only when asked); a browser can't set the User-Agent, so the page's address
// (Referer) says who asks. The attribution is shown with the results (JumpTo.tsx).
import type { Place } from "../core/generated";

const BASE = "https://nominatim.openstreetmap.org";
const MIN_INTERVAL_MS = 1000;
const LIMIT = 8;
const CACHE_SIZE = 64;
/** A search that hasn't answered by then fails (the request and reading its answer), so a stalled
 *  one can't hold up the searches queued behind it. */
const TIMEOUT_MS = 10_000;

const cache = new Map<string, Place[]>();
/** The last request: the next one starts at least a second after it. */
let last: Promise<unknown> = Promise.resolve();
let lastAt = 0;

interface Raw {
  display_name?: unknown;
  lat?: unknown;
  lon?: unknown;
  boundingbox?: unknown;
}

/** Nominatim's answer (`format=jsonv2`, numbers as strings); results it can't read are left out. */
export function parseResults(raw: unknown): Place[] {
  if (!Array.isArray(raw)) throw "The place search answered something MCS can't read";
  return (raw as Raw[]).flatMap((r) => {
    const lat = Number(r.lat), lon = Number(r.lon);
    if (typeof r.display_name !== "string" || typeof r.lat !== "string" || typeof r.lon !== "string") return [];
    if (!Number.isFinite(lat) || !Number.isFinite(lon) || Math.abs(lat) > 90 || Math.abs(lon) > 180) return [];
    let bounds: Place["bounds"] = null;
    if (Array.isArray(r.boundingbox) && r.boundingbox.length === 4) {
      const [s, n, w, e] = r.boundingbox.map(Number);
      if ([s, n, w, e].every(Number.isFinite) && s < n && w < e) bounds = [s, w, n, e];
    }
    return [{ name: r.display_name, lat, lon, bounds }];
  });
}

export async function placeSearch(query: string): Promise<Place[]> {
  const q = query.trim().split(/\s+/).join(" ");
  if (!q) return [];
  const key = q.toLowerCase();
  const hit = cache.get(key);
  if (hit) return hit;
  if (!navigator.onLine) throw "Place search needs the internet";
  const run = last.then(async () => {
    const wait = lastAt + MIN_INTERVAL_MS - Date.now();
    if (wait > 0) await new Promise((r) => setTimeout(r, wait));
    lastAt = Date.now();
    const url = `${BASE}/search?${new URLSearchParams({ q, format: "jsonv2", limit: String(LIMIT) })}`;
    const signal = AbortSignal.timeout(TIMEOUT_MS); // also ends reading the body
    let resp: Response;
    try {
      resp = await fetch(url, { headers: { "Accept-Language": "en" }, signal });
    } catch {
      throw "The place search service couldn't be reached (no internet?)";
    }
    if (resp.status === 403 || resp.status === 429) throw "The place search service refused (too many searches): try again in a minute";
    if (!resp.ok) throw `The place search service answered with an error (HTTP ${resp.status})`;
    let body: unknown;
    try {
      body = await resp.json();
    } catch {
      throw signal.aborted ? "The place search service didn't answer in time" : "The place search answered something MCS can't read";
    }
    return parseResults(body);
  });
  last = run.catch(() => {});
  const found = await run;
  if (cache.size >= CACHE_SIZE) cache.clear();
  cache.set(key, found);
  return found;
}
