//! Waiting for the vehicle, in code that is the same on the desktop and in a browser's page.
//!
//! What waits (a mission transfer) is an `async fn`. On the desktop it runs on a thread of its own and
//! each wait blocks that thread: such a future is done the first time it is polled, and [`finish`] is
//! all it takes to run one. A page has no threads: there a wait gives the page back to the browser
//! and looks again shortly after, or nothing would arrive meanwhile.
//!
//! The web demo's vehicle is in the page itself and answers while it is waited for: no pause there.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use mavlink::MavHeader;
use mavlink::dialects::ardupilotmega::MavMessage;

use crate::hub::Subscription;

/// Run `work` here, waits and all: not on the UI thread. An error in a page linked to a real vehicle,
/// which has to await it.
pub fn finish<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    match pin!(work).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(r) => r,
        Poll::Pending => Err("this can't wait for the vehicle in a browser".into()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn pause(time: Duration) {
    std::thread::sleep(time);
}

#[cfg(target_arch = "wasm32")]
pub async fn pause(time: Duration) {
    if crate::page_link::is_page() {
        page::turn(time).await;
    } else {
        std::thread::sleep(time);
    }
}

impl Subscription {
    /// [`Subscription::recv_timeout`], awaited.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn next(&self, timeout: Duration) -> Option<(MavHeader, MavMessage)> {
        self.recv_timeout(timeout)
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn next(&self, timeout: Duration) -> Option<(MavHeader, MavMessage)> {
        let end = std::time::Instant::now() + timeout;
        loop {
            // (Takes in what the link has received, too.)
            if let Some(m) = self.recv_timeout(Duration::ZERO) {
                return Some(m);
            }
            if !crate::page_link::is_page() || std::time::Instant::now() >= end {
                return None;
            }
            page::turn(page::LOOK).await;
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod page {
    use std::time::Duration;

    use wasm_bindgen_futures::JsFuture;

    pub const LOOK: Duration = Duration::from_millis(5);

    /// Go on at a later turn of the page's event loop.
    pub async fn turn(time: Duration) {
        let ms = i32::try_from(time.as_millis()).unwrap_or(i32::MAX);
        let later = js_sys::Promise::new(&mut |done, _| {
            if let Some(w) = web_sys::window() {
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms);
            }
        });
        let _ = JsFuture::from(later).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_on_the_desktop_blocks_and_is_done() {
        let start = std::time::Instant::now();
        let r = finish(async {
            pause(Duration::from_millis(30)).await;
            Ok(7)
        });
        assert_eq!(r, Ok(7));
        assert!(start.elapsed() >= Duration::from_millis(30));
        assert!(finish(std::future::pending::<Result<(), String>>()).is_err(), "never waited for");
    }
}
