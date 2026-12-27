//! The relay's settings in words (src/core/relay.ts): what a new endpoint starts with, what is
//! typed for its allowed addresses, and how the other ground station connects to it.

use mcs_ui::tr;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use mcs_relay::{RelayAccess, RelayEndpoint, RelayTransport};

pub const BAUD_RATES: [u32; 8] = [9600, 19200, 38400, 57600, 115_200, 230_400, 460_800, 921_600];

/// Mission Planner's own UDP port, which a second Mission Planner listens on.
const MP_UDP_PORT: u16 = 14550;
/// The first port offered for a new server (clear of Mission Planner's 14550 and SITL's 5760…).
const FIRST_SERVER_PORT: u16 = 14552;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    UdpServer,
    UdpClient,
    TcpServer,
    Serial,
    Web,
}

impl Kind {
    pub const ALL: [Self; 5] = [Self::UdpServer, Self::UdpClient, Self::TcpServer, Self::Serial, Self::Web];

    pub fn label(self) -> &'static str {
        match self {
            Self::UdpServer => tr!("UDP server"),
            Self::UdpClient => tr!("UDP to an address"),
            Self::TcpServer => tr!("TCP server"),
            Self::Serial => tr!("Serial port"),
            Self::Web => tr!("Web browser"),
        }
    }
}

/// A port no other endpoint of the same protocol uses yet.
fn free_port(kind: Kind, endpoints: &[RelayEndpoint]) -> u16 {
    let used = |p: u16| {
        endpoints.iter().any(|e| match e.transport {
            RelayTransport::UdpServer { port, .. } => kind == Kind::UdpServer && port == p,
            // Browsers connect by TCP too.
            RelayTransport::TcpServer { port, .. } | RelayTransport::Web { port, .. } => matches!(kind, Kind::TcpServer | Kind::Web) && port == p,
            _ => false,
        })
    };
    (FIRST_SERVER_PORT..u16::MAX).find(|p| !used(*p)).unwrap_or(FIRST_SERVER_PORT)
}

pub fn new_endpoint(kind: Kind, endpoints: &[RelayEndpoint]) -> RelayEndpoint {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let local_only = false;
    RelayEndpoint {
        id: format!("ep-{ms:x}-{}", COUNT.fetch_add(1, Ordering::Relaxed)),
        // The others need to be told first where they connect.
        enabled: matches!(kind, Kind::UdpServer | Kind::TcpServer | Kind::Web),
        transport: match kind {
            Kind::UdpServer => RelayTransport::UdpServer {
                port: free_port(kind, endpoints),
                local_only,
            },
            Kind::TcpServer => RelayTransport::TcpServer {
                port: free_port(kind, endpoints),
                local_only,
            },
            Kind::UdpClient => RelayTransport::UdpClient {
                host: String::new(),
                port: MP_UDP_PORT,
            },
            Kind::Serial => RelayTransport::Serial {
                port: String::new(),
                baud: 57600,
            },
            // Open to the network only when the user says so.
            Kind::Web => RelayTransport::Web {
                port: free_port(kind, endpoints),
                local_only: true,
            },
        },
        access: RelayAccess::Monitor,
        answer_reads: true,
        allowed_ips: Vec::new(),
    }
}

/// It doesn't say yet where it connects.
pub fn missing(tr: &RelayTransport) -> bool {
    match tr {
        RelayTransport::UdpClient { host, .. } => host.trim().is_empty(),
        RelayTransport::Serial { port, .. } => port.is_empty(),
        _ => false,
    }
}

pub fn is_server(tr: &RelayTransport) -> bool {
    matches!(
        tr,
        RelayTransport::UdpServer { .. } | RelayTransport::TcpServer { .. } | RelayTransport::Web { .. }
    )
}

/// An allowed-address list as typed: the addresses, or the first entry that isn't one.
pub fn parse_allowed_ips(text: &str) -> Result<Vec<String>, String> {
    let entries = text.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty());
    entries.map(|s| s.parse::<IpAddr>().map(|_| s.to_string()).map_err(|_| s.to_string())).collect()
}

pub fn parse_port(text: &str) -> Option<u16> {
    text.trim().parse().ok().filter(|p| *p > 0)
}

