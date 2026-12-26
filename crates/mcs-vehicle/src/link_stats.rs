//! Link Stats: how well the telemetry link is doing (the DATA column's "Link Stats" panel).
//!
//! Counts every message in and out of the open link: bytes, packets, packets lost (gaps in each
//! sender's MAVLink sequence numbers), the longest silence between packets, and what a telemetry
//! radio says in RADIO_STATUS. Kept second by second for the last [`HISTORY_SECONDS`], so the
//! panel can draw trends; totals run from when the link opened or the user pressed Reset.
//!
//! Mission Planner's Link Stats window shows the same totals; its link quality is "the number of
//! good packets received to the number of packets missed (detected by mavlink seq no.)", averaged
//! over the last 3 seconds and updated every second (Mission Planner source comment, quoted in
//! <https://discuss.ardupilot.org/t/telemetry-connection-link-quality-averaged-percentage-of-good-packets-limit/104751>).
//! Here the sequence is followed per sender (system id, component id), so two components on one
//! link don't read as losses of each other's packets (the mix-up reported in
//! <https://discuss.ardupilot.org/t/mp-reporting-false-packet-loss-beyond-v1-3-37/11056>). Some
//! systems number every component's messages from one counter instead (one connection sending as
//! several components, e.g. pymavlink): when a system's packets keep following on across a change
//! of component, its gaps are counted on the system's sequence ([`System`]).
//!
//! Time is given by the caller in ms: the hub's clock on a live link, the log's time while one
//! plays (so a log played fast or paused reads as it was recorded). When the link closes its
//! clock stops with it ([`LinkStats::close`]): the totals stay to be read, as of that moment.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::{MavMessage, MavType};
use serde::Serialize;

use crate::inspector::wire_size;

/// Seconds of history kept for the graphs.
pub const HISTORY_SECONDS: u64 = 600;
/// Rates and the recent link quality are over this many whole seconds (as Mission Planner).
const RATE_SECONDS: u64 = 3;
/// A jump in sequence of this much or more is a reboot or reordering, not lost packets.
const MAX_GAP: u8 = 128;

/// One whole second of the link.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkSecond {
    /// Bytes received (MAVLink 2 framing, without signatures).
    pub rx_bytes: u32,
    pub rx_packets: u32,
    /// Packets missed, from gaps in the senders' sequence numbers.
    pub lost: u32,
    /// Bytes MCS sent.
    pub tx_bytes: u32,
    pub tx_packets: u32,
    /// The longest wait for a packet that ended in this second, ms; None: no packet arrived.
    pub max_gap_ms: Option<u32>,
    /// Radio signal and noise (RADIO_STATUS, the radio's raw 0-255 units); None: no report this second.
    pub radio: Option<RadioLevels>,
}

/// RADIO_STATUS signal and noise, raw 0-255 units (SiK: about 1.9 per dB).
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RadioLevels {
    pub rssi: u8,
    pub remrssi: u8,
    pub noise: u8,
    pub remnoise: u8,
}

/// The telemetry radio's latest RADIO_STATUS.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkRadio {
    pub levels: RadioLevels,
    /// Signal over noise at the ground radio, dB (SiK: 1.9 units per dB,
    /// <https://ardupilot.org/copter/docs/common-3dr-radio-advanced-configuration-and-technical-information.html>).
    pub local_snr_db: f32,
    /// Signal over noise at the vehicle's radio, dB.
    pub remote_snr_db: f32,
    /// Packets the radio received with errors.
    pub rxerrors: u16,
    /// Packets the radio corrected.
    pub fixed: u16,
    /// Free space in the radio's transmit buffer, percent.
    pub txbuf: u8,
    /// Ms since it arrived.
    pub age_ms: u64,
}

/// One sender (system / component) heard on the link.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkSender {
    pub sysid: u8,
    pub compid: u8,
    /// Its heartbeat's MAV_TYPE without `MAV_TYPE_` (`QUADROTOR`, `GCS`), once one arrived.
    pub mav_type: Option<String>,
    pub packets: u64,
    pub lost: u64,
    /// Percent received over the last 3 s; None: nothing from it then.
    pub quality: Option<f32>,
    pub packets_per_sec: f32,
}

