//! Work done off the async runtime, one job at a time in the order given, on a thread of its
//! own: Android's notifications and settings ([`crate::mobile`]), where a later call must never
//! overtake an earlier one (a "problem" cleared before it was shown, a notification cancelled
//! before it was posted). A thread per call, as `spawn_blocking` gives, runs them in any order.

use std::sync::mpsc::{Sender, channel};

type Job = Box<dyn FnOnce() + Send>;

/// A queue of jobs and the thread that runs them, in order.
pub(crate) struct Ordered {
    jobs: parking_lot::Mutex<Sender<Job>>,
}

impl Ordered {
    /// The thread (`name`) is started now and runs for the life of the process.
    pub(crate) fn new(name: &str) -> Ordered {
        let (jobs, queue) = channel::<Job>();
        let spawned = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
            for job in queue {
                // One failing job does not end the queue.
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
                    tracing::error!("a queued job panicked");
                }
            }
        });
        if let Err(e) = spawned {
            tracing::error!("cannot start the {name} thread: {e}");
        }
        Ordered { jobs: parking_lot::Mutex::new(jobs) }
    }

    /// Run `job` after every job given before it.
    pub(crate) fn run(&self, job: impl FnOnce() + Send + 'static) {
        if self.jobs.lock().send(Box::new(job)).is_err() {
            tracing::warn!("the queue's thread is gone: a job was dropped");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn jobs_run_in_the_order_given_even_when_an_earlier_one_is_slow() {
        let queue = Ordered::new("ordered-test");
        let done = Arc::new(parking_lot::Mutex::new(Vec::new()));
        for i in 0..20 {
            let done = done.clone();
            // The earlier jobs take longer: run side by side, the later ones would finish first.
            let wait = Duration::from_millis(40 - 2 * i);
            queue.run(move || {
                std::thread::sleep(wait);
                done.lock().push(i);
            });
        }
        let (tx, rx) = channel();
        queue.run(move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(*done.lock(), (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn a_job_that_panics_does_not_stop_the_ones_after_it() {
        let queue = Ordered::new("ordered-test");
        queue.run(|| panic!("a failing job"));
        let (tx, rx) = channel();
        queue.run(move || tx.send(()).unwrap());
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}
