//! Works out what follows from the plan on a thread of its own: only ever the newest request.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::platform::{self, Next};

struct Job<R, T> {
    /// The newest one, not started yet.
    next: Option<R>,
    done: Option<Arc<T>>,
    worker: Option<platform::Worker>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Its thread starts with the first request, and ends when this is dropped.
pub struct Worker<R, T> {
    name: &'static str,
    job: Arc<Mutex<Job<R, T>>>,
}

impl<R: Send + 'static, T: Send + Sync + 'static> Worker<R, T> {
    pub fn new(name: &'static str) -> Self {
        let job = Job {
            next: None,
            done: None,
            worker: None,
        };
        Self {
            name,
            job: Arc::new(Mutex::new(job)),
        }
    }

    /// Instead of one still waiting. `start`, asked once: how it is worked out, and what to call
    /// when a result is there.
    pub fn request<W, K>(&self, r: R, start: impl FnOnce() -> (W, K))
    where
        W: FnMut(R) -> T + Send + 'static,
        K: Fn() + Send + 'static,
    {
        self.request_in_parts(r, || {
            let (mut work, wake) = start();
            let whole = move |r| {
                let mut done = Some(work(r));
                move || done.take()
            };
            (whole, wake)
        });
    }

    /// For long work, which would freeze a page (it has no threads): `begin` answers what does a
    /// few ms of it at a time, until there is a result.
    pub fn request_in_parts<W, P, K>(&self, r: R, start: impl FnOnce() -> (W, K))
    where
        W: FnMut(R) -> P + Send + 'static,
        P: FnMut() -> Option<T> + Send + 'static,
        K: Fn() + Send + 'static,
    {
        let mut job = lock(&self.job);
        job.next = Some(r);
        match &job.worker {
            Some(w) => w.wake(),
            None => {
                let (begin, wake) = start();
                job.worker = Some(platform::Worker::start(self.name, step(self.name, self.job.clone(), begin, wake)));
            }
        }
    }

    /// The last result: of an earlier request while the newest is in the works.
    pub fn latest(&self) -> Option<Arc<T>> {
        lock(&self.job).done.clone()
    }
}

impl<R, T> Drop for Worker<R, T> {
    fn drop(&mut self) {
        // Its step holds the job too.
        drop(lock(&self.job).worker.take());
    }
}

fn step<R, T, P: FnMut() -> Option<T>>(name: &'static str, job: Arc<Mutex<Job<R, T>>>, mut begin: impl FnMut(R) -> P, wake: impl Fn()) -> impl FnMut() -> Next {
    let mut under_way: Option<P> = None;
    move || {
        // Begun work is finished: requests may come faster than it can be done.
        let next = if under_way.is_none() { lock(&job).next.take() } else { None };
        if under_way.is_none() && next.is_none() {
            return Next::Idle;
        }
        let part = || {
            if let Some(r) = next {
                under_way = Some(begin(r));
            }
            under_way.as_mut().and_then(|p| p())
        };
        match catch_unwind(AssertUnwindSafe(part)) {
            Ok(None) => return Next::Again,
            Ok(Some(d)) => {
                lock(&job).done = Some(Arc::new(d));
                wake();
            }
            Err(_) => log::error!("{name} failed"),
        }
        under_way = None;
        Next::Again
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn work_in_parts_is_finished_before_the_next() {
        let w = Worker::new("test");
        let (woke, awake) = mpsc::channel();
        let start = || {
            let begin = |n: i32| {
                let mut left = n;
                move || {
                    left -= 1;
                    assert!(n != 5 || left > 2, "as asked");
                    (left == 0).then_some(n * 10)
                }
            };
            (begin, move || _ = woke.send(()))
        };
        w.request_in_parts(3, start);
        assert_eq!(awake.recv_timeout(LONG), Ok(()));
        assert_eq!(w.latest().as_deref(), Some(&30));
        w.request(5, || (|_| 0, || {}));
        std::thread::sleep(Duration::from_millis(50));
        w.request(4, || (|_| 0, || {}));
        assert_eq!(awake.recv_timeout(LONG), Ok(()));
        assert_eq!(w.latest().as_deref(), Some(&40), "5 failed half way");
    }

    #[test]
    fn only_the_newest_and_on_after_a_panic() {
        let w = Worker::new("test");
        let (went, gone) = mpsc::channel();
        let (go, wait) = mpsc::channel::<()>();
        let (woke, awake) = mpsc::channel();
        let start = || {
            let work = move |n: i32| {
                let _ = went.send(n);
                let _ = wait.recv_timeout(LONG);
                assert!(n != 3, "as asked");
                n * 10
            };
            (work, move || _ = woke.send(()))
        };
        w.request(0, start);
        assert_eq!(gone.recv_timeout(LONG), Ok(0));
        // `start` counts only the first time.
        let again = |n| w.request(n, || (|_| 0, || {}));
        [1, 2, 3].into_iter().for_each(again);
        let _ = go.send(());
        assert_eq!(awake.recv_timeout(LONG), Ok(()));
        assert_eq!(gone.recv_timeout(LONG), Ok(3), "1 and 2 were never begun");
        assert_eq!(w.latest().as_deref(), Some(&0));
        let _ = go.send(());
        again(4);
        assert_eq!(gone.recv_timeout(LONG), Ok(4));
        let _ = go.send(());
        assert_eq!(awake.recv_timeout(LONG), Ok(()));
        assert_eq!(w.latest().as_deref(), Some(&40));
    }
}
