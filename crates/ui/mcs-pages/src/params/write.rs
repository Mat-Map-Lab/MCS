//! Writing: one parameter straight away (the vehicle's setup pages), or the edits held in the
//! parameter tree. Written means the vehicle reported the new value back.

use mcs_ui::i18n::Msg;
use mcs_ui::{msg, tr};
use std::sync::Arc;

use mcs_vehicle::calibration::SetupCommand;
use mcs_vehicle::modes::Firmware;
use mcs_vehicle::params;
use mcs_vehicle::wait::finish;

use super::{Component, Params, Target, View, Writing, close, natural, number};

const ANOTHER: Msg = msg!("Another vehicle or parameter list is shown now: not written");
const TITLE: Msg = msg!("Write Params");

impl Params {
    /// Write one parameter now, on the list shown. Asks first while the vehicle is armed or when
    /// the value is outside its documented range. A newer change while one is on its way waits for
    /// it (only the newest counts). What fails is said in a toast.
    pub fn write(&self, name: &str, value: f64) {
        if !self.may_write() {
            return;
        }
        let target = {
            let mut s = self.state();
            let Some(target) = s.view.target().filter(|_| s.view.editable()) else {
                drop(s);
                self.problem(tr!("{name}: Vehicle not connected", name));
                return;
            };
            let now = Arc::make_mut(&mut s.view.now);
            let busy = now.get_mut(&(target, name.to_string()));
            if let Some(w) = busy {
                *w = Writing { value, next: true };
                return;
            }
            now.insert((target, name.into()), Writing { value, next: false });
            target
        };
        self.check_then_send(target, name.into(), value);
    }

    /// Write parameters that belong together (a servo's trim and ends, a roll gain and its pitch
    /// twin), in this order, asking once: while the vehicle is armed, or when a value is outside its
    /// documented range.
    pub fn write_together(&self, changes: Vec<(String, f64)>) {
        if !self.may_write() {
            return;
        }
        let v = self.view();
        let changes: Vec<_> = changes.into_iter().filter(|(n, x)| v.value(n).is_some_and(|now| now != *x)).collect();
        if let [(name, value)] = &changes[..] {
            self.write(name, *value);
            return;
        }
        if changes.is_empty() {
            return;
        }
        let warnings = together_warnings(&v, &changes);
        if warnings.is_empty() {
            self.send_together(changes);
            return;
        }
        let list: Vec<_> = changes
            .iter()
            .map(|(n, x)| tr!("{name} to {value}", name = n, value = number(*x, false)))
            .collect();
        let text = format!("{}\n\n{}", tr!("Set {list}?", list = list.join(", ")), warnings.join("\n"));
        self.ask(TITLE.tr(), text, move |me| me.send_together(changes));
    }

    fn send_together(&self, changes: Vec<(String, f64)>) {
        let (target, free, busy) = {
            let mut s = self.state();
            let Some(target) = s.view.target().filter(|_| s.view.editable()) else {
                drop(s);
                self.problem(tr!("Vehicle not connected"));
                return;
            };
            let now = Arc::make_mut(&mut s.view.now);
            let is_free = |c: &(String, f64)| !now.contains_key(&(target, c.0.clone()));
            let (free, busy): (Vec<_>, Vec<_>) = changes.into_iter().partition(is_free);
            for (name, value) in &free {
                let w = Writing { value: *value, next: false };
                now.insert((target, name.clone()), w);
            }
            (target, free, busy)
        };
        for (name, value) in busy {
            self.write(&name, value);
        }
        self.away_async("param-write", move |me| async move {
            for (name, value) in free {
                let r = me.write_to(target, &name, value).await.map(|_| ());
                me.done(target, name, r);
            }
        });
    }

    /// Set or clear one bit, on top of the value being written: two quick clicks keep each
    /// other's bits.
    pub fn write_bit(&self, name: &str, bit: u32, on: bool) {
        if let Some(v) = self.view().value(name) {
            self.write(name, with_bit(v, bit, on));
        }
    }

