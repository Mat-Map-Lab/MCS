//! Speech (src/core/speech.ts), with Windows' own voices: a line at a time on a thread of its
//! own. The same line again within a few seconds is skipped, and when too many wait new ones are
//! dropped, so a burst doesn't pile up.
//!
//! In the UI's language if there is a voice for it, else in English: an alert no voice can say
//! right must still be understood.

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

#[cfg_attr(not(windows), allow(dead_code))] // Only Windows speaks.
struct Line {
    text: String,
    /// The same in English; None: nobody translated it (a vehicle's words, the user's).
    english: Option<String>,
    source: Source,
}

struct State {
    waiting: VecDeque<Line>,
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
    fn add(&mut self, text: &str, english: Option<&str>, source: Source, now: Instant) -> bool {
        let text = text.trim();
        self.said.retain(|_, at| now.duration_since(*at) < REPEAT);
        if text.is_empty() || self.said.contains_key(text) || self.waiting.len() >= MOST_WAITING {
            return false;
        }
        self.said.insert(text.into(), now);
        self.waiting.push_back(Line {
            text: text.into(),
            english: english.map(Into::into),
            source,
        });
        true
    }
}

/// Whether MCS can speak on this system.
pub const WORKS: bool = cfg!(windows);

/// Say it; false when it was skipped (a repeat, too many waiting).
pub fn say(text: &str, source: Source) -> bool {
    queue(text, None, source)
}

/// The same for a text of MCS's own, with its English.
pub fn say_translated(text: &str, english: &str, source: Source) -> bool {
    queue(&mcs_ui::bidi::unmarked(text), Some(english), source)
}

fn queue(text: &str, english: Option<&str>, source: Source) -> bool {
    if mcs_platform::quiet() || !mcs_platform::DESKTOP {
        return false;
    }
    let s = speech();
    let added = s.lock().add(text, english, source, Instant::now());
    s.more.notify_all();
    added
}

/// Take back this source's lines, the one being said too.
pub fn stop(source: Source) {
    let mut st = speech().lock();
    st.waiting.retain(|l| l.source != source);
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
        let speak: Vec<Vec<u16>> = tokens.iter().map(|t| languages(&t.1)).collect();
        s.lock().voices = tokens.iter().map(|t| t.0.clone()).collect();
        let default = voice.GetVoice().ok();
        let default_speaks = default.as_ref().map(|t| languages(t)).unwrap_or_default();
        loop {
            let (line, v) = {
                let mut st = s.lock();
                loop {
                    if let Some(l) = st.waiting.pop_front() {
                        st.saying = Some(l.source);
                        st.cut = false;
                        break (l, st.voice.clone());
                    }
                    st = s.more.wait(st).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let ours = mcs_ui::i18n::code();
            let all = || tokens.iter().zip(&speak).map(|(t, l)| (&t.1, speaks(l, ours)));
            let chosen = tokens.iter().position(|t| t.0 == v.name).and_then(|i| all().nth(i));
            let usual = || default.as_ref().map(|t| (t, speaks(&default_speaks, ours)));
            // The user's voice; else the usual one, or the first there is for the language.
            let found = chosen.or_else(|| usual().filter(|u| u.1).or_else(|| all().find(|t| t.1)).or_else(usual));
            let token = found.map(|t| t.0);
            let line = match line.english {
                Some(english) if !found.is_some_and(|t| t.1) => english,
                _ => line.text,
            };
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

/// Whether a voice for these Windows languages (LANGIDs) speaks a language of ours (locales/).
#[cfg_attr(not(windows), allow(dead_code))]
fn speaks(voice: &[u16], ours: &str) -> bool {
    // Its low ten bits are the language, the rest the country
    // (learn.microsoft.com, "Language Identifier Constants and Strings").
    let wanted = match ours {
        "de" => 0x07,
        "es" => 0x0a,
        "he" => 0x0d,
        "ja" => 0x11,
        "pt-BR" => 0x16,
        "uk" => 0x22,
        "zh-Hans" => 0x04,
        _ => 0x09,
    };
    // Not the Chinese of Taiwan, Hong Kong and Macao.
    voice.iter().any(|id| id & 0x3ff == wanted && ![0x404, 0xc04, 0x1404].contains(id))
}

/// The languages a voice says it has: "407" or "409;9".
#[cfg(windows)]
unsafe fn languages(voice: &windows::Win32::Media::Speech::ISpObjectToken) -> Vec<u16> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::core::w;
    // SAFETY: called from the speech thread, after COM started there; the text is copied, then freed.
    unsafe {
        let Ok(text) = voice.OpenKey(w!("Attributes")).and_then(|a| a.GetStringValue(w!("Language"))) else {
            return Vec::new();
        };
        let all = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast()));
        all.split(';').filter_map(|id| u16::from_str_radix(id.trim(), 16).ok()).collect()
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
        assert!(s.add(" Landing ", None, Source::Other, now) && !s.add("Landing", None, Source::Other, now) && !s.add(" ", None, Source::Other, now));
        assert!(s.add("Landing", None, Source::Other, now + REPEAT));
        assert!(s.add("a", None, Source::Alert, now) && s.add("b", None, Source::Alert, now) && !s.add("c", None, Source::Alert, now));
    }
    #[test]
    fn voices_for_a_language() {
        assert!(speaks(&[0x407], "de") && speaks(&[0x409, 0x9], "en") && speaks(&[0x416], "pt-BR") && speaks(&[0x804], "zh-Hans"));
        assert!(!speaks(&[0x409], "de") && !speaks(&[0x404], "zh-Hans") && !speaks(&[], "en"));
    }
}
