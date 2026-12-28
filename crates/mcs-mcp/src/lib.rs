//! Mission planning for AI assistants, over the Model Context Protocol (MCP).
//!
//! An assistant starts the `mcs-mcp` program and calls its tools. Each call names its mission: a
//! `.mission` file, or `live`, the one open in a running MCS. The same code ([`ops`]) changes both:
//!
//! * `rpc`: the protocol, on stdin and stdout; `tools`: what is offered, as the assistant reads it;
//! * `files`: a call on a file reads it, changes it and writes it whole;
//! * `live`: a call on `live` goes to MCS, which does it in its own plan, on its UI thread, as one
//!   undo step. Only while the user has turned that on, only from this PC.
//!
//! Nothing here talks to a vehicle: what is planned reaches one only when the user writes it.

// In a browser std panics on the clock: this one doesn't. (There is no endpoint there.)
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

use serde_json::{Map, Value};

pub mod files;
pub mod live;
pub mod ops;
pub mod rpc;
pub mod tools;
mod view;

/// Set a field of a JSON object. Unlike `object[key] = value` it never panics.
fn put(object: &mut Value, key: &str, value: Value) {
    if object.is_null() {
        *object = Value::Object(Map::new());
    }
    if let Some(fields) = object.as_object_mut() {
        fields.insert(key.into(), value);
    }
}

/// The mission a call names when it means the one open in MCS.
pub const LIVE: &str = "live";