/// What the Link Stats panel shows.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkStatsSnapshot {
    /// Which counting this is: a new link, a seek in a played log or a Reset starts another.
    /// The panel's Reset names the one it shows, so it never clears a newer one.
    pub epoch: u64,
    /// The link was closed: what it counted until then (the clock stopped with it).
    pub closed: bool,
    /// Ms counted (since the link opened or Reset).
    pub counted_ms: u64,
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub lost: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
    /// Over the last 3 whole seconds.
    pub rx_bytes_per_sec: f32,
    pub rx_packets_per_sec: f32,
    pub tx_bytes_per_sec: f32,
    pub tx_packets_per_sec: f32,
    /// Percent of packets received over the last 3 s (Mission Planner's Quality); None: none
    /// arrived or were missed then.
    pub quality: Option<f32>,
    /// Percent received over everything counted; None: nothing yet.
    pub quality_total: Option<f32>,
    /// The longest wait between two packets, ms (Mission Planner's "Max time between packets").
    pub max_gap_ms: u64,
    /// Ms since the last packet arrived; None: none yet.
    pub silence_ms: Option<u64>,
    pub radio: Option<LinkRadio>,
    /// By system id, then component id.
    pub senders: Vec<LinkSender>,
    /// The whole seconds of the last [`HISTORY_SECONDS`], oldest first, the last one just ended;
    /// a second with nothing in it is all zeros.
    pub history: Vec<LinkSecond>,
}

struct Sender {
    last_seq: u8,
    packets: u64,
    lost: u64,
    mav_type: Option<MavType>,
    /// (second, received, lost) of the last few seconds.
    recent: VecDeque<(u64, u32, u32)>,
}

/// A system's sequence across its components, to tell whether they share one counter.
#[derive(Default)]
struct System {
    last_seq: u8,
    last_compid: u8,
    /// Packets that came from another component than the one before: all of them, and those whose
    /// number followed straight on from it (one counter for the system).
    switches: u32,
    continued: u32,
}

impl System {
    /// Its components number their packets from one counter (most changes of component follow
    /// on); None: not seen enough changes to tell.
    fn shared(&self) -> Option<bool> {
        (self.switches >= 4).then(|| self.continued * 2 > self.switches)
    }
}

/// Packets missed between `last` and `seq` (a jump of [`MAX_GAP`] or more is a reboot: none).
fn gap(last: u8, seq: u8) -> u32 {
    let g = seq.wrapping_sub(last).wrapping_sub(1);
    if g < MAX_GAP { u32::from(g) } else { 0 }
}

#[derive(Default)]
struct State {
    epoch: u64,
    /// When the link closed, ms (its clock stopped there); None: open.
    closed_ms: Option<f64>,
    /// When counting started, ms; None: nothing counted yet.
    start_ms: Option<f64>,
    seconds: VecDeque<(u64, LinkSecond)>,
    rx_bytes: u64,
    rx_packets: u64,
    lost: u64,
    tx_bytes: u64,
    tx_packets: u64,
    max_gap_ms: u64,
    last_rx_ms: Option<f64>,
    radio: Option<(f64, mavlink::dialects::ardupilotmega::RADIO_STATUS_DATA)>,
    senders: BTreeMap<(u8, u8), Sender>,
    systems: BTreeMap<u8, System>,
}

impl State {
    fn started(&mut self, at_ms: f64) {
        self.start_ms.get_or_insert(at_ms);
    }

    /// Count in the second `at_ms` falls in, made the newest (time going back counts in the newest).
    fn second(&mut self, at_ms: f64, count: impl FnOnce(&mut LinkSecond)) {
        let s = sec(at_ms);
        if self.seconds.back().is_none_or(|(last, _)| *last < s) {
            self.seconds.push_back((s, LinkSecond::default()));
            while self.seconds.front().is_some_and(|(first, _)| *first + HISTORY_SECONDS < s) {
                self.seconds.pop_front();
            }
        }
        if let Some((_, second)) = self.seconds.back_mut() {
            count(second);
        }
    }
}

fn sec(ms: f64) -> u64 {
    (ms.max(0.0) / 1000.0) as u64
}

fn quality(received: u64, lost: u64) -> Option<f32> {
    let total = received + lost;
    (total > 0).then(|| 100.0 * received as f32 / total as f32)
}

/// The link's counters. Cheap to record into from the link threads (a lock and a few adds).
#[derive(Default)]
pub struct LinkStats {
    state: Mutex<State>,
}

