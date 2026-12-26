//! Live graphs (DATA > Tuning, Gyro / Accel): the recent history of the values the UI graphs, one
//! sample per message that carries them, at the time it arrived (the log's time while one plays).
//!
//! The UI asks for new samples a few times a second, naming the values ([`Graphs::read`]). Asking
//! is what starts recording a value; one nobody asked for in [`KEEP`] is forgotten, so there is
//! nothing to turn off and a panel hidden for a while still has its past.
//!
//! A vehicle sends most of these only 2 to 10 times a second. Asking with a rate makes the hub
//! ask the vehicle to send the messages behind the values that often (SET_MESSAGE_INTERVAL), and
//! put them back to its own rate once no graph asked for [`RATE_LEASE`].

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use mavlink::dialects::ardupilotmega::{MavCmd, MavMessage};
use serde::{Deserialize, Serialize};

use crate::modes::Firmware;
use crate::sources;

/// How far back a value's samples are kept.
const HISTORY_MS: f64 = 10.0 * 60_000.0;
/// Samples kept per value (caps memory for a message sent very fast): 10 minutes at 50 Hz.
const MAX_SAMPLES: usize = 30_000;
/// Values recorded at once, over all vehicles (caps memory and work per message).
const MAX_SERIES: usize = 128;
/// A value nobody asked for this long is no longer recorded.
const KEEP: Duration = Duration::from_secs(10 * 60);
/// A rate nobody asked for this long goes back to the vehicle's own.
const RATE_LEASE: Duration = Duration::from_secs(10);
/// The fastest rate asked of a vehicle.
const MAX_HZ: u16 = 50;
/// A rate the vehicle denies is halved (ArduPlane at its usual 50 Hz loop denies 50), down to this.
const LOWEST_HZ: u16 = 10;
/// Waiting for the vehicle to acknowledge a rate, and how often it is sent before giving up.
const ACK_WAIT: Duration = Duration::from_millis(1500);
const TRIES: u8 = 3;

/// What a graph wants: the new samples of these values.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRequest {
    pub sysid: u8,
    /// Readout, source or `named:` ids.
    pub ids: Vec<String>,
    /// `GraphSamples.next` of the last answer (0: everything kept).
    pub after: u64,
    /// Ask the vehicle to send these values this often (at most 50); null: as it does already.
    pub hz: Option<u16>,
}

/// The samples of the values a graph asked for.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphSamples {
    /// Changes when the history starts over (another link, a jump in a played log): samples got
    /// before are of another time.
    pub epoch: u32,
    /// The time now, ms on the samples' clock (it stands still while a played log is paused).
    pub now: f64,
    /// Ask for samples after this next time.
    pub next: u64,
    /// One per id asked for, in that order.
    pub series: Vec<GraphSeries>,
}

/// New samples of one value, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GraphSeries {
    /// When, ms.
    pub t: Vec<f64>,
    /// SI, or the value's fixed unit.
    pub v: Vec<f64>,
}

struct Sample {
    seq: u64,
    t: f64,
    v: f64,
}

struct Series {
    samples: VecDeque<Sample>,
    asked: Instant,
}

/// A message's rate on one vehicle.
struct Rate {
    hz: u16,
    asked: Instant,
    /// What the vehicle allows, as far as known: half the last one it denied.
    limit: u16,
    /// The rate the vehicle was told (0: its own), once it was.
    told: Option<u16>,
    tries: u8,
}

/// The rates of one vehicle. Its acks don't say which message they are for, so they are sent one
/// at a time.
#[derive(Default)]
struct Rates {
    messages: BTreeMap<u32, Rate>,
    waiting: Option<(u32, u16, Instant)>,
}

/// A vehicle's answer to a rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateAnswer {
    Accepted,
    /// Too fast, or it has no such message: it doesn't say which.
    Denied,
    Failed,
}

