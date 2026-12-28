//! Every outside service MCS knows (RFC #148): the one table the gate, and later the settings
//! page and the administrator policy, read. A new service is a new entry here; the check of its
//! terms of use (#100) is recorded on its entry.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// An outside service MCS sends requests to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Service {
    OpenStreetMap,
    EoxImagery,
    UsgsMaps,
    GoogleMaps,
    BingMaps,
    /// Tile servers the user added (SETTINGS > Online services), loop overlays included.
    UserTileServers,
    /// FAA VFR sectional tiles and the check of their edition.
    FaaChart,
    IemRadar,
    NoaaRadar,
    SrtmTerrain,
    /// The AWS Open Data "Terrain Tiles" (Mapzen's Terrarium elevation PNGs): the other terrain
    /// source (SETTINGS > General > Map and terrain data).
    TerrainTiles,
    /// ArduPilot's parameter and log message docs.
    ParamDocs,
    /// Simulator downloads and their default parameters.
    Sitl,
    /// ArduPilot's firmware manifest and AP_Periph builds (DroneCAN updates).
    ArduPilotFirmware,
    /// CubePilot's DroneCAN firmware.
    CubePilotFirmware,
    /// NTRIP casters the user gives (SETTINGS > RTK / GPS Inject): RTK corrections streamed to the
    /// vehicle. A raw TCP stream, not an HTTP download ([`crate::connect_tcp`]).
    NtripCasters,
    /// Video streams the user gives (the Video panel): RTSP cameras, and HLS, MJPEG, WebRTC (WHEP)
    /// and video files over HTTP.
    VideoStreams,
}

/// What a user turns on or off: services are grouped by who runs them, except that ArduPilot's
/// terrain (its requests reveal where the vehicle flies) is apart from its downloads (#148, open
/// question 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServiceGroup {
    OpenStreetMap,
    Eox,
    Usgs,
    Google,
    Bing,
    UserServers,
    Faa,
    Iem,
    Noaa,
    ArduPilotTerrain,
    /// The AWS Open Data Terrain Tiles (run by Mapzen / the Linux Foundation, hosted by AWS).
    AwsTerrain,
    ArduPilotDownloads,
    CubePilot,
    /// NTRIP casters (RTK corrections): the user's own.
    Ntrip,
    /// Video streams: the user's own.
    Video,
}

/// How long a request may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    pub connect: Option<Duration>,
    /// The whole request, body included.
    pub global: Option<Duration>,
    /// Between two reads of the body (large downloads, where the whole may take minutes).
    pub per_read: Option<Duration>,
}

const fn secs(s: u64) -> Option<Duration> {
    Some(Duration::from_secs(s))
}

/// A map tile or a small answer for the map: shown now, or not at all.
const MAP: Timeouts = Timeouts {
    connect: None,
    global: secs(8),
    per_read: None,
};

/// One entry of [`SERVICES`].
#[derive(Debug, Clone, Copy)]
pub struct ServiceInfo {
    pub service: Service,
    pub group: ServiceGroup,
    /// Its name for the user.
    pub label: &'static str,
    /// The hosts its built-in addresses use. Empty: the user gives the addresses.
    pub hosts: &'static [&'static str],
    pub timeouts: Timeouts,
    /// Its requests show where the user looks or the vehicle flies (tiles, terrain, radar).
    pub reveals_location: bool,
    /// Commercial, or its terms restrict commercial use.
    pub commercial: bool,
    /// A download big enough to ask first on a metered connection.
    pub large_download: bool,
    /// It blocks heavy users with HTTP 403 (not only 429): a 403 is a refusal, not a missing file.
    pub refuses_with_403: bool,
}

