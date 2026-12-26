//! The link of MCS's page in a browser: MAVLink over a WebSocket to the MCS that served the page
//! (its web browser endpoint, `mcs-relay`), where the page is one more ground station.
//!
//! A page has no threads: [`step`], some fifty times a second, opens the socket, opens the Hub's link
//! on it once MCS said which system id the page has, and does both again after a loss. What
//! arrives waits in a queue for the link to read it.
//!
//! Nothing arrives while a page waits, so what waits for the vehicle's answer has to await it
//! ([`crate::wait`]): missions and parameters do. Files don't yet, and are left out of the page.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

/// What a ground station of the GCS relay, a page among them, may send to the vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelayAccess {
    /// Nothing: it watches (and gets its reads answered by MCS, when that is on).
    Monitor,
    /// Everything, as if it were connected to the vehicle itself.
    Control,
}

/// What MCS tells a page on its link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Said {
    /// It isn't paired (any more): the link ends.
    Unpaired,
    /// Every system id is taken: the link ends.
    Full,
    Station {
        /// What the page sends as.
        sysid: u8,
        access: RelayAccess,
        /// Another one: the PC's link changed, and with it perhaps the vehicle.
        epoch: u64,
    },
}

pub const DESCRIPTION: &str = "MCS on the PC";

/// How the page is connected. Off everywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Off,
    Connecting,
    /// What MCS lets the page do.
    Open(RelayAccess),
    /// Tried again until it is back.
    Lost,
    /// The code has to be typed again.
    Unpaired,
    /// More browsers than there are system ids.
    Full,
}

static STATE: Mutex<State> = Mutex::new(State::Off);