    fn check_then_send(&self, target: Target, name: String, value: f64) {
        let v = self.view();
        let mut warnings: Vec<_> = out_of_range(&v, &name, value).into_iter().collect();
        if v.armed() {
            warnings.push(tr!("The vehicle is ARMED.").into());
        }
        if warnings.is_empty() {
            self.send(target, name, value);
            return;
        }
        let text = format!(
            "{}\n\n{}",
            tr!("Set {name} to {value}?", name, value = number(value, false)),
            warnings.join("\n")
        );
        self.ask_write(TITLE.tr(), text, (target, name.clone()), move |me, yes| {
            if yes {
                me.send(target, name, value);
            } else {
                me.done(target, name, Ok(()));
            }
        });
    }

    fn send(&self, target: Target, name: String, value: f64) {
        self.away_async("param-write", move |me| async move {
            let r = me.write_to(target, &name, value).await.map(|_| ());
            me.done(target, name, r);
        });
    }

    /// The one in flight is over: the next one, if it changed again meanwhile.
    fn done(&self, target: Target, name: String, result: Result<(), String>) {
        let next = {
            let mut s = self.state();
            let now = Arc::make_mut(&mut s.view.now);
            let key = (target, name.clone());
            let next = now.get(&key).filter(|w| w.next).map(|w| w.value);
            match (&result, next) {
                (Ok(()), Some(value)) => {
                    now.insert(key, Writing { value, next: false });
                }
                _ => {
                    now.remove(&key);
                }
            }
            next
        };
        match (result, next) {
            (Ok(()), Some(v)) => self.check_then_send(target, name, v),
            (Ok(()), None) => {}
            (Err(e), None) => self.problem(format!("{name}: {e}")),
            (Err(e), Some(v)) => self.problem(tr!(
                "{name}: {error} (your newer change to {newer} wasn't sent either: set it again)",
                name,
                error = e,
                newer = number(v, false)
            )),
        }
    }

    /// Write one parameter and wait for the vehicle's word: from a thread, never the UI's.
    /// Whoever calls it has asked the user. Gives the value the vehicle holds.
    pub fn write_now(&self, name: &str, value: f64) -> Result<f64, String> {
        finish(self.write_async(name, value))
    }

    /// [`Params::write_now`], awaited (`mcs_vehicle::wait`).
    pub async fn write_async(&self, name: &str, value: f64) -> Result<f64, String> {
        let v = self.view();
        let target = v.target().filter(|_| v.editable()).ok_or(tr!("Vehicle not connected"))?;
        self.write_to(target, name, value).await
    }

    async fn write_to(&self, target: Target, name: &str, value: f64) -> Result<f64, String> {
        let v = self.view();
        if !v.editable() || v.target() != Some(target) {
            return Err(ANOTHER.tr().into());
        }
        let p = v
            .list
            .param(name)
            .ok_or_else(|| tr!("{param} isn't in this vehicle's parameter list (read the parameters first)", param = name))?;
        let got = params::set_async(&self.0.hub, target.link, target.sysid, None, name, value, p.ptype).await?;
        let mut s = self.state();
        if s.view.target() == Some(target) {
            Arc::make_mut(&mut s.view.list).set(name, got);
        }
        if !close(got, value, 1e-4) {
            return Err(tr!("the vehicle kept {name} = {got}", name, got = number(got, false)));
        }
        if s.view.target() == Some(target) {
            Arc::make_mut(&mut s.view.pending).remove(name);
        }
        drop(s);
        if p.value != got && (v.meta(name).is_some_and(|m| m.reboot_required) || needs_reboot(name)) {
            self.note_reboot(target.sysid, name);
        }
        Ok(got)
    }

    /// `reason` (a parameter, "Compass calibration") takes effect only after this vehicle restarts.
    pub fn note_reboot(&self, sysid: u8, reason: &str) {
        let mut s = self.state();
        let r = Arc::make_mut(&mut s.view.reboot);
        if r.0 != sysid {
            *r = (sysid, Vec::new());
        }
        if !r.1.iter().any(|x| x == reason) {
            r.1.push(reason.into());
        }
    }

