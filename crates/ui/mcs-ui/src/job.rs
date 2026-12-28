//! One piece of work off the UI thread, and its result in a later frame.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use egui::Context;

use mcs_platform::Ask;

/// Work on a thread of its own, whose result is taken when it is there.
pub struct Job<T>(Option<Receiver<Result<T, String>>>);

impl<T> Default for Job<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Send + 'static> Job<T> {
    pub fn busy(&self) -> bool {
        self.0.is_some()
    }

    /// Replaces work still running: its result is never seen.
    pub fn start(&mut self, ctx: &Context, name: &str, work: impl FnOnce() -> Result<T, String> + Send + 'static) {
        self.run(ctx, |done| mcs_platform::spawn(name, move || done.with(work)));
    }

    /// The same with the file the user picks first.
    pub fn asking(&mut self, ctx: &Context, name: &str, ask: Ask, work: impl FnOnce(Option<PathBuf>) -> Result<T, String> + Send + 'static) {
        self.run(ctx, |done| ask.then(name, move |path| done.with(|| work(path))));
    }

    fn run(&mut self, ctx: &Context, spawn: impl FnOnce(Done<T>) -> std::io::Result<()>) {
        let (tx, rx) = channel();
        let failed = tx.clone();
        if let Err(e) = spawn(Done { tx, ctx: ctx.clone() }) {
            log::error!("a job could not start: {e}");
            let _ = failed.send(Err(e.to_string()));
        }
        self.0 = Some(rx);
    }

    /// The result, once; an error too when the work panicked.
    pub fn take(&mut self) -> Option<Result<T, String>> {
        let r = match self.0.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(crate::tr!("it stopped working: see the System Log panel").into()),
        };
        self.0 = None;
        Some(r)
    }

    /// Forget work still running.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

/// The working thread's end.
struct Done<T> {
    tx: Sender<Result<T, String>>,
    ctx: Context,
}

impl<T> Done<T> {
    fn with(self, work: impl FnOnce() -> Result<T, String>) {
        let _ = self.tx.send(work());
        // Gone before the UI looks: a thread that panicked is then told from one at work.
        drop(self.tx);
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn a_job_that_panics_ends() {
        let ctx = Context::default();
        let mut j = Job::<()>::default();
        j.start(&ctx, "test", || panic!("on purpose"));
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(r) = j.take() {
                assert!(r.is_err());
                break;
            }
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        assert!(!j.busy());
    }
}
