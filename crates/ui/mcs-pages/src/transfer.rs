//! One mission transfer at a time, whoever asks: the panels wait for each other with a lock, logic
//! functions and plugins look at a flag (`mcs_logic`'s way). This is both.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Transfer(Arc<Inner>);

#[derive(Default)]
struct Inner {
    one: Mutex<()>,
    busy: Arc<AtomicBool>,
}

/// Somebody else's transfer is going on.
#[derive(Debug)]
pub struct Busy;

pub struct Held<'a> {
    _one: MutexGuard<'a, ()>,
    busy: &'a AtomicBool,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::SeqCst);
    }
}

impl Transfer {
    /// For `LogicOptions::mission_busy`.
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.0.busy.clone()
    }

    /// Wait for the others (not on the UI thread).
    pub fn lock(&self) -> Result<Held<'_>, PoisonError<Held<'_>>> {
        let one = self.0.one.lock().unwrap_or_else(PoisonError::into_inner);
        while self.0.busy.swap(true, Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(Held { _one: one, busy: &self.0.busy })
    }

    /// [`Self::lock`] for `async` work.
    pub async fn held(&self) -> Held<'_> {
        if mcs_platform::DESKTOP {
            return self.lock().unwrap_or_else(PoisonError::into_inner);
        }
        loop {
            match self.try_lock() {
                Ok(held) => return held,
                Err(Busy) => mcs_vehicle::wait::pause(Duration::from_millis(50)).await,
            }
        }
    }

    pub fn try_lock(&self) -> Result<Held<'_>, Busy> {
        let one = match self.0.one.try_lock() {
            Ok(one) => one,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(Busy),
        };
        if self.0.busy.swap(true, Ordering::SeqCst) {
            return Err(Busy);
        }
        Ok(Held { _one: one, busy: &self.0.busy })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_and_logic_functions_keep_each_other_out() {
        let t = Transfer::default();
        let held = t.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(t.flag().load(Ordering::SeqCst) && t.try_lock().is_err());
        drop(held);
        t.flag().store(true, Ordering::SeqCst);
        assert!(t.try_lock().is_err(), "a logic function is reading");
        t.flag().store(false, Ordering::SeqCst);
        assert!(t.try_lock().is_ok());
    }
}
