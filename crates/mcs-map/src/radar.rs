//! Weather radar for the maps' radar overlays (looping overlays, `frame_loop.rs`):
//!
//! - "IEM Radar": the NEXRAD base reflectivity mosaic of the continental US (N0Q) by the Iowa
//!   Environmental Mesonet (IEM, Iowa State University), built from the National Weather
//!   Service's radars every 5 minutes; ready-made tiles. IEM's disclaimer
//!   (<https://mesonet.agron.iastate.edu/disclaimer.php>, "Usage of IEM Products"): "The materials
//!   found on this website are in the public domain and may be used freely by anyone for any
//!   lawful purpose. Attributing the Iowa Environmental Mesonet of Iowa State University would be
//!   appreciated." The maps credit it. The newest frame comes from IEM's tile-service list
//!   (`tms.json`).
//! - "NOAA Radar": the NWS's own MRMS base reflectivity (quality controlled), for the continental
//!   US, Alaska, Hawaii, the Caribbean and Guam, from NOAA's time-enabled image service (US
//!   government data). Each region has its own rasters, about every 6-8 minutes, each valid until
//!   the next one. The service draws an image per map area (`exportImage`, `{bbox}`). A frame is
//!   pinned to its rasters by id ("lock raster"): asking by time can't reach the newest raster
//!   (the one before it, valid up to that instant too, wins). Frames are the continental US
//!   rasters' times; each other region adds its raster of the same round.

use crate::frame_loop::{LOOP_SPAN_MS, TimeFormat, format_time, parse_iso_ms};

/// Layer name base of IEM's frames (`IemRadar@<unix seconds>`).
pub const IEM_BASE: &str = "IemRadar";
/// Layer name base of NOAA's frames (`NoaaRadar@<unix seconds>`).
pub const NOAA_BASE: &str = "NoaaRadar";
/// The mosaics are about 1 km per pixel (IEM 0.005°, NOAA 565 m in web mercator): level 9 tiles
/// (256 px) already hold all of it, and the maps enlarge them beyond.
pub const RADAR_MAX_ZOOM: u32 = 9;
/// NOAA's tiles are 512 px (the maps' radar source says so too): a quarter of the requests to a
/// service that draws every image, the same detail one level lower.
pub const NOAA_TILE_PX: u32 = 512;
pub const NOAA_MAX_ZOOM: u32 = RADAR_MAX_ZOOM - 1;

/// IEM's tiles loaded at once at most (MCS's own choice). Its server stops answering an address
/// that opens many connections at once (seen December 2026: about half of all connections, then
/// all, went unanswered for minutes while NOAA answered every time); a loop of 13 frames would
/// otherwise take every tile worker.
pub const IEM_AT_ONCE: usize = 4;
/// IEM makes a frame every 5 minutes, on the 5-minute mark.
const IEM_STEP_MS: i64 = 5 * 60_000;
/// A frame's tiles (`{frame}` = `YYYYMMDDHHMI`). The `/c/` service is IEM's long-cached one, meant
/// for layer names with a timestamp.
const IEM_FRAME_URL: &str = "https://mesonet.agron.iastate.edu/c/tile.py/1.0.0/ridge::USCOMP-N0Q-{frame}/{z}/{x}/{y}.png";
/// IEM's list of its newest radar layers ("ridge_uscomp_n0q": the time of the newest N0Q mosaic).
pub(crate) const IEM_LATEST_URL: &str = "https://mesonet.agron.iastate.edu/json/tms.json";

const NOAA_SERVICE: &str = "https://mapservices.weather.noaa.gov/eventdriven/rest/services/radar/radar_base_reflectivity_time/ImageServer";
/// NOAA's rasters of the last few hours (all regions), newest first.
pub(crate) const NOAA_CATALOG_URL: &str = "https://mapservices.weather.noaa.gov/eventdriven/rest/services/radar/radar_base_reflectivity_time/ImageServer/query?where=1%3D1&outFields=objectid%2Cidp_subset%2Cidp_validtime&returnGeometry=false&orderByFields=idp_validtime%20DESC&resultRecordCount=150&f=json";
/// NOAA's main region: its rasters' times are the loop's frames.
const NOAA_MAIN: &str = "CONUS";
/// Another region's raster is in the same round as a continental US one this long after it.
const NOAA_ROUND_MS: i64 = 3 * 60_000;

// ------------------------------------------------------------------ IEM

/// IEM's name for a frame (`YYYYMMDDHHMI`), if `sec` is on its 5-minute grid.
pub fn iem_frame_name(sec: i64) -> Option<String> {
    (sec.rem_euclid(IEM_STEP_MS / 1000) == 0).then(|| format_time(TimeFormat::Compact, sec))
}

