//! Sharing the open link: one listener hears every message on it, both ways, and may send under
//! another station's ids. Made for the GCS relay; MCS's own panels ask the [`Hub`] instead, which
//! has made the vehicle's state of the messages already.
//!
//! [`Hub`]: crate::hub::Hub

use std::sync::Arc;

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{MavMessage, PARAM_VALUE_DATA};

use crate::hub::{HubEvent, LinkSlot, current, gcs_message};

/// What the listener is told. All but [`LinkTap::closing`] may run on the link's own threads, some
/// with the Hub's locks held: they return at once, and never call the Hub.
pub trait LinkTap: Send + Sync {
    /// The vehicle side of the link sent this. Not told of a log being played.
    fn received(&self, h: &MavHeader, m: &MavMessage);
    /// This was sent to the vehicle, by MCS or through [`TapSender::send_as`].
    fn sent(&self, h: &MavHeader, m: &MavMessage);
    /// A component's whole parameter list, in its order, read without PARAM_VALUEs (MAVFTP).
    fn params_read(&self, sysid: u8, compid: u8, values: Vec<PARAM_VALUE_DATA>);
    /// The link closed: what was heard on it no longer describes a vehicle.
    fn cleared(&self);
    /// The Hub is going, its link still open: stop, and wait for threads that send through it.
    fn closing(&self);
}

/// What the listener may do ([`Hub::tap_sender`](crate::hub::Hub::tap_sender)). It doesn't keep the
/// Hub alive.
#[derive(Clone)]
pub struct TapSender {
    pub(crate) link: LinkSlot,
    pub(crate) sink: Arc<dyn Fn(HubEvent) + Send + Sync>,
}

impl TapSender {
    /// Send to the vehicle on the link open now, under the ids in `h`.
    pub fn send_as(&self, h: &MavHeader, m: &MavMessage) -> Result<(), String> {
        match current(&self.link) {
            Some(l) => l.send_as(h, m).map_err(|e| e.to_string()),
            None => Err("not connected".into()),
        }
    }

    /// A message for the user (severity as MAV_SEVERITY).
    pub fn notice(&self, severity: u8, text: String) {
        (self.sink)(gcs_message(severity, text));
    }
}