    /// Restart the autopilot and wait for its answer: from a thread. Refused while Copter's ESC
    /// calibration is set: that start would run the motors at full throttle.
    pub fn reboot(&self, sysid: u8) -> Result<String, String> {
        finish(self.reboot_async(sysid))
    }

    /// [`Params::reboot`], awaited (`mcs_vehicle::wait`).
    pub async fn reboot_async(&self, sysid: u8) -> Result<String, String> {
        let v = self.view();
        let hub = &self.0.hub;
        let calibration = if v.editable() && v.list.of.is_some_and(|c| c.sysid == sysid) {
            v.get("ESC_CALIBRATION")
        } else if hub.firmware_of(sysid) == Firmware::ArduCopter {
            // Its parameters weren't read: ask the vehicle.
            params::read_one_async(hub, sysid, "ESC_CALIBRATION").await.ok().map(|r| r.0)
        } else {
            None
        };
        if calibration.is_some_and(|c| c != 0.0 && c != 9.0) {
            return Err(tr!("ESC calibration is set: this restart could run the motors at full throttle. Cancel it on VEHICLE > ESC Calibration first").into());
        }
        let answer = hub.setup_command_async(sysid, SetupCommand::Reboot).await?;
        self.state().view.reboot = Arc::default();
        Ok(answer)
    }

    /// Write the edits, asking first when it matters, and tell what wasn't written or needs a
    /// restart.
    pub fn ask_write_pending(&self) {
        let v = self.view();
        if v.pending.is_empty() || v.writing.is_some() || !self.may_write() {
            return;
        }
        let mut text = tr!("Write {n} parameter?" | "Write {n} parameters?" % v.pending.len());
        let warnings = pending_warnings(&v);
        if !warnings.is_empty() {
            text += &format!("\n\n{}", warnings.join("\n"));
        }
        if v.list_armed() {
            text += "\n\n";
            text += tr!("The vehicle is ARMED.");
        }
        if warnings.is_empty() && !v.list_armed() {
            self.write_pending();
        } else {
            self.ask(TITLE.tr(), text, Params::write_pending);
        }
    }

    fn write_pending(&self) {
        let v = self.view();
        let Some(of) = v.list.of else {
            self.tell(tr!("Parameters"), tr!("These parameters aren't from a connected vehicle"));
            return;
        };
        if !v.on_this_link() {
            self.tell(
                tr!("Parameters"),
                tr!("These parameters were read on an earlier connection: press Refresh Params first"),
            );
            return;
        }
        if !v.from_link() {
            let gone = v.list.component.as_ref().map(|c| tr!("{component} is no longer on the link", component = c));
            self.tell(tr!("Parameters"), gone.unwrap_or_else(|| tr!("Vehicle not connected").into()));
            return;
        }
        // An …_ENABLE last: the feature is set up before it is switched on.
        let mut edits: Vec<(String, f64)> = v.pending.iter().map(|(n, v)| (n.clone(), *v)).collect();
        edits.sort_by(|a, b| enables(&a.0).cmp(&enables(&b.0)).then_with(|| natural(&a.0, &b.0)));
        {
            let mut s = self.state();
            if s.view.writing.is_some() {
                return;
            }
            s.view.writing = Some((0, edits.len()));
        }
        self.away_async("param-write", move |me| async move {
            let (mut failed, mut reboot, mut enabled) = (Vec::new(), Vec::new(), false);
            let total = edits.len();
            for (i, (name, value)) in edits.into_iter().enumerate() {
                match me.write_edit(&v, of, &name, value).await {
                    Ok(()) => {
                        // A component's own names mean other things.
                        let known = v.list.component.is_none() && needs_reboot(&name);
                        if known || v.meta(&name).is_some_and(|m| m.reboot_required) {
                            me.note_reboot(of.sysid, &name);
                            reboot.push(name.clone());
                        }
                        enabled |= enables(&name);
                    }
                    Err(e) => failed.push(format!("{name}: {e}")),
                }
                me.state().view.writing = Some((i + 1, total));
                me.0.shown.request_repaint();
            }
            me.state().view.writing = None;
            let mut lines = Vec::new();
            if !failed.is_empty() {
                lines.push(format!("{}\n{}", tr!("Not written:"), failed.join("\n")));
            }
            if !reboot.is_empty() {
                lines.push(tr!("Reboot the autopilot for these to take effect:\n").to_string() + &reboot.join(", "));
            }
            if !lines.is_empty() {
                me.tell(TITLE.tr(), lines.join("\n\n"));
            }
            // Its parameters appear once a feature is on.
            if enabled {
                let component = v.list.component.clone();
                let read = move |p: &Params| p.refresh(of, component);
                if me.view().armed_or(of.sysid) {
                    let text = tr!("New parameters appeared after enabling a feature. The vehicle is ARMED: re-read all parameters now?");
                    me.ask(tr!("Refresh Params"), text, read);
                } else {
                    read(&me);
                }
            }
        });
    }

