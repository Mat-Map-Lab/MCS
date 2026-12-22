//! RTK / GPS Inject (SETTINGS > RTK / GPS Inject): the commands the UI uses. mcs-rtk reads the
//! corrections (a base GPS, an NTRIP caster, TCP or UDP) on its own thread; each RTCM frame goes to
//! the vehicle through `Hub::send_rtcm` (GPS_RTCM_DATA). A caster that asks for the position gets
//! the vehicle's. Blocking work (stopping the thread, a caster's source table) runs off the UI
//! thread.

use std::sync::Arc;

use mcs_rtk::ntrip::{self, Caster, Mountpoint};
use mcs_rtk::{BasePosition, RoverPosition, Rtk, RtkConnect, RtkStatus, SurveyInSettings};
use mcs_vehicle::hub::Hub;
use tauri::State;

/// The RTK connection (managed state).
pub(crate) struct RtkApp(pub Arc<Rtk>);

pub(crate) fn start(hub: Arc<Hub>) -> RtkApp {
    let sink_hub = hub.clone();
    let rtk = Rtk::new(Arc::new(move |frame: &[u8]| sink_hub.send_rtcm(frame)), Arc::new(move || rover_position(&hub)));
    RtkApp(Arc::new(rtk))
}

/// The first live vehicle with a current position: the rover the corrections are for. None while
/// a log plays or when no position is current (never the last one heard, sent as now).
fn rover_position(hub: &Hub) -> Option<RoverPosition> {
    if hub.playback().is_some() {
        return None;
    }
    hub.vehicle_ids()
        .into_iter()
        .filter_map(|id| hub.vehicle_snapshot(id))
        .find(|v| v.position_fresh)
        .map(|v| RoverPosition {
            lat: v.lat,
            lon: v.lon,
            alt_msl: v.alt_msl as f64,
        })
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

/// Connect to a correction source (closing the open one); `inject`: send what arrives to the
/// vehicle.
#[tauri::command]
pub async fn rtk_connect(rtk: State<'_, RtkApp>, config: RtkConnect, inject: bool) -> Result<RtkStatus, String> {
    let rtk = rtk.0.clone();
    blocking(move || {
        rtk.set_inject(inject);
        rtk.connect(config)
    })
    .await?
}

#[tauri::command]
pub async fn rtk_disconnect(rtk: State<'_, RtkApp>) -> Result<RtkStatus, String> {
    let rtk = rtk.0.clone();
    blocking(move || rtk.disconnect()).await
}

/// Send corrections to the vehicle, or only show them.
#[tauri::command]
pub async fn rtk_set_inject(rtk: State<'_, RtkApp>, on: bool) -> Result<RtkStatus, String> {
    rtk.0.set_inject(on);
    Ok(rtk.0.status())
}

/// The connection now (the page asks about once a second while shown).
#[tauri::command]
pub async fn rtk_status(rtk: State<'_, RtkApp>) -> Result<RtkStatus, String> {
    Ok(rtk.0.status())
}

/// Start the base's survey-in again with these limits.
#[tauri::command]
pub async fn rtk_survey_in(rtk: State<'_, RtkApp>, settings: SurveyInSettings) -> Result<RtkStatus, String> {
    let rtk = rtk.0.clone();
    blocking(move || rtk.restart_survey_in(settings)).await?
}

/// Make the base a fixed station at a saved position.
#[tauri::command]
pub async fn rtk_use_position(rtk: State<'_, RtkApp>, position: BasePosition) -> Result<RtkStatus, String> {
    let rtk = rtk.0.clone();
    blocking(move || rtk.use_position(position)).await?
}

/// The streams a caster offers (its source table).
#[tauri::command]
pub async fn ntrip_mountpoints(caster: Caster) -> Result<Vec<Mountpoint>, String> {
    blocking(move || ntrip::mountpoints(&caster)).await?
}