#[derive(Default)]
struct State {
    series: BTreeMap<(u8, String), Series>,
    rates: BTreeMap<u8, Rates>,
    /// The fastest rate a vehicle took after denying a faster one, for its other messages.
    limits: BTreeMap<u8, u16>,
    seq: u64,
    epoch: u32,
}

#[derive(Default)]
pub struct Graphs {
    state: Mutex<State>,
}

impl Graphs {
    /// The samples asked for; from now on the values are recorded and the rate is wanted.
    pub fn read(&self, req: &GraphRequest, firmware: Firmware, now: f64) -> GraphSamples {
        self.read_at(req, firmware, now, Instant::now())
    }

    fn read_at(&self, req: &GraphRequest, firmware: Firmware, now: f64, at: Instant) -> GraphSamples {
        let mut guard = self.lock();
        let s = &mut *guard;
        s.series.retain(|_, x| at.saturating_duration_since(x.asked) < KEEP);
        let mut series = Vec::with_capacity(req.ids.len());
        for id in &req.ids {
            let key = (req.sysid, id.clone());
            let Some(x) = s.series.get_mut(&key) else {
                if s.series.len() < MAX_SERIES && sources::is_graphed(id) {
                    s.series.insert(
                        key,
                        Series {
                            samples: VecDeque::new(),
                            asked: at,
                        },
                    );
                }
                series.push(GraphSeries::default());
                continue;
            };
            x.asked = at;
            let new = x.samples.range(x.samples.partition_point(|p| p.seq <= req.after)..);
            let (t, v) = new.map(|p| (p.t, p.v)).unzip();
            series.push(GraphSeries { t, v });
        }
        if let Some(hz) = req.hz.map(|hz| hz.clamp(1, MAX_HZ)) {
            let rates = s.rates.entry(req.sysid).or_default();
            for msg in req.ids.iter().flat_map(|id| sources::messages_of(id, firmware)) {
                let r = rates.messages.entry(msg).or_insert(Rate {
                    hz,
                    asked: at,
                    limit: MAX_HZ,
                    told: None,
                    tries: 0,
                });
                // Two graphs of one message: the faster wins, until it stops asking.
                if hz >= r.hz || at.saturating_duration_since(r.asked) >= RATE_LEASE / 5 {
                    if r.hz != hz {
                        r.tries = 0;
                    }
                    (r.hz, r.asked) = (hz, at);
                }
            }
        }
        GraphSamples {
            epoch: s.epoch,
            now,
            next: s.seq,
            series,
        }
    }

    /// Note the values message `m` of vehicle `sysid` carries. `value`: a value now.
    pub fn record(&self, sysid: u8, m: &MavMessage, t: f64, value: impl Fn(&str) -> Option<f64>) {
        let mut guard = self.lock();
        let s = &mut *guard;
        let first = (sysid, String::new());
        for ((_, id), series) in s.series.range_mut(first..).take_while(|((of, _), _)| *of == sysid) {
            let heard = sources::carries(m, id);
            if heard == Some(false) {
                continue;
            }
            let Some(v) = value(id) else { continue };
            // Worked out from several messages: when it changes, and every heartbeat.
            if heard.is_none() && !matches!(m, MavMessage::HEARTBEAT(_)) && series.samples.back().is_some_and(|p| p.v == v) {
                continue;
            }
            s.seq += 1;
            series.samples.push_back(Sample { seq: s.seq, t, v });
            while series.samples.len() > MAX_SAMPLES || series.samples.front().is_some_and(|p| t - p.t > HISTORY_MS) {
                series.samples.pop_front();
            }
        }
    }

    /// The next rate to ask vehicle `sysid` for: (message id, rate; 0 = its own). Call on each of
    /// its heartbeats and after [`Graphs::acked`].
    pub fn next_rate(&self, sysid: u8) -> Option<(u32, u16)> {
        self.next_rate_at(sysid, Instant::now())
    }

