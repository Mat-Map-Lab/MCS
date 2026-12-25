//! Works out what follows from the plan on a thread of its own: only ever the newest request.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

struct Job<R, T> {
    /// The newest one, not started yet.
    next: Option<R>,
    started: bool,
    stop: bool,
    done: Option<Arc<T>>,
}

struct Jobs<R, T> {
    job: Mutex<Job<R, T>>,
    work: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Its thread starts with the first request, and ends when this is dropped.
pub struct Worker<R, T> {
    name: &'static str,
    jobs: Arc<Jobs<R, T>>,
}

impl<R: Send + 'static, T: Send + Sync + 'static> Worker<R, T> {
    pub fn new(name: &'static str) -> Self {
        let job = Job {
            next: None,
            started: false,
            stop: false,
            done: None,
        };
        let (job, work) = (Mutex::new(job), Condvar::new());
        Self {
            name,
            jobs: Arc::new(Jobs { job, work }),
        }
    }

    /// Instead of one still waiting. `start`, asked once: how it is worked out, and what to call
    /// when a result is there.
    pub fn request<W, K>(&self, r: R, start: impl FnOnce() -> (W, K))
    where
        W: FnMut(R) -> T + Send + 'static,
        K: Fn() + Send + 'static,
    {
        let mut job = lock(&self.jobs.job);
        job.next = Some(r);
        if !job.started {
            job.started = true;
            let (jobs, name, (work, wake)) = (self.jobs.clone(), self.name, start());
            if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || run(name, &jobs, work, wake)) {
                log::error!("{name} could not start: {e}");
                job.started = false;
            }
        }
        self.jobs.work.notify_one();
    }

    /// The last result: of an earlier request while the newest is in the works.
    pub fn latest(&self) -> Option<Arc<T>> {
        lock(&self.jobs.job).done.clone()
    }
}

impl<R, T> Drop for Worker<R, T> {
    fn drop(&mut self) {
        lock(&self.jobs.job).stop = true;
        self.jobs.work.notify_one();
    }
}

fn run<R, T>(name: &str, jobs: &Jobs<R, T>, mut work: impl FnMut(R) -> T, wake: impl Fn()) {
    let mut job = lock(&jobs.job);
    while !job.stop {
        let Some(r) = job.next.take() else {
            job = jobs.work.wait(job).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        drop(job);
        let done = catch_unwind(AssertUnwindSafe(|| Arc::new(work(r))));
        job = lock(&jobs.job);
        match done {
            Ok(d) => {
                job.done = Some(d);
                drop(job);
                wake();
                job = lock(&jobs.job);
            }
            Err(_) => log::error!("{name} failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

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
