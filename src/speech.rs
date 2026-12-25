//! Speech (src/core/speech.ts), with Windows' own voices: a line at a time on a thread of its
//! own. The same line again within a few seconds is skipped, and when too many wait new ones are
//! dropped, so a burst doesn't pile up.

use std::collections::{HashMap, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

const MOST_WAITING: usize = 4;
const REPEAT: Duration = Duration::from_secs(3);

/// Who asked for a line: the spoken alerts, or anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Alert,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    /// As Windows names it; "": its default voice.
    pub name: String,
    /// 0.5 to 2; 1 = normal.
    pub rate: f32,
}

struct State {
    waiting: VecDeque<(String, Source)>,
    saying: Option<Source>,
    /// Stop the line being said.
    cut: bool,
    said: HashMap<String, Instant>,
    voice: Voice,
    voices: Vec<String>,
}

struct Speech {
    st: Mutex<State>,
    more: Condvar,
}

fn speech() -> &'static Speech {
    static SPEECH: OnceLock<Speech> = OnceLock::new();
    static THREAD: OnceLock<()> = OnceLock::new();
    let s = SPEECH.get_or_init(|| Speech {
        st: Mutex::new(State {
            waiting: VecDeque::new(),
            saying: None,
            cut: false,
            said: HashMap::new(),
            voice: Voice {
                name: String::new(),
                rate: 1.0,
            },
            voices: Vec::new(),
        }),
        more: Condvar::new(),
    });
    THREAD.get_or_init(|| {
        let spawned = std::thread::Builder::new().name("speech".into()).spawn(move || run(s));
        if let Err(e) = spawned {
            log::error!("speech could not start: {e}");
        }
    });
    s
}

impl Speech {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn add(&mut self, text: &str, source: Source, now: Instant) -> bool {
        let text = text.trim();
        self.said.retain(|_, at| now.duration_since(*at) < REPEAT);
        if text.is_empty() || self.said.contains_key(text) || self.waiting.len() >= MOST_WAITING {
            return false;
        }
        self.said.insert(text.into(), now);
        self.waiting.push_back((text.into(), source));
        true
    }
}

/// Say it; false when it was skipped (a repeat, too many waiting).
pub fn say(text: &str, source: Source) -> bool {
    if crate::platform::quiet() || !crate::platform::DESKTOP {
        return false;
    }
    let s = speech();
    let added = s.lock().add(text, source, Instant::now());
    s.more.notify_all();
    added
}

/// Take back this source's lines, the one being said too.
pub fn stop(source: Source) {
    let mut st = speech().lock();
    st.waiting.retain(|l| l.1 != source);
    st.cut |= st.saying == Some(source);
}

pub fn set_voice(voice: Voice) {
    speech().lock().voice = voice;
}

/// The voices Windows has; empty until they are listed.
pub fn voices() -> Vec<String> {
    speech().lock().voices.clone()
}

#[cfg(not(windows))]
fn run(_: &'static Speech) {}

#[cfg(windows)]
fn run(s: &'static Speech) {
    if let Err(e) = sapi(s) {
        log::warn!("no speech: {e}");
    }
}

/// Microsoft's SAPI 5 (learn.microsoft.com, ISpVoice).
#[cfg(windows)]
fn sapi(s: &'static Speech) -> windows::core::Result<()> {
    use windows::Win32::Media::Speech::{ISpObjectToken, ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpVoice};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::core::{HSTRING, PCWSTR};
    // SAFETY: COM on this thread only, which lives as long as the program.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let voice: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL)?;
        let tokens: Vec<(String, ISpObjectToken)> = list_voices().unwrap_or_default();
        s.lock().voices = tokens.iter().map(|t| t.0.clone()).collect();
        let default = voice.GetVoice().ok();
        loop {
            let (line, v) = {
                let mut st = s.lock();
                loop {
                    if let Some(l) = st.waiting.pop_front() {
                        st.saying = Some(l.1);
                        st.cut = false;
                        break (l.0, st.voice.clone());
                    }
                    st = s.more.wait(st).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let token = tokens.iter().find(|t| t.0 == v.name).map(|t| &t.1).or(default.as_ref());
            if let Some(t) = token {
                let _ = voice.SetVoice(t);
            }
            // SAPI's rate goes from -10 (a third) to 10 (three times).
            let _ = voice.SetRate((v.rate.clamp(0.5, 2.0).ln() / 3f32.ln() * 10.0).round() as i32);
            let text = HSTRING::from(&line);
            if voice.Speak(&text, (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None).is_ok() {
                while voice.WaitUntilDone(100).is_ok_and(|()| !is_done(&voice)) {
                    if s.lock().cut {
                        let _ = voice.Speak(PCWSTR::null(), (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32, None);
                        break;
                    }
                }
            }
            s.lock().saying = None;
        }
    }
}

/// `WaitUntilDone` says "ok" when it ran out of time too.
#[cfg(windows)]
unsafe fn is_done(voice: &windows::Win32::Media::Speech::ISpVoice) -> bool {
    use windows::Win32::Media::Speech::{SPRS_DONE, SPVOICESTATUS};
    let mut status = SPVOICESTATUS::default();
    // SAFETY: a status for it to fill in.
    unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) }.is_err() || status.dwRunningState & SPRS_DONE.0 as u32 != 0
}

#[cfg(windows)]
unsafe fn list_voices() -> windows::core::Result<Vec<(String, windows::Win32::Media::Speech::ISpObjectToken)>> {
    use windows::Win32::Media::Speech::{ISpObjectTokenCategory, SPCAT_VOICES, SpObjectTokenCategory};
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
    use windows::core::PCWSTR;
    // SAFETY: called from the speech thread, after COM started there.
    unsafe {
        let category: ISpObjectTokenCategory = CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
        category.SetId(SPCAT_VOICES, false)?;
        let all = category.EnumTokens(PCWSTR::null(), PCWSTR::null())?;
        let mut count = 0;
        all.GetCount(&mut count)?;
        let mut out = Vec::new();
        for i in 0..count {
            let token = all.Item(i)?;
            // The token's default value: the voice's name.
            let name = token.GetStringValue(PCWSTR::null())?;
            out.push((name.to_string().unwrap_or_default(), token));
            CoTaskMemFree(Some(name.0.cast()));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_and_floods_are_skipped() {
        let mut s = State {
            waiting: VecDeque::new(),
            saying: None,
            cut: false,
            said: HashMap::new(),
            voice: Voice {
                name: String::new(),
                rate: 1.0,
            },
            voices: Vec::new(),
        };
        let now = Instant::now();
        assert!(s.add(" Landing ", Source::Other, now) && !s.add("Landing", Source::Other, now) && !s.add(" ", Source::Other, now));
        assert!(s.add("Landing", Source::Other, now + REPEAT));
        assert!(s.add("a", Source::Alert, now) && s.add("b", Source::Alert, now) && !s.add("c", Source::Alert, now));
    }
}
