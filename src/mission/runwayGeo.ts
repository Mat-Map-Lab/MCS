// A runway's geometry (mission/runways.ts): its heading, length and extended centerline, the great
// circle through its landing threshold along it. Pure; on the solver's sphere (constraints.ts), so
// a point put on the centerline here is on it there.
import { distanceM } from "../core/fields";
import type { Runway, RunwayAim, RunwayApproach } from "../core/types";
import { bearingDeg } from "./geo";
import { wrapLon } from "./greatCircle";

const R = 6371000; // as distanceM: a distance measured and put back is the same
const RAD = Math.PI / 180;

/** Where a runway is: its landing threshold and its far end. */
export type RunwayEnds = Pick<Runway, "lat" | "lon" | "endLat" | "endLon">;

/** Landing heading (° true) and length (m). */
export const runwayHeading = (r: RunwayEnds) => bearingDeg(r.lat, r.lon, r.endLat, r.endLon);
export const runwayLength = (r: RunwayEnds) => distanceM(r.lat, r.lon, r.endLat, r.endLon);

/** The point `m` meters from lat / lon on `bearing` (°; negative `m`: the other way). */
export function pointFrom(lat: number, lon: number, bearing: number, m: number): { lat: number; lon: number } {
  const p = lat * RAD;
  const b = bearing * RAD;
  const d = m / R;
  const sin = Math.sin(p) * Math.cos(d) + Math.cos(p) * Math.sin(d) * Math.cos(b);
  const dl = Math.atan2(Math.sin(b) * Math.sin(d) * Math.cos(p), Math.cos(d) - Math.sin(p) * sin);
  return { lat: Math.asin(sin) / RAD, lon: wrapLon(lon + dl / RAD) };
}

/** The point `m` meters past the threshold along the centerline (negative: before it, on the approach). */
export const onCenterline = (r: RunwayEnds, m: number) => pointFrom(r.lat, r.lon, runwayHeading(r), m);

/** How far (m) past the threshold a point is, along the runway (negative: before it, on the approach). */
export function alongRunway(r: RunwayEnds, lat: number, lon: number): number {
  const d = distanceM(r.lat, r.lon, lat, lon) / R;
  if (d === 0) return 0;
  const off = (bearingDeg(r.lat, r.lon, lat, lon) - runwayHeading(r)) * RAD;
  return R * Math.atan2(Math.sin(d) * Math.cos(off), Math.cos(d));
}

/** Which end: 0 the threshold, 1 the far end (the threshold when landing the other way). */
export type RunwayEnd = 0 | 1;
/** The end whose approach a place on the centerline is on: the nearer one. */
export const endAt = (r: RunwayEnds, lat: number, lon: number): RunwayEnd => (alongRunway(r, lat, lon) < runwayLength(r) / 2 ? 0 : 1);

/** What is set for the approach to an end. */
export const approachOf = (r: Runway, end: RunwayEnd): RunwayApproach => {
  const { angle, aim, height, heightFrame, ground } = end === 0 ? r : (r.far ?? {});
  return { angle, aim, height, heightFrame, ground };
};
/** `r` with the approach to `end` changed. */
export const withApproach = (r: Runway, end: RunwayEnd, patch: RunwayApproach): Runway =>
  end === 0 ? { ...r, ...patch } : { ...r, far: { ...approachOf(r, 1), ...patch } };

/** The aim points, as shares of the runway from the end landed over. */
export const AIM_SHARE: Record<RunwayAim, number> = { start: 0, quarter: 1 / 4, third: 1 / 3, half: 1 / 2, end: 1 };
/** How far (m) past the threshold (end 0's) the aim point of the approach to `end` is. */
export function aimAlong(r: Runway, end: RunwayEnd): number {
  const m = AIM_SHARE[approachOf(r, end).aim ?? "start"] * runwayLength(r);
  return end === 0 ? m : runwayLength(r) - m;
}
/** Where it is. */
export function aimPoint(r: Runway, end: RunwayEnd): { lat: number; lon: number } {
  const share = AIM_SHARE[approachOf(r, end).aim ?? "start"];
  if (share === end) return { lat: r.lat, lon: r.lon };
  if (share === 1 - end) return { lat: r.endLat, lon: r.endLon };
  return onCenterline(r, aimAlong(r, end));
}

/** The same runway landed on from its other end. */
export const reversed = (r: RunwayEnds): RunwayEnds => ({ lat: r.endLat, lon: r.endLon, endLat: r.lat, endLon: r.lon });

/** The approach is drawn at least this far out (m), and past the last waypoint held on it. */
const APPROACH_M = 3000;
/** Its outer end: the farthest of `held` (positions on it) with a little to spare. */
export function approachStart(r: RunwayEnds, held: readonly { lat: number; lon: number }[]): { lat: number; lon: number } {
  const out = Math.max(APPROACH_M, ...held.map((p) => -1.1 * alongRunway(r, p.lat, p.lon)));
  return onCenterline(r, -out);
}
