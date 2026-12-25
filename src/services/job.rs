//! One piece of work off the UI thread, and its result in a later frame.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui;

pub struct Job<T>(Receiver<T>);

impl<T: Send + 'static> Job<T> {
    pub fn start(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("job".into()).spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            log::error!("a job thread could not start: {e}");
        }
        Self(rx)
    }

    /// The result, once; the job is gone from `slot` when it is over, also when it panicked.
    pub fn take(slot: &mut Option<Self>) -> Option<T> {
        match slot.as_ref()?.0.try_recv() {
            Ok(v) => {
                *slot = None;
                Some(v)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                *slot = None;
                None
            }
        }
    }
}