    async fn write_edit(&self, v: &View, of: Component, name: &str, value: f64) -> Result<(), String> {
        let list = &v.list;
        let here = |me: &Self| me.state().view.list.generation == list.generation;
        if !here(self) {
            return Err(tr!("another parameter list was loaded meanwhile").into());
        }
        let p = list.param(name).ok_or(tr!("not in the list"))?;
        let got = params::set_async(&self.0.hub, list.link, of.sysid, Some(of.compid), name, value, p.ptype).await?;
        let mut s = self.state();
        if s.view.list.generation != list.generation {
            return Err(tr!("written, but another parameter list was loaded meanwhile").into());
        }
        Arc::make_mut(&mut s.view.list).set(name, got);
        if !close(got, value, 1e-4) {
            return Err(tr!("the vehicle kept {value}", value = number(got, false)));
        }
        // Unless it was edited again meanwhile.
        if s.view.pending.get(name) == Some(&value) {
            Arc::make_mut(&mut s.view.pending).remove(name);
        }
        Ok(())
    }

    /// Commit Params: save to the permanent storage (ArduPilot does with every write).
    pub fn commit(&self) {
        let v = self.view();
        let Some(of) = v.list.of.filter(|_| v.from_link()) else { return };
        if !self.may_write() {
            return;
        }
        self.away("param-commit", move |me| match params::commit(&me.0.hub, of.sysid, Some(of.compid)) {
            Ok(()) => me.tell(tr!("Commit Params"), tr!("Parameters committed to the autopilot's permanent storage.")),
            Err(e) => me.tell(tr!("Parameters"), e),
        });
    }
}

pub fn with_bit(value: f64, bit: u32, on: bool) -> f64 {
    let bits = value.round() as i64 as u32;
    let mask = 1_u32.checked_shl(bit).unwrap_or(0);
    f64::from(if on { bits | mask } else { bits & !mask })
}

fn enables(name: &str) -> bool {
    name.ends_with("_ENABLE")
}

/// What about the edits deserves a question.
fn pending_warnings(v: &View) -> Vec<String> {
    let warn = |(name, value): (&String, &f64)| {
        let m = v.meta(name)?;
        if m.read_only {
            return Some(tr!("{name} is read-only", name));
        }
        let (lo, hi) = m.range.filter(|(lo, hi)| !(*lo..=*hi).contains(value))?;
        Some(tr!(
            "{name} = {v} is outside {min} … {max}",
            name,
            v = number(*value, false),
            min = lo,
            max = hi
        ))
    };
    v.pending.iter().filter_map(warn).collect()
}

/// What to ask about before these are written together.
fn together_warnings(v: &View, changes: &[(String, f64)]) -> Vec<String> {
    let outside = |(n, x): &(String, f64)| out_of_range(v, n, *x).map(|w| format!("{n}: {w}"));
    let armed = v.armed().then(|| tr!("The vehicle is ARMED.").to_string());
    changes.iter().filter_map(outside).chain(armed).collect()
}