impl LinkStats {
    pub fn new() -> Self {
        Self::default()
    }

    /// Note a message received from `h` at `at_ms`.
    pub fn received(&self, h: &MavHeader, m: &MavMessage, at_ms: f64) {
        let Ok(sysid) = u8::try_from(h.system_id) else { return };
        let bytes = wire_size(m) as u32;
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.started(at_ms);
        let s = sec(at_ms);
        // Sequence gaps: the system's when its components share a counter, else the sender's own.
        let system_gap = match st.systems.get_mut(&sysid) {
            Some(sys) => {
                let g = gap(sys.last_seq, h.sequence);
                if sys.last_compid != h.component_id {
                    sys.switches += 1;
                    // Only the very next number counts (gap() is also 0 for a step back).
                    sys.continued += u32::from(h.sequence == sys.last_seq.wrapping_add(1));
                    // The recent past decides: halve both now and then.
                    if sys.switches >= 64 {
                        sys.switches /= 2;
                        sys.continued /= 2;
                    }
                }
                sys.last_seq = h.sequence;
                sys.last_compid = h.component_id;
                Some((sys.shared(), g))
            }
            None => {
                st.systems.insert(
                    sysid,
                    System {
                        last_seq: h.sequence,
                        last_compid: h.component_id,
                        ..Default::default()
                    },
                );
                None
            }
        };
        let lost = match st.senders.get_mut(&(sysid, h.component_id)) {
            Some(sender) => {
                let own = gap(sender.last_seq, h.sequence);
                // Until it is known which, the smaller (a loss is never made up).
                let lost = match system_gap {
                    Some((Some(true), g)) => g,
                    Some((None, g)) => g.min(own),
                    _ => own,
                };
                sender.last_seq = h.sequence;
                sender.packets += 1;
                sender.lost += u64::from(lost);
                match sender.recent.back_mut() {
                    Some((last, r, l)) if *last >= s => {
                        *r += 1;
                        *l += lost;
                    }
                    _ => sender.recent.push_back((s, 1, lost)),
                }
                while sender.recent.front().is_some_and(|(first, ..)| *first + RATE_SECONDS < s) {
                    sender.recent.pop_front();
                }
                lost
            }
            None => {
                let lost = match system_gap {
                    Some((Some(true), g)) => g,
                    _ => 0,
                };
                st.senders.insert(
                    (sysid, h.component_id),
                    Sender {
                        last_seq: h.sequence,
                        packets: 1,
                        mav_type: None,
                        lost: u64::from(lost),
                        recent: VecDeque::from([(s, 1, lost)]),
                    },
                );
                lost
            }
        };
        if let (MavMessage::HEARTBEAT(hb), Some(sender)) = (m, st.senders.get_mut(&(sysid, h.component_id))) {
            sender.mav_type = Some(hb.mavtype);
        }
        let gap = st.last_rx_ms.map(|last| (at_ms - last).max(0.0));
        st.last_rx_ms = Some(at_ms);
        st.rx_bytes += u64::from(bytes);
        st.rx_packets += 1;
        st.lost += u64::from(lost);
        if let Some(gap) = gap {
            st.max_gap_ms = st.max_gap_ms.max(gap as u64);
        }
        if let MavMessage::RADIO_STATUS(r) = m {
            st.radio = Some((at_ms, r.clone()));
        }
        st.second(at_ms, |second| {
            second.rx_bytes += bytes;
            second.rx_packets += 1;
            second.lost += lost;
            if let Some(gap) = gap {
                second.max_gap_ms = Some(second.max_gap_ms.unwrap_or(0).max(gap as u32));
            }
            if let MavMessage::RADIO_STATUS(r) = m {
                second.radio = Some(RadioLevels {
                    rssi: r.rssi,
                    remrssi: r.remrssi,
                    noise: r.noise,
                    remnoise: r.remnoise,
                });
            }
        });
    }

    /// Note a message MCS sent at `at_ms`.
    pub fn sent(&self, m: &MavMessage, at_ms: f64) {
        let bytes = wire_size(m) as u32;
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.started(at_ms);
        st.tx_bytes += u64::from(bytes);
        st.tx_packets += 1;
        st.second(at_ms, |second| {
            second.tx_bytes += bytes;
            second.tx_packets += 1;
        });
    }

