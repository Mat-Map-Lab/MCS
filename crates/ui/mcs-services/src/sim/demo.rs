//! SIMULATE in the web demo: its plane (`mcs_vehicle::demo`) is the simulator.

use std::sync::Arc;

use mcs_map::srtm::Terrain;
use mcs_sitl::{SitlEvent, SitlOptions};
use mcs_ui::tr;
use mcs_vehicle::demo::{self, Start};
use mcs_vehicle::link::LinkConfig;

use super::runner::Shared;

pub fn start_and_connect(me: &Arc<Shared>, _turn: u64, o: &SitlOptions, _port: u16) -> Result<(), String> {
    let alt = o.home_alt.unwrap_or_else(|| match (me.heights)(o.home_lat, o.home_lon) {
        Terrain::Height(h) => h,
        _ => 0.0,
    });
    me.hub.disconnect();
    demo::lock(demo::shared()).restart(Start {
        lat: o.home_lat,
        lon: o.home_lon,
        alt,
        heading: o.heading,
        speedup: o.speedup.into(),
        wipe: o.wipe,
    });
    let position = format!("{:.6}, {:.6}", o.home_lat, o.home_lon);
    let alt = format!("{alt:.0}");
    let command = if o.wipe {
        tr!(
            "Demo plane at {position}, {alt} m, heading {heading}°, {speed}× speed, parameters reset",
            position,
            alt,
            heading = o.heading,
            speed = o.speedup
        )
    } else {
        tr!(
            "Demo plane at {position}, {alt} m, heading {heading}°, {speed}× speed",
            position,
            alt,
            heading = o.heading,
            speed = o.speedup
        )
    };
    me.take(SitlEvent::Started { pid: 1, command });
    me.hub.connect(LinkConfig::Demo)
}

impl Shared {
    pub fn end(&self) {
        let mut plane = demo::lock(demo::shared());
        let was_running = plane.is_running();
        plane.stop();
        drop(plane);
        self.hub.disconnect();
        if was_running {
            self.take(SitlEvent::Exited {
                message: "simulator stopped".into(),
            });
        }
    }
}