/// "5 is outside 0.01 … 0.5.", if the documentation gives this parameter a range and it is.
fn out_of_range(v: &View, name: &str, value: f64) -> Option<String> {
    let (lo, hi) = v.meta(name)?.range?;
    (!(lo..=hi).contains(&value)).then(|| tr!("{value} is outside {low} … {high}.", value = number(value, false), low = lo, high = hi))
}

/// These take effect only after a restart, though their docs may not say so.
fn needs_reboot(name: &str) -> bool {
    let battery = name.strip_prefix("BATT").and_then(|r| r.split_once('_'));
    let battery = battery
        .is_some_and(|(n, what)| (n.is_empty() || matches!(n.as_bytes(), [b'2'..=b'9' | b'A'..=b'G'])) && matches!(what, "MONITOR" | "VOLT_PIN" | "CURR_PIN"));
    let digit = |r: &str| matches!(r.as_bytes(), [b'0'..=b'9']);
    battery
        || name.strip_prefix("COMPASS_PRIO").and_then(|r| r.strip_suffix("_ID")).is_some_and(digit)
        || name.strip_prefix("COMPASS_USE").is_some_and(|r| r.is_empty() || digit(r))
        || matches!(
            name,
            "COMPASS_ENABLE" | "RCMAP_ROLL" | "RCMAP_PITCH" | "RCMAP_THROTTLE" | "RCMAP_YAW" | "OSD_TYPE" | "OSD_TYPE2" | "Q_FRAME_CLASS" | "Q_FRAME_TYPE"
        )
}

#[cfg(test)]
mod tests {
    use super::super::docs::Docs;
    use super::*;

    #[test]
    fn a_reboot_the_docs_forget() {
        for n in [
            "BATT_MONITOR",
            "BATTB_VOLT_PIN",
            "COMPASS_PRIO2_ID",
            "COMPASS_USE",
            "COMPASS_USE3",
            "OSD_TYPE2",
            "Q_FRAME_CLASS",
            "Q_FRAME_TYPE",
        ] {
            assert!(needs_reboot(n), "{n}");
        }
        for n in ["BATT_CAPACITY", "BATTH_MONITOR", "COMPASS_USER", "RCMAP_LATERAL", "BATT1_MONITOR"] {
            assert!(!needs_reboot(n), "{n}");
        }
    }

    /// "Roll and pitch together": both gains are checked, as one alone is.
    #[test]
    fn linked_gains_out_of_range_are_asked_about() {
        let mut v = View {
            docs: Some(Docs::with_ranges(&[("ATC_RAT_RLL_P", (0.01, 0.5)), ("ATC_RAT_PIT_P", (0.01, 0.5))])),
            ..View::default()
        };
        let both = |x: f64| ["ATC_RAT_RLL_P", "ATC_RAT_PIT_P"].map(|n| (n.to_string(), x));
        assert!(together_warnings(&v, &both(0.2)).is_empty());
        assert!(together_warnings(&v, &both(0.5)).is_empty(), "the limit itself is in range");
        let asked = ["ATC_RAT_RLL_P: 5 is outside 0.01 … 0.5.", "ATC_RAT_PIT_P: 5 is outside 0.01 … 0.5."];
        assert_eq!(together_warnings(&v, &both(5.0)), asked);
        v.docs = None;
        assert!(together_warnings(&v, &both(5.0)).is_empty(), "no documented range");
    }

    #[test]
    fn bits_up_to_the_last() {
        assert_eq!(with_bit(5.0, 1, true), 7.0);
        assert_eq!(with_bit(5.0, 0, false), 4.0);
        assert_eq!(with_bit(0.0, 31, true), 2_147_483_648.0);
        // An int32's top bit reads back negative, and can still be cleared.
        assert_eq!(with_bit(-2_147_483_648.0, 31, false), 0.0);
    }
}