    fn next_rate_at(&self, sysid: u8, at: Instant) -> Option<(u32, u16)> {
        let mut s = self.lock();
        let limit = s.limits.get(&sysid).copied().unwrap_or(MAX_HZ);
        let rates = s.rates.get_mut(&sysid)?;
        if let Some((_, _, since)) = rates.waiting {
            if at.saturating_duration_since(since) < ACK_WAIT {
                return None;
            }
            rates.waiting = None; // lost: sent again below
        }
        for r in rates.messages.values_mut() {
            if r.hz != 0 && at.saturating_duration_since(r.asked) >= RATE_LEASE {
                (r.hz, r.tries) = (0, 0);
            }
        }
        // Back at its own rate (or it never answered): nothing left to do for it.
        rates.messages.retain(|_, r| r.hz != 0 || (r.told != Some(0) && r.tries < TRIES));
        let wanted = |r: &Rate| r.hz.min(r.limit).min(limit);
        let next = rates.messages.iter_mut().find(|(_, r)| r.told != Some(wanted(r)) && r.tries < TRIES);
        let Some((&msg, r)) = next else {
            if rates.messages.is_empty() {
                s.rates.remove(&sysid);
            }
            return None;
        };
        r.tries += 1;
        let hz = wanted(r);
        rates.waiting = Some((msg, hz, at));
        Some((msg, hz))
    }

    /// The vehicle answered a SET_MESSAGE_INTERVAL: that rate isn't asked for again, a slower one
    /// if it was denied. True when it was one of these.
    pub fn acked(&self, sysid: u8, answer: RateAnswer) -> bool {
        let mut guard = self.lock();
        let s = &mut *guard;
        let Some(rates) = s.rates.get_mut(&sysid) else { return false };
        let Some((msg, hz, _)) = rates.waiting.take() else { return false };
        if let Some(r) = rates.messages.get_mut(&msg) {
            if answer == RateAnswer::Denied && hz / 2 >= LOWEST_HZ {
                (r.limit, r.tries) = (hz / 2, 0);
            } else {
                r.told = Some(hz);
                if answer == RateAnswer::Accepted && hz != 0 && hz == r.limit {
                    s.limits.insert(sysid, hz);
                }
            }
        }
        true
    }

    /// The messages `sysid` sends faster than by itself, to put back before the link closes.
    pub fn take_raised(&self) -> Vec<(u8, u32)> {
        let rates = std::mem::take(&mut self.lock().rates);
        rates
            .into_iter()
            .flat_map(|(sysid, r)| {
                r.messages
                    .into_iter()
                    .filter(|(_, r)| r.tries > 0 || r.told.is_some())
                    .map(move |(msg, _)| (sysid, msg))
            })
            .collect()
    }

