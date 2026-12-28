//! SETTINGS > General: the connection, this GCS's id, and keeping Windows awake (src/system/
//! AutoReconnectSetting.tsx, GcsSysidSetting.tsx, KeepAwakeSetting.tsx).

use mcs_ui::tr;
use std::sync::Arc;

use eframe::egui::Ui;
use mcs_vehicle::hub::Hub;
use mcs_vehicle::reconnect::{self, Timing};

use super::Cx;
use crate::keep_awake::{self, KEEP_AWAKE};
use crate::platform;
use crate::settings::Key;
use crate::setup_screen::{Level, check, note, section, status};
use crate::{gcs_id, spoken};

pub const AUTO_RECONNECT: Key<bool> = Key::new("conn.autoReconnect", || true);

/// The saved choices, before the first link is opened.
pub fn start(hub: &Arc<Hub>) {
    gcs_id::apply_saved();
    if !platform::DESKTOP {
        return;
    }
    hub.set_auto_reconnect(AUTO_RECONNECT.get());
    reconnect::start(hub, Timing::default());
    keep_awake::start(hub);
    spoken::start(hub);
}

/// They changed (a profile). Returns what waits for the next start: a vehicle that counts the old
/// id's heartbeats would take MCS for lost.
pub fn reload(hub: &Hub) -> Option<&'static str> {
    hub.set_auto_reconnect(AUTO_RECONNECT.get());
    if !hub.is_connected() {
        gcs_id::apply_saved();
        return None;
    }
    gcs_id::is_pending().then(|| tr!("This GCS ID: it changes when MCS is started again, not while a vehicle is connected."))
}

pub fn connection(ui: &mut Ui, hub: &Hub) {
    section(ui, tr!("Connection"), |ui| {
        let mut on = AUTO_RECONNECT.get();
        let about = tr!(
            "When the autopilot reboots or its cable is unplugged, MCS waits up to a minute for the same COM port to come back and connects again. Pressing DISCONNECT never reconnects. Network links (UDP, TCP) aren't included."
        );
        if check(ui, &mut on, tr!("Reconnect automatically after a USB / serial link drops"), about) {
            AUTO_RECONNECT.set(&on);
            hub.set_auto_reconnect(on);
        }
    });
}

pub fn gcs_id(ui: &mut Ui, cx: &Cx<'_>) {
    let link = cx.commands.hub.link_status();
    section(ui, tr!("This GCS ID"), |ui| gcs_id::ui(ui, cx.p, link.connected && !link.playback));
}

pub fn sleep(ui: &mut Ui, cx: &Cx<'_>) {
    section(ui, tr!("Sleep and screen lock"), |ui| {
        if !keep_awake::WORKS {
            let text = tr!("Not on this system yet: MCS keeps only Windows awake. Set the computer itself not to sleep or lock before you fly.");
            return status(ui, Level::Warn, text);
        }
        let mut on = KEEP_AWAKE.get();
        let about = tr!(
            "Keeps the screen on and the PC awake, so it doesn't sleep or lock for inactivity during a flight (a simulator counts as a vehicle too). Windows goes back to its usual sleep and lock times when the last vehicle disconnects or MCS closes. Locking it yourself (Windows+L) still works, and a lock time set by your organization's policy still applies."
        );
        if check(ui, &mut on, tr!("Prevent Windows from sleeping/locking while a vehicle is connected"), about) {
            KEEP_AWAKE.set(&on);
        }
        if on {
            match cx.snapshot.map_or(0, keep_awake::connected) {
                0 => note(ui, tr!("Takes effect when a vehicle connects.")),
                1 => status(ui, Level::Ok, tr!("On now: a vehicle is connected")),
                n => status(
                    ui,
                    Level::Ok,
                    &tr!("On now: {n} vehicle is connected" | "On now: {n} vehicles are connected" % n),
                ),
            }
        }
    });
}
