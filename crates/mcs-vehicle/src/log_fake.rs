//! A vehicle's onboard logs over MAVLink's log messages, for the loopback tests, ipc_tests and the
//! `sim_vehicle` example: no I/O, [`FakeLogs::handle`] takes a request and [`FakeLogs::send`] gives
//! what the vehicle sends next. Behaves as ArduPilot does: requests while it is sending are dropped,
//! a request's first packet goes out at once, numbers start at 1, a packet not full is the end.

use mavlink::dialects::ardupilotmega::{self as apm, MavMessage};

use crate::log_download::CHUNK;

/// A log served: its bytes and when it was written (s since 1970, 0: unknown).
pub struct FakeLog {
    pub data: Vec<u8>,
    pub time_utc: u32,
}

#[derive(Default)]
pub struct FakeLogs {
    /// The oldest first.
    pub logs: Vec<FakeLog>,
    /// As PX4: numbers start at 0 and a request past the end isn't answered.
    pub px4: bool,
    /// What each request for data costs the vehicle before it sends (its look at the card).
    pub request_delay: std::time::Duration,
    /// Bytes listed beyond each log's own, as when the vehicle can't read the end of a file.
    pub listed_extra: usize,
    /// Requests for data taken (not those dropped while sending).
    pub requests: usize,
    /// Being sent: log index, offset, bytes left of the request.
    sending: Option<(usize, usize, usize)>,
}

impl FakeLogs {
    pub fn new(logs: Vec<FakeLog>) -> Self {
        FakeLogs { logs, ..Default::default() }
    }

    fn first(&self) -> usize {
        usize::from(!self.px4)
    }

    /// Whether more is to be sent ([`FakeLogs::send`]).
    pub fn busy(&self) -> bool {
        self.sending.is_some()
    }

    /// What the vehicle answers at once to a message from the ground station.
    pub fn handle(&mut self, m: &MavMessage) -> Vec<MavMessage> {
        match m {
            MavMessage::LOG_REQUEST_LIST(r) if !self.busy() => {
                let (first, n) = (self.first(), self.logs.len());
                let entry = |id: usize, size: usize, time_utc: u32| {
                    MavMessage::LOG_ENTRY(apm::LOG_ENTRY_DATA {
                        time_utc,
                        size: size as u32,
                        id: id as u16,
                        num_logs: n as u16,
                        last_log_num: n as u16,
                    })
                };
                if n == 0 {
                    return vec![entry(0, 0, 0)];
                }
                let wanted = r.start as usize..=r.end as usize;
                let numbered = self.logs.iter().enumerate().map(|(i, l)| (i + first, l));
                numbered
                    .filter(|(id, _)| wanted.contains(id))
                    .map(|(id, l)| entry(id, l.data.len() + self.listed_extra, l.time_utc))
                    .collect()
            }
            MavMessage::LOG_REQUEST_DATA(r) if !self.busy() => {
                self.requests += 1;
                std::thread::sleep(self.request_delay);
                let index = (r.id as usize).checked_sub(self.first());
                let Some((index, log)) = index.and_then(|i| Some((i, self.logs.get(i)?))) else {
                    return Vec::new();
                };
                let left = log.data.len().saturating_sub(r.ofs as usize);
                if self.px4 && left == 0 {
                    return Vec::new();
                }
                self.sending = Some((index, r.ofs as usize, left.min(r.count as usize)));
                self.send().into_iter().collect()
            }
            MavMessage::LOG_REQUEST_END(_) => {
                self.sending = None;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The next packet of the log being sent.
    pub fn send(&mut self) -> Option<MavMessage> {
        let (index, ofs, left) = self.sending?;
        let n = left.min(CHUNK as usize);
        let mut data = [0; CHUNK as usize];
        if let Some(log) = self.logs.get(index) {
            for (to, from) in data.iter_mut().zip(log.data.iter().skip(ofs).take(n)) {
                *to = *from;
            }
        }
        self.sending = (n == CHUNK as usize && left > n).then_some((index, ofs + n, left - n));
        Some(MavMessage::LOG_DATA(apm::LOG_DATA_DATA {
            ofs: ofs as u32,
            id: (index + self.first()) as u16,
            count: n as u8,
            data,
        }))
    }
}
