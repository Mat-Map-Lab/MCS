//! Sending commands to the vehicle: every one goes out on a thread of its own.

use std::sync::Arc;

use mcs_vehicle::hub::Hub;

use crate::messages::Inbox;
use crate::transfer::Transfer;

/// Sends commands and says in Messages what was sent, or why not.
#[derive(Clone)]
pub struct Commands {
    pub hub: Arc<Hub>,
    pub inbox: Inbox,
    /// Held by whatever talks the mission protocol: one at a time.
    pub transfer: Transfer,
}

impl Commands {
    /// Send on a thread of its own, and say in Messages what came of it.
    pub fn run(&self, what: impl Into<String>, send: impl FnOnce(&Hub) -> Result<(), String> + Send + 'static) {
        let (me, what) = (self.clone(), what.into());
        let failed = (self.inbox.clone(), what.clone());
        let spawned = mcs_platform::spawn("command", move || match send(&me.hub) {
            Ok(()) => me.inbox.say(6, format!("Sent: {what}")),
            Err(e) => me.inbox.say(3, format!("{what} failed: {e}")),
        });
        if let Err(e) = spawned {
            failed.0.say(3, format!("{} failed: {e}", failed.1));
        }
    }
}
