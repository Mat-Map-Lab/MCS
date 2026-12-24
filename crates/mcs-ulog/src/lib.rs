//! MCS ULog: PX4's onboard logs (`.ulg`), read for the REVIEW screen and playback.
//!
//! [`log`] reads a whole file once into an index (where each message is, and its time); a
//! field's values are decoded from the file's bytes when first asked for and kept. It answers
//! with the types `mcs_dataflash` has for ArduPilot's logs, so REVIEW shows both alike.
//! No vehicle, map or UI knowledge: the app names flight modes and commands and draws the result.
//!
//! The format: <https://docs.px4.io/main/en/dev_log/ulog_file_format.html>. What a topic's fields
//! mean: PX4's message definitions, <https://docs.px4.io/main/en/msg_docs/>.

pub mod log;
#[doc(hidden)]
pub mod synth;

pub use log::{Log, Record, is_ulog};