/// The URL template of an IEM frame's tiles (`{z}/{x}/{y}` left to fill).
pub(crate) fn iem_url(sec: i64) -> Option<String> {
    iem_frame_name(sec).map(|f| IEM_FRAME_URL.replace("{frame}", &f))
}

/// The newest N0Q mosaic's time from IEM's `tms.json` (ms since 1970): its "utc_valid"
/// (`2026-12-05T03:40:00Z`).
pub fn parse_iem_latest(json: &str) -> Option<i64> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let s = v
        .get("services")?
        .as_array()?
        .iter()
        .find(|s| s.get("id").and_then(|i| i.as_str()) == Some("ridge_uscomp_n0q"))?;
    let ms = parse_iso_ms(s.get("utc_valid")?.as_str()?)?;
    (ms % IEM_STEP_MS == 0).then_some(ms)
}

/// IEM's loop: the newest frame and the ones before it, 5 minutes apart, over an hour.
pub fn iem_frames(latest_ms: Option<i64>) -> Vec<i64> {
    let Some(latest) = latest_ms else { return Vec::new() };
    let n = LOOP_SPAN_MS / IEM_STEP_MS;
    (0..=n).rev().map(|k| latest - k * IEM_STEP_MS).collect()
}

// ------------------------------------------------------------------ NOAA

/// One of NOAA's rasters (one region at one time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoaaRaster {
    pub id: i64,
    /// CONUS, ALASKA, HAWAII, CARIB, GUAM.
    pub region: String,
    pub valid_ms: i64,
}

/// NOAA's raster list (its `query` answer), newest first.
pub fn parse_noaa_catalog(json: &str) -> Option<Vec<NoaaRaster>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut out: Vec<NoaaRaster> = v
        .get("features")?
        .as_array()?
        .iter()
        .filter_map(|f| {
            let a = f.get("attributes")?;
            Some(NoaaRaster {
                id: a.get("objectid")?.as_i64()?,
                region: a.get("idp_subset")?.as_str()?.to_string(),
                valid_ms: a.get("idp_validtime")?.as_i64()?,
            })
        })
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse(r.valid_ms));
    Some(out)
}

/// NOAA's loop: the continental US rasters' times (whole seconds) within an hour of the newest,
/// oldest first.
pub fn noaa_frames(rasters: &[NoaaRaster]) -> Vec<i64> {
    let mut main: Vec<i64> = rasters
        .iter()
        .filter(|r| r.region == NOAA_MAIN && r.valid_ms % 1000 == 0)
        .map(|r| r.valid_ms)
        .collect();
    main.sort_unstable();
    main.dedup();
    let Some(&newest) = main.last() else { return Vec::new() };
    main.into_iter().filter(|&t| t >= newest - LOOP_SPAN_MS).collect()
}

/// The rasters of a frame: the continental US one at `frame_ms`, and each other region's newest
/// up to a round after it (its own update of the same round, else its last one before).
pub fn noaa_frame_ids(rasters: &[NoaaRaster], frame_ms: i64) -> Option<Vec<i64>> {
    let main = rasters.iter().find(|r| r.region == NOAA_MAIN && r.valid_ms == frame_ms)?;
    let mut ids = vec![main.id];
    let mut regions: Vec<&str> = rasters.iter().map(|r| r.region.as_str()).filter(|r| *r != NOAA_MAIN).collect();
    regions.sort_unstable();
    regions.dedup();
    for region in regions {
        let best = rasters
            .iter()
            .filter(|r| r.region == region && r.valid_ms <= frame_ms + NOAA_ROUND_MS)
            .max_by_key(|r| r.valid_ms);
        if let Some(r) = best {
            ids.push(r.id);
        }
    }
    Some(ids)
}

