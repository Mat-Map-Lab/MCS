// The types the Rust side sends and takes (Tauri commands and events). They are GENERATED from
// the Rust structs (src/core/generated, `npm run check:contract -- --write`): change the Rust
// type, never these. Rules: .agents/skills/mcs-contract/SKILL.md. Only UI-side helpers are
// written here by hand.

export type * from "./generated";

import type { Shape } from "./generated/Shape";

/** [latitude, longitude] in degrees. */
export type LatLon = [number, number];
/** A shape from a Google Earth .kml / .kmz file (crates/mcs-vehicle/src/kml.rs). */
export type KmlShape = Shape;