pub static SERVICES: &[ServiceInfo] = &[
    ServiceInfo {
        service: Service::OpenStreetMap,
        group: ServiceGroup::OpenStreetMap,
        label: "OpenStreetMap",
        hosts: &["tile.openstreetmap.org"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::EoxImagery,
        group: ServiceGroup::Eox,
        label: "EOX Sentinel-2 cloudless",
        hosts: &["tiles.maps.eox.at"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::UsgsMaps,
        group: ServiceGroup::Usgs,
        label: "USGS The National Map",
        hosts: &["basemap.nationalmap.gov"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::GoogleMaps,
        group: ServiceGroup::Google,
        label: "Google Maps",
        hosts: &["mt0.google.com", "mt1.google.com", "mt2.google.com", "mt3.google.com"],
        timeouts: MAP,
        reveals_location: true,
        commercial: true,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::BingMaps,
        group: ServiceGroup::Bing,
        label: "Bing Maps",
        hosts: &[
            "ecn.t0.tiles.virtualearth.net",
            "ecn.t1.tiles.virtualearth.net",
            "ecn.t2.tiles.virtualearth.net",
            "ecn.t3.tiles.virtualearth.net",
        ],
        timeouts: MAP,
        reveals_location: true,
        commercial: true,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::UserTileServers,
        group: ServiceGroup::UserServers,
        label: "Your tile servers",
        hosts: &[],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::FaaChart,
        group: ServiceGroup::Faa,
        label: "FAA VFR sectional chart",
        hosts: &["tiles.arcgis.com", "www.arcgis.com"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::IemRadar,
        group: ServiceGroup::Iem,
        label: "IEM weather radar",
        hosts: &["mesonet.agron.iastate.edu"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: true,
        refuses_with_403: true,
    },
    ServiceInfo {
        service: Service::NoaaRadar,
        group: ServiceGroup::Noaa,
        label: "NOAA weather radar",
        hosts: &["mapservices.weather.noaa.gov"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: true,
        refuses_with_403: true,
    },
    ServiceInfo {
        service: Service::SrtmTerrain,
        group: ServiceGroup::ArduPilotTerrain,
        label: "SRTM terrain (ArduPilot)",
        hosts: &["terrain.ardupilot.org"],
        timeouts: Timeouts {
            connect: secs(10),
            global: secs(600),
            per_read: None,
        },
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    // Terms (#100): the AWS registry entry (registry.opendata.aws/terrain-tiles) gives no terms
    // beyond its sources' attribution (tilezen/joerd docs/attribution.md: public-domain USGS /
    // NOAA data and open national models), shown on every map that uses it; no account, no
    // requester-pays. Tiles are fetched on demand and cached on the user's own disk only, never
    // bundled. The bucket's own host (not the shared s3.amazonaws.com) so the gate allows only it.
    ServiceInfo {
        service: Service::TerrainTiles,
        group: ServiceGroup::AwsTerrain,
        label: "Terrain Tiles (AWS Open Data)",
        hosts: &["elevation-tiles-prod.s3.amazonaws.com"],
        timeouts: MAP,
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::ParamDocs,
        group: ServiceGroup::ArduPilotDownloads,
        label: "ArduPilot parameter docs",
        hosts: &["autotest.ardupilot.org"],
        timeouts: Timeouts {
            connect: secs(10),
            global: secs(60),
            per_read: None,
        },
        reveals_location: false,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::Sitl,
        group: ServiceGroup::ArduPilotDownloads,
        label: "ArduPilot simulator downloads",
        hosts: &["firmware.ardupilot.org", "raw.githubusercontent.com"],
        timeouts: Timeouts {
            connect: secs(15),
            global: None,
            per_read: secs(30),
        },
        reveals_location: false,
        commercial: false,
        large_download: true,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::ArduPilotFirmware,
        group: ServiceGroup::ArduPilotDownloads,
        label: "ArduPilot firmware (flight controllers, DroneCAN)",
        hosts: &["firmware.ardupilot.org"],
        timeouts: Timeouts {
            connect: secs(10),
            global: secs(120),
            per_read: None,
        },
        reveals_location: false,
        commercial: false,
        large_download: true,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::CubePilotFirmware,
        group: ServiceGroup::CubePilot,
        label: "CubePilot firmware (DroneCAN)",
        hosts: &["firmware.cubepilot.org"],
        timeouts: Timeouts {
            connect: secs(10),
            global: secs(120),
            per_read: None,
        },
        reveals_location: false,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::NtripCasters,
        group: ServiceGroup::Ntrip,
        label: "NTRIP casters (RTK corrections)",
        hosts: &[],
        // A stream that runs for the whole flight: no overall limit. Casters send about once a
        // second; silence this long is a dropped stream (`mcs_rtk` connects again).
        timeouts: Timeouts {
            connect: secs(10),
            global: None,
            per_read: secs(30),
        },
        // The client sends its position (NMEA GGA) to casters that ask for it (BKG's Ntrip 1.0
        // definition, section 5.4).
        reveals_location: true,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
    ServiceInfo {
        service: Service::VideoStreams,
        group: ServiceGroup::Video,
        label: "Video streams",
        hosts: &[],
        // Live: no overall limit; silence this long is a dropped stream (the panel connects again).
        timeouts: Timeouts {
            connect: secs(8),
            global: None,
            per_read: secs(10),
        },
        reveals_location: false,
        commercial: false,
        large_download: false,
        refuses_with_403: false,
    },
];

impl ServiceGroup {
    /// Its name for the user.
    pub fn label(self) -> &'static str {
        match self {
            ServiceGroup::OpenStreetMap => "OpenStreetMap",
            ServiceGroup::Eox => "EOX imagery",
            ServiceGroup::Usgs => "USGS maps",
            ServiceGroup::Google => "Google Maps",
            ServiceGroup::Bing => "Bing Maps",
            ServiceGroup::UserServers => "Your tile servers",
            ServiceGroup::Faa => "FAA sectional chart",
            ServiceGroup::Iem => "IEM weather radar",
            ServiceGroup::Noaa => "NOAA weather radar",
            ServiceGroup::ArduPilotTerrain => "ArduPilot terrain (SRTM)",
            ServiceGroup::AwsTerrain => "Terrain Tiles (AWS Open Data)",
            ServiceGroup::ArduPilotDownloads => "ArduPilot downloads (docs, simulators, firmware)",
            ServiceGroup::CubePilot => "CubePilot firmware",
            ServiceGroup::Ntrip => "NTRIP casters (RTK corrections)",
            ServiceGroup::Video => "Video streams",
        }
    }

    /// Every group, in the table's order.
    pub fn all() -> Vec<ServiceGroup> {
        let mut v: Vec<ServiceGroup> = Vec::new();
        for s in SERVICES {
            if !v.contains(&s.group) {
                v.push(s.group);
            }
        }
        v
    }
}

impl Service {
    pub fn info(self) -> &'static ServiceInfo {
        /// For a service missing in the table (a test checks that none is): no host is its own, so
        /// nothing is sent.
        static NONE: ServiceInfo = ServiceInfo {
            service: Service::OpenStreetMap,
            group: ServiceGroup::OpenStreetMap,
            label: "Unknown service",
            hosts: &["nowhere.invalid"],
            timeouts: MAP,
            reveals_location: true,
            commercial: true,
            large_download: true,
            refuses_with_403: true,
        };
        SERVICES.iter().find(|i| i.service == self).unwrap_or(&NONE)
    }

    /// May a request for this service go to `url`? Its own hosts, any host for one whose addresses
    /// the user gives, and the PC itself (tests, a local mirror).
    pub fn allows(self, url: &str) -> bool {
        let Some(host) = host_of(url) else { return false };
        let hosts = self.info().hosts;
        hosts.is_empty() || hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) || is_loopback(&host)
    }
}

/// The server of an `http(s)://` address: its host and port as written (`example.com:8080`).
pub fn authority_of(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let a = authority.rsplit('@').next()?;
    (!a.is_empty()).then(|| a.to_string())
}

/// The host of an `http(s)://` address, lower case, without user, port or brackets.
pub fn host_of(url: &str) -> Option<String> {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let hostport = authority.rsplit('@').next()?;
    let host = if let Some(v6) = hostport.strip_prefix('[') {
        v6.split(']').next()?
    } else {
        hostport.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_string())
}

/// Do two `http(s)://` addresses share scheme, host and port? What a password given for one may be
/// sent to (never from https on to http).
pub fn same_origin(a: &str, b: &str) -> bool {
    let origin = |url: &str| {
        let https = url.trim().get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"));
        let authority = authority_of(url)?;
        let port = match authority.rsplit_once(':').filter(|(_, p)| !p.contains(']')) {
            Some((_, p)) if !p.is_empty() => p.parse().ok()?,
            _ => {
                if https {
                    443u16
                } else {
                    80
                }
            }
        };
        Some((https, host_of(url)?, port))
    };
    origin(a).is_some_and(|o| origin(b) == Some(o))
}

pub(crate) fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// A host on the user's own network, by its address (`192.168.…`, `10.…`, link-local, IPv6 unique
/// local) or an mDNS name (`camera.local`).
pub(crate) fn is_local_network(host: &str) -> bool {
    use std::net::IpAddr;
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_unique_local() || ip.is_unicast_link_local(),
        Err(_) => host.ends_with(".local"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_service_has_one_entry() {
        for s in SERVICES {
            assert_eq!(SERVICES.iter().filter(|o| o.service == s.service).count(), 1, "{:?}", s.service);
            assert!(std::ptr::eq(s.service.info(), s));
        }
    }

    #[test]
    fn reads_hosts() {
        assert_eq!(host_of("https://Tile.OpenStreetMap.org/1/2/3.png").as_deref(), Some("tile.openstreetmap.org"));
        assert_eq!(host_of("http://user:pw@example.com:8080/x?y").as_deref(), Some("example.com"));
        assert_eq!(host_of("http://[::1]:9000/").as_deref(), Some("::1"));
        assert_eq!(host_of("ftp://example.com/"), None);
        assert_eq!(host_of("https:///x"), None);
    }

    #[test]
    fn a_service_goes_only_to_its_hosts() {
        assert!(Service::OpenStreetMap.allows("https://tile.openstreetmap.org/0/0/0.png"));
        assert!(!Service::OpenStreetMap.allows("https://evil.example/0/0/0.png"));
        // A look-alike host is not the service's.
        assert!(!Service::OpenStreetMap.allows("https://tile.openstreetmap.org.evil.example/"));
        assert!(Service::UserTileServers.allows("https://tiles.example.org/{z}/{x}/{y}.png"));
        assert!(Service::SrtmTerrain.allows("http://127.0.0.1:5000/SRTM1/"));
        assert!(Service::TerrainTiles.allows("https://elevation-tiles-prod.s3.amazonaws.com/terrarium/12/655/1583.png"));
        // Not another bucket on the shared S3 host.
        assert!(!Service::TerrainTiles.allows("https://s3.amazonaws.com/other-bucket/x.png"));
    }
}
