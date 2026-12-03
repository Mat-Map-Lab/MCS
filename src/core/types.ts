// The types the Rust side sends and takes (Tauri commands and events). They are GENERATED from
// the Rust structs (src/core/generated, `npm run check:contract -- --write`): change the Rust
// type, never these. Rules: .agents/skills/mcs-contract/SKILL.md. Only UI-side helpers are
// written here by hand.

export type { Catalogue } from "./generated/Catalogue";
export type { ChartStatus } from "./generated/ChartStatus";
export type { Choice } from "./generated/Choice";
export type { CommandAck } from "./generated/CommandAck";
export type { CommandDef } from "./generated/CommandDef";
export type { DataDirInfo } from "./generated/DataDirInfo";
export type { EkfStatus } from "./generated/EkfStatus";
export type { FieldDef } from "./generated/FieldDef";
export type { Firmware } from "./generated/Firmware";
export type { Home } from "./generated/Home";
export type { LinkConfig } from "./generated/LinkConfig";
export type { LinkStatus } from "./generated/LinkStatus";
export type { MetaSet } from "./generated/MetaSet";
export type { Mission } from "./generated/Mission";
export type { MissionItem } from "./generated/MissionItem";
export type { MissionKind } from "./generated/MissionKind";
export type { ModeInfo } from "./generated/ModeInfo";
export type { Param } from "./generated/Param";
export type { ParamMap } from "./generated/ParamMap";
export type { ParamMeta } from "./generated/ParamMeta";
export type { ParamProgress } from "./generated/ParamProgress";
export type { ParamSet } from "./generated/ParamSet";
export type { ParamSource } from "./generated/ParamSource";
export type { PortInfo } from "./generated/PortInfo";
export type { RadioStatus } from "./generated/RadioStatus";
export type { Shape } from "./generated/Shape";
export type { SitlChannel } from "./generated/SitlChannel";
export type { SitlEvent } from "./generated/SitlEvent";
export type { SitlOptions } from "./generated/SitlOptions";
export type { SitlStatus } from "./generated/SitlStatus";
export type { SitlVehicle } from "./generated/SitlVehicle";
export type { Snapshot } from "./generated/Snapshot";
export type { StatusText } from "./generated/StatusText";
export type { TerrainAt } from "./generated/TerrainAt";
export type { TerrainStatus } from "./generated/TerrainStatus";
export type { TransferOp } from "./generated/TransferOp";
export type { TransferProgress } from "./generated/TransferProgress";
export type { VehicleClass } from "./generated/VehicleClass";
export type { VehicleFound } from "./generated/VehicleFound";
export type { VehicleState } from "./generated/VehicleState";
export type { Vibration } from "./generated/Vibration";
export type { Wind } from "./generated/Wind";

import type { Shape } from "./generated/Shape";

/** [latitude, longitude] in degrees. */
export type LatLon = [number, number];
/** A shape from a Google Earth .kml / .kmz file (crates/mcs-core/src/kml.rs). */
export type KmlShape = Shape;