/// What the endpoint is, in a few words: "UDP server, port 14552".
pub fn describe(tr: &RelayTransport) -> String {
    let server = |kind: Kind, port: u16, local: bool| {
        if local {
            tr!("{kind}, port {port} (this PC only)", kind = kind.label(), port)
        } else {
            tr!("{kind}, port {port}", kind = kind.label(), port)
        }
    };
    match tr {
        RelayTransport::UdpServer { port, local_only } => server(Kind::UdpServer, *port, *local_only),
        RelayTransport::TcpServer { port, local_only } => server(Kind::TcpServer, *port, *local_only),
        RelayTransport::Web { port, local_only } => server(Kind::Web, *port, *local_only),
        RelayTransport::UdpClient { host, port } => tr!("UDP to {host}:{port}", host = if host.is_empty() { "…" } else { host }, port),
        RelayTransport::Serial { port, baud } => tr!("{port} at {baud} baud", port = if port.is_empty() { tr!("Serial port") } else { port }, baud),
    }
}

/// How the ground station on the other PC connects to this endpoint.
pub fn how_to_connect(tr: &RelayTransport) -> String {
    match tr {
        RelayTransport::UdpServer { port, local_only: true } => {
            tr!(
                "On this PC, connect by UDP to 127.0.0.1, port {port} (Mission Planner: UDPCl). It shows up below once it sends its first heartbeat.",
                port
            )
        }
        RelayTransport::UdpServer { port, .. } => tr!(
            "On the other PC, connect by UDP to this PC's address, port {port} (Mission Planner: UDPCl). It shows up below once it sends its first heartbeat.",
            port
        ),
        RelayTransport::UdpClient { port, .. } => {
            tr!(
                "MCS sends to that address; the ground station there listens for UDP on port {port} (Mission Planner: UDP, port {port}).",
                port
            )
        }
        RelayTransport::TcpServer { port, local_only: true } => tr!("On this PC, connect by TCP to 127.0.0.1, port {port} (Mission Planner: TCP).", port),
        RelayTransport::TcpServer { port, .. } => {
            tr!(
                "On the other PC, connect by TCP to this PC's address, port {port} (Mission Planner: TCP).",
                port
            )
        }
        RelayTransport::Web { port, local_only: true } => tr!("In a browser on this PC, open http://127.0.0.1:{port} and type the pairing code.", port),
        RelayTransport::Web { port, .. } => tr!(
            "In a browser on the other device, open https:// followed by this PC's address and :{port}. The first time, the browser warns that it doesn't know this PC's certificate: compare its SHA-256 fingerprint with the one shown here, go on, and type the pairing code.",
            port
        ),
        RelayTransport::Serial { .. } => tr!("Connect the other PC by a serial cable or a radio pair, and open its port at the same baud rate.").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_servers_take_the_next_free_port_and_only_watch() {
        let mut list = Vec::new();
        for kind in [Kind::UdpServer, Kind::UdpServer, Kind::TcpServer, Kind::UdpClient, Kind::Serial, Kind::Web] {
            list.push(new_endpoint(kind, &list));
        }
        let names: Vec<_> = list.iter().map(|e| describe(&e.transport)).collect();
        assert_eq!(
            names,
            [
                "UDP server, port 14552",
                "UDP server, port 14553",
                "TCP server, port 14552",
                "UDP to …:14550",
                "Serial port at 57600 baud",
                "Web browser, port 14553 (this PC only)"
            ]
        );
        assert!(
            list.iter()
                .all(|e| e.access == RelayAccess::Monitor && e.answer_reads && e.allowed_ips.is_empty())
        );
        assert_eq!(list.iter().map(|e| e.enabled).collect::<Vec<_>>(), [true, true, true, false, false, true]);
        assert!(list.iter().all(|e| e.enabled != missing(&e.transport)));
        let ids: std::collections::BTreeSet<_> = list.iter().map(|e| &e.id).collect();
        assert_eq!(ids.len(), list.len());
    }

    #[test]
    fn addresses_and_ports_as_typed() {
        assert_eq!(
            parse_allowed_ips(" 192.168.1.20, 10.0.0.1\nfe80::1 ").unwrap(),
            ["192.168.1.20", "10.0.0.1", "fe80::1"]
        );
        assert_eq!(parse_allowed_ips("").unwrap(), [""; 0]);
        assert_eq!(parse_allowed_ips("192.168.1.20 192.168.1.256"), Err("192.168.1.256".into()));
        assert_eq!(parse_allowed_ips("my-pc"), Err("my-pc".into()));
        assert_eq!(
            (parse_port(" 14600 "), parse_port("0"), parse_port("99999"), parse_port("1.5")),
            (Some(14600), None, None, None)
        );
    }
}