/// The URL template of a NOAA frame's tiles (`{bbox}` left to fill): those rasters only, as a
/// NOAA_TILE_PX see-through PNG in web mercator.
pub(crate) fn noaa_url(ids: &[i64]) -> String {
    let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("%2C");
    format!(
        "{NOAA_SERVICE}/exportImage?bbox={{bbox}}&bboxSR=3857&imageSR=3857&size={NOAA_TILE_PX}%2C{NOAA_TILE_PX}&format=png&transparent=true\
         &mosaicRule=%7B%22mosaicMethod%22%3A%22esriMosaicLockRaster%22%2C%22lockRasterIds%22%3A%5B{list}%5D%7D&f=image"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT_0340: i64 = 1_796_442_000; // 5 Dec 2026 03:40:00 UTC

    #[test]
    fn iem_frames_and_names() {
        assert_eq!(iem_frame_name(AT_0340).as_deref(), Some("202612050340"));
        assert_eq!(iem_frame_name(AT_0340 + 60), None); // off IEM's 5-minute grid
        assert_eq!(
            iem_url(AT_0340).unwrap(),
            "https://mesonet.agron.iastate.edu/c/tile.py/1.0.0/ridge::USCOMP-N0Q-202612050340/{z}/{x}/{y}.png"
        );
        let f = iem_frames(Some(AT_0340 * 1000));
        assert_eq!(f.len(), 13);
        assert_eq!((f[0], f[12]), ((AT_0340 - 3600) * 1000, AT_0340 * 1000));
        assert!(iem_frames(None).is_empty());
    }

    #[test]
    fn reads_iem_s_latest_frame() {
        // IEM's answer on 5 Dec 2026.
        let json = r#"{"services": [{"id": "ridge_uscomp_n0q", "layername": "ridge::USCOMP-N0Q-202612050340", "utc_valid": "2026-12-05T03:40:00Z"}, {"id": "ridge_uscomp_n0r", "layername": "ridge::USCOMP-N0R-202612050340", "utc_valid": "2026-12-05T03:40:00Z"}], "generated_at": "2026-12-05T03:42:05Z"}"#;
        assert_eq!(parse_iem_latest(json), Some(AT_0340 * 1000));
        assert_eq!(
            parse_iem_latest(r#"{"services": [{"id": "ridge_uscomp_n0r", "utc_valid": "2026-12-05T03:40:00Z"}]}"#),
            None
        );
        assert_eq!(
            parse_iem_latest(r#"{"services": [{"id": "ridge_uscomp_n0q", "utc_valid": "2026-12-05T03:41:00Z"}]}"#),
            None
        );
        assert_eq!(parse_iem_latest(r#"{"services": [{"id": "ridge_uscomp_n0q", "utc_valid": "soon"}]}"#), None);
        assert_eq!(parse_iem_latest("not json"), None);
    }

    /// NOAA's answer on 5 Dec 2026 (trimmed): regions update about every 6-8 minutes, the
    /// continental US first, the others about a minute later.
    fn catalog() -> Vec<NoaaRaster> {
        let t = |h: i64, m: i64, s: i64| (AT_0340 + (h - 3) * 3600 + (m - 40) * 60 + s) * 1000;
        let json = format!(
            r#"{{"features": [
            {{"attributes": {{"objectid": 275345637, "idp_subset": "HAWAII", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 275345237, "idp_subset": "ALASKA", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 275344837, "idp_subset": "CONUS", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 275343637, "idp_subset": "ALASKA", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 275344037, "idp_subset": "HAWAII", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 275343237, "idp_subset": "CONUS", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 275342837, "idp_subset": "GUAM", "idp_validtime": {}}}}},
            {{"attributes": {{"objectid": 1, "idp_subset": "CONUS", "idp_validtime": {}}}}}
            ]}}"#,
            t(4, 0, 58),
            t(4, 0, 57),
            t(4, 0, 1),
            t(3, 52, 56),
            t(3, 52, 55),
            t(3, 52, 16),
            t(3, 46, 59),
            t(2, 52, 0),
        );
        parse_noaa_catalog(&json).unwrap()
    }

    #[test]
    fn noaa_frames_are_the_continental_us_rasters() {
        let c = catalog();
        assert_eq!(c[0].valid_ms, (AT_0340 + 20 * 60 + 58) * 1000); // newest first
        let f = noaa_frames(&c);
        // 02:52 is more than an hour before the newest (04:00:01).
        assert_eq!(f, vec![(AT_0340 + 12 * 60 + 16) * 1000, (AT_0340 + 20 * 60 + 1) * 1000]);
        assert!(noaa_frames(&[]).is_empty());
        assert_eq!(parse_noaa_catalog("{}"), None);
    }

    #[test]
    fn a_noaa_frame_is_pinned_to_its_rasters() {
        let c = catalog();
        // 04:00:01: Alaska and Hawaii's 04:00:5x round, Guam's last one.
        let ids = noaa_frame_ids(&c, (AT_0340 + 20 * 60 + 1) * 1000).unwrap();
        assert_eq!(ids, vec![275344837, 275345237, 275342837, 275345637]);
        // 03:52:16: their 03:52 round.
        let ids = noaa_frame_ids(&c, (AT_0340 + 12 * 60 + 16) * 1000).unwrap();
        assert_eq!(ids, vec![275343237, 275343637, 275342837, 275344037]);
        // Not a continental US raster's time: no frame.
        assert_eq!(noaa_frame_ids(&c, (AT_0340 + 20 * 60) * 1000), None);
        let url = noaa_url(&[275344837, 275345237]);
        assert!(url.contains("bbox={bbox}&bboxSR=3857&imageSR=3857&size=512%2C512&"), "{url}");
        assert!(url.ends_with("lockRasterIds%22%3A%5B275344837%2C275345237%5D%7D&f=image"));
    }
}
