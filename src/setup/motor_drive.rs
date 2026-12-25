//! Motor Test's manual throttle, the part that talks to the vehicle: a thread that keeps the
//! motors at the slider's value and stops them by itself as soon as nobody is there to: the page
//! closed or no longer drawn, another vehicle or connection, an error, the test ended.
//!
//! Each command runs the motor for [`TIMEOUT`] only and the next is sent well before, so the
//! motors also stop that soon after MCS stops sending (it hung or ended, the link is lost).
//!
//! ArduPilot has no command for all motors: each gets the value in turn, one motor test command
//! each. ArduCopter's motor test writes only the addressed motor's output and leaves the others at
//! what they were last sent until the test ends (motor_test.cpp), so all run at it together. Ending
//! the test stops every motor.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::Context;
use mcs_vehicle::calibration::SetupCommand;
use mcs_vehicle::hub::Hub;

/// How long a command runs the motor, s.
pub const TIMEOUT: f32 = 2.0;
const KEEPALIVE: Duration = Duration::from_millis(500);
/// How often the slider is looked at.
const TICK: Duration = Duration::from_millis(50);
/// Not drawn for this long: nobody sees the page (the window minimized, or stuck).
const UNSEEN: Duration = Duration::from_millis(1000);
/// After a start or a stop, a disarmed report counts from this long after it (heartbeats come at
/// 1 Hz; one sent before the command arrived must not count).
pub const SETTLE: Duration = Duration::from_millis(1500);
/// A send begun this shortly before a stop may reach the vehicle after it.
const TOGETHER: Duration = Duration::from_millis(100);

/// How it ended.
enum End {
    /// The page ended it, and sent the stop itself.
    Page,
    /// The vehicle's own end, or the link is another one: nothing to stop.
    Over(String),
    Stop(String),
}

struct Shared {
    /// The page last drew it.
    seen: Instant,
    /// Ended by the page.
    over: Option<Instant>,
    /// Its thread is done; what to say.
    ended: Option<Option<String>>,
}

/// One go at it. Dropped: over.
pub struct Drive {
    hub: Arc<Hub>,
    pub sysid: u8,
    link: u64,
    pwm: Arc<AtomicU16>,
    shared: Arc<Mutex<Shared>>,
}

fn lock(s: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drive {
    /// Start `motors` (test order) at `pwm`.
    pub fn start(ctx: &Context, hub: Arc<Hub>, sysid: u8, motors: Vec<u8>, pwm: u16) -> Result<Self, String> {
        let me = Self {
            link: hub.link_id(),
            hub: hub.clone(),
            sysid,
            pwm: Arc::new(AtomicU16::new(pwm)),
            shared: Arc::new(Mutex::new(Shared {
                seen: Instant::now(),
                over: None,
                ended: None,
            })),
        };
        let (pwm, shared, link, ctx) = (me.pwm.clone(), me.shared.clone(), me.link, ctx.clone());
        let work = move || {
            /// However the thread ends, a panic included, the page learns of it.
            struct Tell(Arc<Mutex<Shared>>, Context);
            impl Drop for Tell {
                fn drop(&mut self) {
                    let mut s = lock(&self.0);
                    if s.ended.is_none() {
                        s.ended = Some(Some("Manual throttle stopped: see the log.".into()));
                    }
                    drop(s);
                    self.1.request_repaint();
                }
            }
            let _tell = Tell(shared.clone(), ctx);
            let (end, sent) = drive(&hub, sysid, link, &motors, &pwm, &shared);
            let stop = || _ = hub.setup_command(sysid, SetupCommand::MotorTestStop);
            let say = match end {
                End::Page => {
                    let over = lock(&shared).over;
                    // Its last command may have followed the page's stop: stop again.
                    if over.is_some_and(|over| sent + TOGETHER >= over) && hub.link_id() == link {
                        stop();
                    }
                    None
                }
                End::Over(why) => Some(why),
                End::Stop(why) => {
                    stop();
                    Some(why)
                }
            };
            lock(&shared).ended = Some(say);
        };
        let spawned = std::thread::Builder::new().name("manual throttle".into()).spawn(work);
        spawned.map(|_| me).map_err(|e| e.to_string())
    }

    /// Drawn now, with the slider here.
    pub fn seen(&self, pwm: u16) {
        self.pwm.store(pwm, Ordering::Relaxed);
        lock(&self.shared).seen = Instant::now();
    }

    /// Whether it ended by itself, and what to say of it.
    pub fn ended(&self) -> Option<Option<String>> {
        lock(&self.shared).ended.clone()
    }

    /// Send nothing more. The caller stops the motors ([`Drive::stop`], or its own command).
    pub fn end(&self) {
        lock(&self.shared).over.get_or_insert_with(Instant::now);
    }

    /// Stop the motors now, without waiting for the vehicle's answer.
    pub fn stop(self) {
        self.end();
        if self.ended().is_some() || self.hub.link_id() != self.link {
            return;
        }
        let (hub, sysid) = (self.hub.clone(), self.sysid);
        let stop = move || _ = hub.setup_command(sysid, SetupCommand::MotorTestStop);
        // Can't be started: the motors end by themselves, nothing more being sent.
        if let Err(e) = std::thread::Builder::new().name("motor stop".into()).spawn(stop) {
            log::error!("motor stop: {e}");
        }
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        self.end();
    }
}

/// Until it ends: how, and when the last command began.
fn drive(hub: &Hub, sysid: u8, link: u64, motors: &[u8], pwm: &AtomicU16, shared: &Mutex<Shared>) -> (End, Instant) {
    let start = Instant::now();
    let mut began = start;
    let ends = || {
        let s = lock(shared);
        if s.over.is_some() {
            return Some(End::Page);
        }
        if hub.link_id() != link {
            return Some(End::Over("Manual throttle stopped: the connection changed.".into()));
        }
        if s.seen.elapsed() > UNSEEN {
            return Some(End::Stop("Manual throttle stopped: its page was no longer shown.".into()));
        }
        drop(s);
        // It disarms when a test ends: never start it again.
        let disarmed = hub.vehicle_snapshot(sysid).is_none_or(|v| !v.armed);
        (start.elapsed() >= SETTLE && disarmed).then(|| End::Over("The vehicle ended the manual throttle test.".into()))
    };
    // The round that starts the test; after it, updates.
    let mut first = true;
    let mut last = None::<(u16, Instant)>;
    loop {
        if let Some(end) = ends() {
            return (end, began);
        }
        let value = pwm.load(Ordering::Relaxed);
        if last.is_none_or(|(v, at)| v != value || at.elapsed() >= KEEPALIVE) {
            let starting = last.is_none();
            last = Some((value, Instant::now()));
            for motor in motors {
                if let Some(end) = ends() {
                    return (end, began);
                }
                began = Instant::now();
                let command = SetupCommand::MotorPwm {
                    motor: *motor,
                    pwm: value.into(),
                    timeout: TIMEOUT,
                    update: !std::mem::take(&mut first),
                };
                if let Err(e) = hub.setup_command(sysid, command) {
                    let what = if starting { "Manual throttle" } else { "Manual throttle stopped" };
                    return (End::Stop(format!("{what}: {e}")), began);
                }
            }
        }
        std::thread::sleep(TICK);
    }
}