pub fn state() -> State {
    *STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// This is a page with a link to MCS on a PC, open or not.
pub fn is_page() -> bool {
    state() != State::Off
}

/// This page may only watch: its commands would be refused.
pub fn only_watches() -> bool {
    state() == State::Open(RelayAccess::Monitor)
}

#[cfg(target_arch = "wasm32")]
pub use page::{Conn, get, step};

#[cfg(target_arch = "wasm32")]
mod page {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::io;
    use std::time::{Duration, Instant};

    use mavlink::dialects::ardupilotmega::MavMessage;
    use mavlink::error::{MessageReadError, MessageWriteError};
    use mavlink::{MavHeader, MavlinkReader};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{BinaryType, MessageEvent, WebSocket};

    use super::{PoisonError, STATE, Said, State, state};
    use crate::hub::Hub;
    use crate::link::{LinkConfig, set_gcs_sysid};

    /// MCS says something each second.
    const SILENCE: Duration = Duration::from_secs(6);
    const AGAIN: Duration = Duration::from_secs(2);
    /// A page out of view hardly runs: the oldest goes when this many wait.
    const QUEUE: usize = 20_000;

    struct Socket {
        ws: WebSocket,
        /// Called by the browser for as long as the socket is.
        _heard: Closure<dyn FnMut(MessageEvent)>,
    }

    #[derive(Default)]
    struct Link {
        socket: Option<Socket>,
        queue: VecDeque<(MavHeader, MavMessage)>,
        said: Option<Said>,
        /// What the Hub's link was opened with.
        epoch: Option<u64>,
        heard: Option<Instant>,
        /// When to open the next socket.
        again: Option<Instant>,
        sequence: u8,
    }

    thread_local!(static LINK: RefCell<Link> = RefCell::new(Link::default()));

    impl Link {
        fn close(&mut self) {
            if let Some(s) = self.socket.take() {
                s.ws.set_onmessage(None);
                let _ = s.ws.close();
            }
            self.queue.clear();
            (self.said, self.epoch, self.heard) = (None, None, None);
            self.again = Some(Instant::now() + AGAIN);
        }

        fn is_over(&self) -> bool {
            self.socket.as_ref().is_none_or(|s| s.ws.ready_state() >= WebSocket::CLOSING)
        }
    }

    fn epoch_of(said: Option<Said>) -> Option<u64> {
        match said {
            Some(Said::Station { epoch, .. }) => Some(epoch),
            _ => None,
        }
    }

    fn open() -> Option<Socket> {
        let here = web_sys::window()?.location();
        let scheme = if here.protocol().ok()? == "https:" { "wss" } else { "ws" };
        let ws = WebSocket::new(&format!("{scheme}://{}/link", here.host().ok()?)).ok()?;
        ws.set_binary_type(BinaryType::Arraybuffer);
        let heard = Closure::<dyn FnMut(MessageEvent)>::new(|e: MessageEvent| {
            LINK.with_borrow_mut(|l| {
                l.heard = Some(Instant::now());
                if let Some(text) = e.data().as_string() {
                    let said = serde_json::from_str(&text).ok().or(l.said);
                    if epoch_of(said) != epoch_of(l.said) {
                        l.queue.clear(); // heard on the link before, maybe from another vehicle
                    }
                    l.said = said;
                } else if let Ok(b) = e.data().dyn_into::<js_sys::ArrayBuffer>() {
                    let bytes = js_sys::Uint8Array::new(&b).to_vec();
                    let mut reader = MavlinkReader::new(bytes.as_slice());
                    while let Ok(m) = reader.read_any_message::<MavMessage>() {
                        if l.queue.len() >= QUEUE {
                            l.queue.pop_front();
                        }
                        l.queue.push_back(m);
                    }
                }
            });
        });
        ws.set_onmessage(Some(heard.as_ref().unchecked_ref()));
        Some(Socket { ws, _heard: heard })
    }

    /// A file of the MCS that served the page (mcs-relay), and of no other: read as JSON.
    pub async fn get<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, String> {
        let failed = |e: JsValue| e.as_string().unwrap_or_else(|| format!("{e:?}"));
        let window = web_sys::window().ok_or("no page")?;
        let answer = JsFuture::from(window.fetch_with_str(path)).await.map_err(failed)?;
        let answer: web_sys::Response = answer.dyn_into().map_err(failed)?;
        if !answer.ok() {
            return Err(format!("{path}: {}", answer.status()));
        }
        let text = JsFuture::from(answer.text().map_err(failed)?).await.map_err(failed)?;
        serde_json::from_str(&text.as_string().unwrap_or_default()).map_err(|e| format!("{path}: {e}"))
    }

    enum Do {
        Nothing,
        Connect(u8),
    }

    /// True: the state is another one.
    pub fn step(hub: &Hub) -> bool {
        let before = state();
        // Only MCS can end these, with a new pairing.
        if matches!(before, State::Unpaired | State::Full) {
            return false;
        }
        let now = Instant::now();
        let (after, what) = LINK.with_borrow_mut(|l| {
            let waiting = if matches!(before, State::Off | State::Connecting) {
                State::Connecting
            } else {
                State::Lost
            };
            match l.said {
                Some(Said::Unpaired) => {
                    l.close();
                    return (State::Unpaired, Do::Nothing);
                }
                Some(Said::Full) => {
                    l.close();
                    return (State::Full, Do::Nothing);
                }
                _ => {}
            }
            if l.socket.is_none() {
                if l.again.is_none_or(|t| now >= t) {
                    l.socket = open();
                    l.heard = Some(now);
                    l.again = Some(now + AGAIN);
                }
                return (waiting, Do::Nothing);
            }
            if l.is_over() || l.heard.is_some_and(|t| now - t > SILENCE) {
                l.close();
                return (State::Lost, Do::Nothing);
            }
            let Some(Said::Station { sysid, access, epoch }) = l.said else {
                return (waiting, Do::Nothing);
            };
            // Another link on the PC may have another vehicle with the same id: a new link here too.
            let what = if l.epoch.replace(epoch) == Some(epoch) {
                Do::Nothing
            } else {
                Do::Connect(sysid)
            };
            (State::Open(access), what)
        });
        if let Do::Connect(sysid) = what {
            let opened = set_gcs_sysid(sysid).and_then(|()| hub.connect(LinkConfig::Page));
            if let Err(e) = opened {
                log::error!("the link to MCS: {e}");
            }
        }
        *STATE.lock().unwrap_or_else(PoisonError::into_inner) = after;
        after != before
    }

    /// The Hub's end of it.
    pub struct Conn;

    impl Conn {
        /// A timeout when there is nothing now.
        pub fn recv(&self) -> Result<(MavHeader, MavMessage), MessageReadError> {
            LINK.with_borrow_mut(|l| match l.queue.pop_front() {
                Some(m) => Ok(m),
                None if l.is_over() => Err(MessageReadError::Io(io::ErrorKind::ConnectionReset.into())),
                None => Err(MessageReadError::Io(io::ErrorKind::TimedOut.into())),
            })
        }

        pub fn send(&self, header: &MavHeader, msg: &MavMessage) -> Result<usize, MessageWriteError> {
            LINK.with_borrow_mut(|l| {
                let gone = || MessageWriteError::Io(io::ErrorKind::NotConnected.into());
                let socket = l.socket.as_ref().filter(|s| s.ws.ready_state() == WebSocket::OPEN).ok_or_else(gone)?;
                let mut bytes = Vec::with_capacity(64);
                let sequence = l.sequence;
                let n = mavlink::write_v2_msg(&mut bytes, MavHeader { sequence, ..*header }, msg)?;
                socket.ws.send_with_u8_array(&bytes).map_err(|_| gone())?;
                l.sequence = sequence.wrapping_add(1);
                Ok(n)
            })
        }
    }
}