    /// Start counting again (a new link, or a log played from elsewhere): another epoch.
    pub fn clear(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        *st = State {
            epoch: st.epoch.wrapping_add(1),
            ..State::default()
        };
    }

    /// The user's Reset of the counting `epoch` (the one a panel shows): false, and nothing
    /// cleared, when another has started since (a new link must not lose what it counted).
    pub fn reset(&self, epoch: u64) -> bool {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.epoch != epoch {
            return false;
        }
        // A closed link stays closed: its clock doesn't start again.
        *st = State {
            epoch: st.epoch.wrapping_add(1),
            closed_ms: st.closed_ms,
            ..State::default()
        };
        true
    }

    /// The link closed at `at_ms` (on its own clock): its totals stay, read as of then.
    pub fn close(&self, at_ms: f64) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).closed_ms = Some(at_ms);
    }

    /// The link up to `now_ms` (on the clock the messages were given with), or to when it closed.
    pub fn snapshot(&self, now_ms: f64) -> LinkStatsSnapshot {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let (epoch, closed) = (st.epoch, st.closed_ms.is_some());
        let Some(start_ms) = st.start_ms else {
            return LinkStatsSnapshot {
                epoch,
                closed,
                ..Default::default()
            };
        };
        let now_ms = st.closed_ms.unwrap_or(now_ms);
        let now_s = sec(now_ms);
        let first_s = sec(start_ms);
        // Whole seconds only: [from, now_s).
        let from = first_s.max(now_s.saturating_sub(HISTORY_SECONDS));
        let mut history = Vec::with_capacity((now_s.saturating_sub(from)) as usize);
        let mut stored = st.seconds.iter().peekable();
        for s in from..now_s {
            while stored.peek().is_some_and(|(at, _)| *at < s) {
                stored.next();
            }
            history.push(match stored.peek() {
                Some((at, second)) if *at == s => *second,
                _ => LinkSecond::default(),
            });
        }
        let window = history.get(history.len().saturating_sub(RATE_SECONDS as usize)..).unwrap_or_default();
        let span = window.len().max(1) as f32;
        let sum = |f: fn(&LinkSecond) -> u32| window.iter().map(|s| f(s) as f32).sum::<f32>() / span;
        let (win_rx, win_lost) = window
            .iter()
            .fold((0u64, 0u64), |(r, l), s| (r + u64::from(s.rx_packets), l + u64::from(s.lost)));

        let senders = st
            .senders
            .iter()
            .map(|(&(sysid, compid), sender)| {
                let recent = sender.recent.iter().filter(|(s, ..)| *s < now_s && *s + RATE_SECONDS >= now_s);
                let (r, l) = recent.fold((0u64, 0u64), |(r, l), (_, rr, ll)| (r + u64::from(*rr), l + u64::from(*ll)));
                LinkSender {
                    sysid,
                    compid,
                    mav_type: sender.mav_type.map(|t| format!("{t:?}").trim_start_matches("MAV_TYPE_").to_string()),
                    packets: sender.packets,
                    lost: sender.lost,
                    quality: quality(r, l),
                    packets_per_sec: r as f32 / span,
                }
            })
            .collect();

        let radio = st.radio.as_ref().map(|(at, r)| {
            let db = |s: u8, n: u8| (f32::from(s) - f32::from(n)) / 1.9;
            LinkRadio {
                levels: RadioLevels {
                    rssi: r.rssi,
                    remrssi: r.remrssi,
                    noise: r.noise,
                    remnoise: r.remnoise,
                },
                local_snr_db: db(r.rssi, r.noise),
                remote_snr_db: db(r.remrssi, r.remnoise),
                rxerrors: r.rxerrors,
                fixed: r.fixed,
                txbuf: r.txbuf,
                age_ms: (now_ms - at).max(0.0) as u64,
            }
        });

        LinkStatsSnapshot {
            epoch,
            closed,
            counted_ms: (now_ms - start_ms).max(0.0) as u64,
            rx_bytes: st.rx_bytes,
            rx_packets: st.rx_packets,
            lost: st.lost,
            tx_bytes: st.tx_bytes,
            tx_packets: st.tx_packets,
            rx_bytes_per_sec: sum(|s| s.rx_bytes),
            rx_packets_per_sec: sum(|s| s.rx_packets),
            tx_bytes_per_sec: sum(|s| s.tx_bytes),
            tx_packets_per_sec: sum(|s| s.tx_packets),
            quality: quality(win_rx, win_lost),
            quality_total: quality(st.rx_packets, st.lost),
            max_gap_ms: st.max_gap_ms,
            silence_ms: st.last_rx_ms.map(|last| (now_ms - last).max(0.0) as u64),
            radio,
            senders,
            history,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mavlink::dialects::ardupilotmega as apm;

    fn hdr(sysid: u32, compid: u8, sequence: u8) -> MavHeader {
        MavHeader {
            system_id: sysid,
            component_id: compid,
            sequence,
        }
    }

    fn hb() -> MavMessage {
        MavMessage::HEARTBEAT(apm::HEARTBEAT_DATA {
            mavtype: apm::MavType::MAV_TYPE_QUADROTOR,
            ..Default::default()
        })
    }

    #[test]
    fn counts_bytes_packets_and_gaps_per_sender() {
        let stats = LinkStats::new();
        // Autopilot: seq 0, 1, (2, 3 lost), 4. A radio on its own ids in between: not a gap.
        stats.received(&hdr(1, 1, 0), &hb(), 0.0);
        stats.received(&hdr(1, 1, 1), &hb(), 100.0);
        stats.received(&hdr(51, 68, 200), &hb(), 150.0);
        stats.received(&hdr(1, 1, 4), &hb(), 400.0);
        stats.sent(&hb(), 500.0);
        let s = stats.snapshot(1000.0);
        assert_eq!((s.rx_packets, s.lost, s.tx_packets), (4, 2, 1));
        assert_eq!(s.rx_bytes, 4 * wire_size(&hb()) as u64);
        assert_eq!(s.max_gap_ms, 250);
        assert_eq!(s.silence_ms, Some(600));
        assert_eq!(s.quality_total, Some(400.0 / 6.0));
        assert_eq!(s.quality, Some(400.0 / 6.0));
        let ap = &s.senders[0];
        assert_eq!((ap.sysid, ap.packets, ap.lost, ap.mav_type.as_deref()), (1, 3, 2, Some("QUADROTOR")));
        assert_eq!((s.senders[1].sysid, s.senders[1].lost), (51, 0));
        assert_eq!(s.history.len(), 1);
        assert_eq!(s.history[0].max_gap_ms, Some(250));
    }

    #[test]
    fn components_sharing_one_counter_lose_nothing_by_taking_turns() {
        let stats = LinkStats::new();
        // Autopilot and ADS-B of system 1 numbered from one counter, alternating; 7 is lost.
        let mut t = 0.0;
        for seq in (0u8..20).filter(|&s| s != 7) {
            stats.received(&hdr(1, if seq % 2 == 0 { 1 } else { 156 }, seq), &hb(), t);
            t += 10.0;
        }
        let s = stats.snapshot(1000.0);
        assert_eq!(s.lost, 1, "{:?}", s.senders);
        // Components with counters of their own: each followed by itself.
        let stats = LinkStats::new();
        for i in 0u8..20 {
            stats.received(&hdr(1, 1, i), &hb(), f64::from(i) * 10.0);
            stats.received(&hdr(1, 154, i.wrapping_add(100)), &hb(), f64::from(i) * 10.0 + 5.0);
        }
        assert_eq!(stats.snapshot(1000.0).lost, 0);
    }

    #[test]
    fn a_wrap_counts_and_a_reboot_does_not() {
        let stats = LinkStats::new();
        stats.received(&hdr(1, 1, 254), &hb(), 0.0);
        stats.received(&hdr(1, 1, 1), &hb(), 10.0); // 255, 0 lost
        stats.received(&hdr(1, 1, 0), &hb(), 20.0); // went back: a reboot, nothing lost
        assert_eq!(stats.snapshot(30.0).lost, 2);
    }

    #[test]
    fn silent_seconds_read_as_zero_and_history_is_capped() {
        let stats = LinkStats::new();
        stats.received(&hdr(1, 1, 0), &hb(), 0.0);
        stats.received(&hdr(1, 1, 1), &hb(), 4_500.0);
        let s = stats.snapshot(5_000.0);
        assert_eq!(s.history.iter().map(|h| h.rx_packets).collect::<Vec<_>>(), vec![1, 0, 0, 0, 1]);
        assert_eq!(s.history[4].max_gap_ms, Some(4_500));
        // Over the last 3 s: one packet.
        assert!((s.rx_packets_per_sec - 1.0 / 3.0).abs() < 1e-6);
        // A link quiet for 3 s has no recent quality, but keeps its total.
        let s = stats.snapshot(9_000.0);
        assert_eq!((s.quality, s.quality_total), (None, Some(100.0)));

        let long = HISTORY_SECONDS as f64 * 1000.0 + 50_000.0;
        stats.received(&hdr(1, 1, 2), &hb(), long);
        let s = stats.snapshot(long + 1000.0);
        assert_eq!(s.history.len() as u64, HISTORY_SECONDS);
        assert_eq!(s.history.last().unwrap().rx_packets, 1);
    }

    #[test]
    fn radio_status_gives_levels_and_snr() {
        let stats = LinkStats::new();
        let radio = MavMessage::RADIO_STATUS(apm::RADIO_STATUS_DATA {
            rssi: 200,
            remrssi: 181,
            noise: 10,
            remnoise: 0,
            txbuf: 90,
            ..Default::default()
        });
        stats.received(&hdr(51, 68, 0), &radio, 200.0);
        let s = stats.snapshot(1200.0);
        let r = s.radio.unwrap();
        assert_eq!((r.levels.rssi, r.txbuf, r.age_ms), (200, 90, 1000));
        assert!((r.local_snr_db - 100.0).abs() < 1e-4);
        assert!((r.remote_snr_db - 95.263_16).abs() < 1e-3);
        assert_eq!(s.history[0].radio.map(|l| l.remrssi), Some(181));
    }

    #[test]
    fn components_with_their_own_counters_stepping_back_are_not_one_counter() {
        // Two components, own counters, interleaved so each change of component steps one back
        // (gap() 0, but not the next number): never taken for one counter, nothing lost.
        let stats = LinkStats::new();
        let mut t = 0.0;
        let mut feed = |compid: u8, seq: u8| {
            stats.received(&hdr(1, compid, seq), &hb(), t);
            t += 10.0;
        };
        for i in 0..4 {
            feed(1, i);
            feed(2, i);
        }
        for i in 4..14 {
            feed(1, i);
        }
        feed(2, 4);
        feed(1, 14);
        assert_eq!(stats.snapshot(1000.0).lost, 0);
    }

    #[test]
    fn clear_starts_over() {
        let stats = LinkStats::new();
        stats.received(&hdr(1, 1, 0), &hb(), 0.0);
        stats.clear();
        let s = stats.snapshot(5000.0);
        assert_eq!(
            s,
            LinkStatsSnapshot {
                epoch: 1,
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_closed_link_reads_as_of_when_it_closed() {
        let stats = LinkStats::new();
        stats.received(&hdr(1, 1, 0), &hb(), 0.0);
        stats.received(&hdr(1, 1, 1), &hb(), 120_000.0);
        stats.close(120_500.0);
        // Asked later on another clock (a played log's time gone back to the app's): unchanged.
        let s = stats.snapshot(10_000.0);
        assert!(s.closed);
        assert_eq!((s.counted_ms, s.silence_ms, s.rx_packets), (120_500, Some(500), 2));
        assert_eq!(stats.snapshot(900_000.0), s);
    }

    #[test]
    fn reset_clears_only_the_counting_it_names() {
        let stats = LinkStats::new();
        stats.received(&hdr(1, 1, 0), &hb(), 0.0);
        let shown = stats.snapshot(1000.0).epoch;
        // A new link meanwhile: a Reset of the old one's numbers leaves it alone.
        stats.clear();
        stats.received(&hdr(2, 1, 0), &hb(), 0.0);
        assert!(!stats.reset(shown));
        assert_eq!(stats.snapshot(1000.0).rx_packets, 1);
        let shown = stats.snapshot(1000.0).epoch;
        assert!(stats.reset(shown));
        assert_eq!(stats.snapshot(1000.0).rx_packets, 0);
        // Reset after the link closed: still closed.
        stats.close(2000.0);
        assert!(stats.reset(stats.snapshot(3000.0).epoch));
        assert!(stats.snapshot(3000.0).closed);
    }
}
