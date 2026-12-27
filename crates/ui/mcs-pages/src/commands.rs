//! Sending commands to the vehicle: every one goes out on a thread of its own.

use mcs_ui::tr;
use std::sync::Arc;

use mcs_vehicle::hub::Hub;

use crate::messages::Inbox;
use crate::transfer::Transfer;

/// Why a button is off in a browser that may only watch.
pub const WATCHES: &str = "Monitor only: MCS on the PC lets this browser watch, not command.";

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
        self.run_async(what, move |hub| async move { send(&hub) });
    }

    /// The same for what waits for the vehicle's answer (`mcs_vehicle::wait`).
    pub fn run_async<F>(&self, what: impl Into<String>, send: impl FnOnce(Arc<Hub>) -> F + Send + 'static)
    where
        F: Future<Output = Result<(), String>> + 'static,
    {
        let (me, what) = (self.clone(), what.into());
        let failed = (self.inbox.clone(), what.clone());
        let spawned = mcs_platform::go("command", move || async move {
            match send(me.hub.clone()).await {
                Ok(()) => me.inbox.say(6, tr!("Sent: {what}", what)),
                Err(e) => me.inbox.say(3, tr!("{what} failed: {error}", what, error = e)),
            }
        });
        if let Err(e) = spawned {
            failed.0.say(3, tr!("{what} failed: {error}", what = failed.1, error = e));
        }
    }
}
