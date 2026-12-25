//! DroneCAN (formerly UAVCAN v0): MCS as a node on a vehicle's CAN bus, for VEHICLE > DroneCAN.
//!
//! - [`dsdl`]: the official DroneCAN type definitions (embedded from `dsdl/`), parsed at run time;
//!   signatures computed from them.
//! - [`codec`]: a DSDL value to and from a transfer's bytes.
//! - [`transfer`]: CAN ids, frames, multi-frame transfers.
//! - [`iface`]: the ways to the bus: SLCAN serial, MAVLink CAN forwarding (CAN1 / CAN2), UDP
//!   multicast.
//! - [`session`]: the node: node table, inspector, debug log, DNA server, file server,
//!   parameters, restart.
//! - [`update`]: firmware images, published firmware, the update.
//! - [`passthrough`]: GPS passthroughs to a TCP port (Here3 RTCM, Here3+/4 tunnel).
//! - [`fake`]: a fake node for tests.

#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod codec;
pub mod dsdl;
pub mod fake;
pub mod iface;
pub mod passthrough;
pub mod session;
pub mod transfer;
pub mod update;