    /// Forget the samples (the link closed, or a played log jumped).
    pub fn clear(&self) {
        let mut s = self.lock();
        s.series.values_mut().for_each(|x| x.samples.clear());
        s.rates.clear();
        s.limits.clear();
        s.epoch = s.epoch.wrapping_add(1);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The COMMAND_LONG asking for message `msg` at `hz` (0: the vehicle's own rate).
pub fn rate_command(msg: u32, hz: u16) -> (MavCmd, [f32; 7]) {
    let interval_us = if hz == 0 { 0.0 } else { 1e6 / f32::from(hz) };
    (MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL, [msg as f32, interval_us, 0., 0., 0., 0., 0.])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLANE: Firmware = Firmware::ArduPlane;

    fn attitude() -> MavMessage {
        MavMessage::ATTITUDE(Default::default())
    }
    fn imu() -> MavMessage {
        MavMessage::RAW_IMU(Default::default())
    }
    fn ask(ids: &[&str], after: u64, hz: Option<u16>) -> GraphRequest {
        GraphRequest {
            sysid: 1,
            ids: ids.iter().map(|s| s.to_string()).collect(),
            after,
            hz,
        }
    }

    #[test]
    fn a_value_is_sampled_by_its_own_message_once_asked_for() {
        let g = Graphs::default();
        g.record(1, &attitude(), 0.0, |_| Some(9.0));
        assert_eq!(
            g.read(&ask(&["pitch", "imu1GyroX"], 0, None), PLANE, 1.0).series,
            vec![GraphSeries::default(); 2],
            "not recorded before"
        );
        g.record(1, &attitude(), 10.0, |_| Some(1.0));
        g.record(1, &imu(), 12.0, |_| Some(2.0));
        g.record(2, &attitude(), 15.0, |_| Some(7.0)); // another vehicle
        g.record(1, &attitude(), 20.0, |_| Some(1.0));
        let r = g.read(&ask(&["pitch", "imu1GyroX"], 0, None), PLANE, 25.0);
        assert_eq!(
            r.series[0],
            GraphSeries {
                t: vec![10.0, 20.0],
                v: vec![1.0, 1.0]
            },
            "an unchanged value is a sample too"
        );
        assert_eq!(r.series[1], GraphSeries { t: vec![12.0], v: vec![2.0] });
        // Only what is new.
        g.record(1, &attitude(), 30.0, |_| Some(3.0));
        let r = g.read(&ask(&["pitch", "imu1GyroX"], r.next, None), PLANE, 31.0);
        assert_eq!((r.series[0].t.as_slice(), r.series[1].t.len()), ([30.0].as_slice(), 0));
    }

    #[test]
    fn a_worked_out_value_is_sampled_when_it_changes_and_each_heartbeat() {
        let g = Graphs::default();
        let req = ask(&["distHome"], 0, None);
        g.read(&req, PLANE, 0.0);
        let hb = MavMessage::HEARTBEAT(Default::default());
        for (t, m, v) in [(1.0, attitude(), 5.0), (2.0, imu(), 5.0), (3.0, hb, 5.0), (4.0, imu(), 6.0)] {
            g.record(1, &m, t, |_| Some(v));
        }
        assert_eq!(g.read(&req, PLANE, 5.0).series[0].t, [1.0, 3.0, 4.0]);
    }

    #[test]
    fn history_is_bounded_forgotten_and_starts_over() {
        let g = Graphs::default();
        let req = ask(&["pitch", "noSuchValue", "modeName"], 0, None);
        let t0 = Instant::now();
        let first = g.read_at(&req, PLANE, 0.0, t0);
        g.record(1, &attitude(), 0.0, |_| Some(1.0));
        g.record(1, &attitude(), HISTORY_MS + 1.0, |_| Some(2.0));
        let r = g.read_at(&req, PLANE, 0.0, t0);
        assert_eq!(r.series[0].v, [2.0], "older than the history");
        assert!(r.series[1].v.is_empty() && r.series[2].v.is_empty(), "unknown, and words");
        g.clear();
        let r = g.read_at(&req, PLANE, 0.0, t0);
        assert!(r.epoch != first.epoch && r.series[0].v.is_empty());
        g.record(1, &attitude(), 5.0, |_| Some(3.0));
        assert_eq!(g.read_at(&req, PLANE, 0.0, t0).series[0].v, [3.0], "still recorded on the next link");
        assert!(g.read_at(&req, PLANE, 0.0, t0 + KEEP).series[0].v.is_empty(), "nobody asked for long");
    }

    #[test]
    fn rates_are_asked_for_one_at_a_time_and_put_back() {
        let g = Graphs::default();
        let t0 = Instant::now();
        let s = |n: f32| t0 + Duration::from_secs_f32(n);
        assert_eq!(g.next_rate_at(1, t0), None);
        g.read_at(&ask(&["imu1GyroX", "imu1AccZ", "imu2GyroX"], 0, None), PLANE, 0.0, t0);
        assert_eq!(g.next_rate_at(1, t0), None, "no rate wanted");
        g.read_at(&ask(&["imu1GyroX", "imu1AccZ", "imu2GyroX"], 0, Some(200)), PLANE, 0.0, t0);
        assert_eq!(g.next_rate_at(1, s(0.0)), Some((27, 50)), "RAW_IMU, at most 50 Hz");
        assert_eq!(g.next_rate_at(1, s(0.5)), None, "waiting for the ack");
        assert_eq!(g.next_rate_at(1, s(2.0)), Some((27, 50)), "lost: again");
        assert!(g.acked(1, RateAnswer::Accepted));
        assert_eq!(g.next_rate_at(1, s(2.1)), Some((116, 50)), "SCALED_IMU2");
        assert!(g.acked(1, RateAnswer::Accepted) && !g.acked(1, RateAnswer::Accepted));
        assert_eq!(g.next_rate_at(1, s(2.2)), None, "all told");
        // A slower rate after the faster graph stopped asking.
        g.read_at(&ask(&["imu1GyroX"], 0, Some(10)), PLANE, 0.0, s(5.0));
        assert_eq!(g.next_rate_at(1, s(5.1)), Some((27, 10)));
        assert!(g.acked(1, RateAnswer::Accepted));
        // Nobody asks any more: back to the vehicle's own, then nothing left.
        assert_eq!(g.next_rate_at(1, s(10.5)), Some((116, 0)));
        assert!(g.acked(1, RateAnswer::Accepted));
        assert_eq!(g.next_rate_at(1, s(15.5)), Some((27, 0)));
        assert!(g.acked(1, RateAnswer::Accepted));
        assert_eq!(g.next_rate_at(1, s(16.0)), None);
        assert!(g.take_raised().is_empty());
    }

    #[test]
    fn a_denied_rate_is_halved_and_the_other_messages_start_from_what_was_accepted() {
        let g = Graphs::default();
        let t = Instant::now();
        let ids = ["imu1GyroX", "imu2GyroX", "imu3GyroX"];
        g.read_at(&ask(&ids, 0, Some(50)), PLANE, 0.0, t);
        assert_eq!(g.next_rate_at(1, t), Some((27, 50)));
        g.acked(1, RateAnswer::Denied); // "too fast. Increase SCHED_LOOP_RATE"
        assert_eq!(g.next_rate_at(1, t), Some((27, 25)));
        g.acked(1, RateAnswer::Accepted);
        assert_eq!(g.next_rate_at(1, t), Some((116, 25)), "not denied once per message");
        // One it doesn't have: given up, and the limit of the others stays.
        g.acked(1, RateAnswer::Denied);
        assert_eq!(g.next_rate_at(1, t), Some((116, 12)));
        g.acked(1, RateAnswer::Denied);
        assert_eq!(g.next_rate_at(1, t), Some((129, 25)));
        g.acked(1, RateAnswer::Accepted);
        assert_eq!(g.next_rate_at(1, t), None);
        // A slower one is as asked.
        g.read_at(&ask(&ids[..1], 0, Some(10)), PLANE, 0.0, t + RATE_LEASE / 2);
        assert_eq!(g.next_rate_at(1, t + RATE_LEASE / 2), Some((27, 10)));
    }

    #[test]
    fn a_vehicle_that_never_answers_is_not_asked_for_ever() {
        let g = Graphs::default();
        let t0 = Instant::now();
        let mut sent = 0;
        for i in 0..20 {
            let at = t0 + Duration::from_secs(2 * i);
            g.read_at(&ask(&["pitch"], 0, Some(25)), PLANE, 0.0, at);
            sent += usize::from(g.next_rate_at(1, at).is_some());
        }
        assert_eq!(sent, usize::from(TRIES));
        assert_eq!(g.take_raised(), [(1, 30)], "it may have heard: put back when the link closes");
    }

    #[test]
    fn rate_command_is_an_interval() {
        assert_eq!(rate_command(30, 25), (MavCmd::MAV_CMD_SET_MESSAGE_INTERVAL, [30., 40_000., 0., 0., 0., 0., 0.]));
        assert_eq!(rate_command(30, 0).1[1], 0.0);
    }
}
