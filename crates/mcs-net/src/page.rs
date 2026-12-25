//! Requests in a browser: the page's own `fetch`, through the same gate. Nothing can wait for an
//! answer there, so whoever asks before it has come is told [`Refusal::UnderWay`] and asks again
//! ([`crate::take_under_way`]); the answer is kept until then.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::{NetError, Refusal, Service, after_refusal, authority_of, backoff, config, count, metered};

/// Answers nobody has asked for again: the oldest go first.
const KEEP: usize = 64;

#[derive(Clone)]
pub struct Answer {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub content_range: Option<String>,
    pub url: String,
}

struct Asked {
    of: Key,
    /// None: on its way.
    answer: Option<Result<Answer, NetError>>,
}

#[derive(PartialEq, Clone)]
struct Key(Service, String, Vec<(&'static str, String)>);

thread_local! {
    static ASKED: RefCell<VecDeque<Asked>> = const { RefCell::new(VecDeque::new()) };
    static UNDER_WAY: Cell<bool> = const { Cell::new(false) };
}

/// Whether a request since the last call is still under way: what came of it isn't final.
pub fn take_under_way() -> bool {
    UNDER_WAY.replace(false)
}

pub fn ask(service: Service, url: &str, key: Option<&str>, headers: &[(&'static str, String)], limit: u64) -> Result<Answer, NetError> {
    let of = Key(service, url.into(), headers.to_vec());
    let known = ASKED.with_borrow_mut(|all| {
        let i = all.iter().position(|a| a.of == of)?;
        Some(if all[i].answer.is_some() {
            all.remove(i).and_then(|a| a.answer)
        } else {
            None
        })
    });
    match known {
        Some(Some(answer)) => return answer,
        Some(None) => {}
        None => start(of, key, limit)?,
    }
    UNDER_WAY.set(true);
    Err(NetError::Refused(Refusal::UnderWay))
}

fn start(of: Key, key: Option<&str>, limit: u64) -> Result<(), NetError> {
    let service = of.0;
    let refused = |r: Refusal| {
        count(service, |s| s.refused += 1);
        after_refusal(service, r);
        NetError::Refused(r)
    };
    if authority_of(&of.1).is_none() {
        return Err(NetError::BadUrl);
    }
    let target = config::decide(service, &of.1, metered).map_err(refused)?;
    let authority = authority_of(&target).ok_or(NetError::BadUrl)?;
    let key = key.unwrap_or(&authority).to_string();
    backoff::check(service, &key, &authority).map_err(refused)?;
    count(service, |s| {
        s.requests += 1;
        s.last_request_ms = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as i64);
    });
    ASKED.with_borrow_mut(|all| {
        let old = all.iter().filter(|a| a.answer.is_some()).count();
        if old >= KEEP
            && let Some(i) = all.iter().position(|a| a.answer.is_some())
        {
            all.remove(i);
        }
        all.push_back(Asked { of: of.clone(), answer: None });
    });
    spawn_local(async move {
        let answer = fetch(service, &target, &authority, &key, &of.2, limit).await;
        if answer.is_err() {
            count(service, |s| s.failed += 1);
        }
        ASKED.with_borrow_mut(|all| {
            if let Some(a) = all.iter_mut().find(|a| a.of == of) {
                a.answer = Some(answer);
            }
        });
    });
    Ok(())
}

async fn fetch(service: Service, target: &str, authority: &str, key: &str, headers: &[(&'static str, String)], limit: u64) -> Result<Answer, NetError> {
    let no_answer = |_| {
        // The browser doesn't tell why: no network, or a server that doesn't let pages read it.
        backoff::note_network_failure(service, authority);
        NetError::Network("no answer".into())
    };
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_credentials(web_sys::RequestCredentials::Omit);
    let named = web_sys::Headers::new().map_err(|_| NetError::BadUrl)?;
    for (name, value) in headers {
        named.set(name, value).map_err(|_| NetError::BadUrl)?;
    }
    init.set_headers(&named);
    if let Some(t) = service.info().timeouts.global {
        init.set_signal(Some(&web_sys::AbortSignal::timeout_with_u32(t.as_millis().min(600_000) as u32)));
    }
    let window = web_sys::window().ok_or(NetError::BadUrl)?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_str_and_init(target, &init))
        .await
        .map_err(no_answer)?
        .unchecked_into();
    backoff::note_answer(service, authority);
    // The browser has followed it by itself; what came from elsewhere is not used.
    if resp.redirected() {
        config::may_follow(service, target, &resp.url()).map_err(NetError::Refused)?;
    }
    let header = |name: &str| resp.headers().get(name).ok().flatten();
    let status = resp.status();
    if status >= 300 {
        if backoff::is_refusal(service, status) {
            let after = header("retry-after").and_then(|v| backoff::parse_retry_after(&v, SystemTime::now()));
            backoff::note_refused(service, key, status, after);
        }
        return Err(NetError::Status(status));
    }
    if header("content-length").and_then(|l| l.parse::<u64>().ok()).is_some_and(|l| l > limit) {
        return Err(NetError::Network("larger than expected".into()));
    }
    let body = JsFuture::from(resp.array_buffer().map_err(no_answer)?).await.map_err(no_answer)?;
    let bytes = js_sys::Uint8Array::new(&body).to_vec();
    if bytes.len() as u64 > limit {
        return Err(NetError::Network("larger than expected".into()));
    }
    Ok(Answer {
        bytes,
        content_type: header("content-type").unwrap_or_default(),
        content_range: header("content-range"),
        url: resp.url(),
    })
}
