//! What runs in Android's process, as one state behind one lock ([`crate::mobile`]): nothing
//! yet, a core being started, a core started with no window (the phone started, a push, the
//! Reconnect of a notification), or the app with its window, which takes over a core started
//! with no window. Starts wait for one under way, so the process never runs two cores (both
//! connected, every mention notified twice), and the app is seen only once its state exists.

use parking_lot::{Condvar, Mutex};

enum Mode<H, F> {
    Empty,
    /// A core is being started with no window.
    Booting,
    Headless(H),
    /// The window's setup runs; it took the core started with no window, if any, which still
    /// runs meanwhile.
    Promoting(Option<H>),
    Full(F),
}

/// What runs, as seen now: `H` a core started with no window, `F` the app.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Seen<H, F> {
    Empty,
    Headless(H),
    Full(F),
}

pub(crate) struct Runtime<H, F> {
    mode: Mutex<Mode<H, F>>,
    settled: Condvar,
}

impl<H: Clone, F: Clone> Runtime<H, F> {
    pub(crate) const fn new() -> Self {
        Runtime { mode: Mutex::new(Mode::Empty), settled: Condvar::new() }
    }

    /// What runs, without waiting: a core started with no window stays seen while the window
    /// takes it over; one still starting is not seen yet.
    pub(crate) fn seen(&self) -> Seen<H, F> {
        match &*self.mode.lock() {
            Mode::Empty | Mode::Booting | Mode::Promoting(None) => Seen::Empty,
            Mode::Headless(h) | Mode::Promoting(Some(h)) => Seen::Headless(h.clone()),
            Mode::Full(f) => Seen::Full(f.clone()),
        }
    }

    /// Start a core with no window, unless one runs or the app does (then `Err` with it). A
    /// start under way is waited for first. The guard ends the start ([`Starting::headless`]).
    pub(crate) fn start_headless(&self) -> Result<Starting<'_, H, F>, Seen<H, F>> {
        let mut mode = self.mode.lock();
        self.settled.wait_while(&mut mode, |m| matches!(m, Mode::Booting | Mode::Promoting(_)));
        match &*mode {
            Mode::Empty => {
                *mode = Mode::Booting;
                Ok(Starting { runtime: self, done: false })
            }
            Mode::Headless(h) => Err(Seen::Headless(h.clone())),
            Mode::Full(f) => Err(Seen::Full(f.clone())),
            Mode::Booting | Mode::Promoting(_) => unreachable!("waited for"),
        }
    }

    /// The window's setup: takes the core started with no window, if any (a start under way is
    /// waited for). The guard ends it ([`Starting::full`]); dropped first, the core taken is
    /// kept as it was.
    pub(crate) fn start_full(&self) -> (Starting<'_, H, F>, Option<H>) {
        let mut mode = self.mode.lock();
        self.settled.wait_while(&mut mode, |m| matches!(m, Mode::Booting | Mode::Promoting(_)));
        let taken = match std::mem::replace(&mut *mode, Mode::Empty) {
            Mode::Headless(h) => Some(h),
            Mode::Full(_) => panic!("the app's window is set up once"),
            _ => None,
        };
        *mode = Mode::Promoting(taken.clone());
        (Starting { runtime: self, done: false }, taken)
    }

    fn settle(&self, to: Mode<H, F>) {
        *self.mode.lock() = to;
        self.settled.notify_all();
    }
}

/// A start under way: ended by [`Starting::headless`] or [`Starting::full`]; dropped without,
/// what ran before is back (nothing, or the core the window took).
pub(crate) struct Starting<'a, H: Clone, F: Clone> {
    runtime: &'a Runtime<H, F>,
    done: bool,
}

impl<H: Clone, F: Clone> Starting<'_, H, F> {
    /// A core started with no window (`None`: none was).
    pub(crate) fn headless(mut self, started: Option<H>) {
        self.done = true;
        self.runtime.settle(started.map_or(Mode::Empty, Mode::Headless));
    }

    /// The app's state exists: it is what runs.
    pub(crate) fn full(mut self, app: F) {
        self.done = true;
        self.runtime.settle(Mode::Full(app));
    }
}

impl<H: Clone, F: Clone> Drop for Starting<'_, H, F> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let back = match std::mem::replace(&mut *self.runtime.mode.lock(), Mode::Empty) {
            Mode::Promoting(Some(h)) => Mode::Headless(h),
            _ => Mode::Empty,
        };
        self.runtime.settle(back);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    type Rt = Runtime<&'static str, &'static str>;

    #[test]
    fn a_core_started_with_no_window_is_taken_by_the_window() {
        let rt = Rt::new();
        assert_eq!(rt.seen(), Seen::Empty);
        rt.start_headless().unwrap().headless(Some("booted"));
        assert_eq!(rt.seen(), Seen::Headless("booted"));
        // Started again (a second push): the one running is the one.
        assert_eq!(rt.start_headless().err(), Some(Seen::Headless("booted")));

        let (starting, taken) = rt.start_full();
        assert_eq!(taken, Some("booted"));
        // Still reachable while the window is set up (its alerts, a notification's Reply).
        assert_eq!(rt.seen(), Seen::Headless("booted"));
        starting.full("app");
        assert_eq!(rt.seen(), Seen::Full("app"));
        assert_eq!(rt.start_headless().err(), Some(Seen::Full("app")));
    }

    #[test]
    fn a_start_with_nothing_to_connect_leaves_nothing() {
        let rt = Rt::new();
        rt.start_headless().unwrap().headless(None);
        assert_eq!(rt.seen(), Seen::Empty);
        let (starting, taken) = rt.start_full();
        assert_eq!(taken, None);
        assert_eq!(rt.seen(), Seen::Empty);
        starting.full("app");
        assert_eq!(rt.seen(), Seen::Full("app"));
    }

    #[test]
    fn a_start_that_fails_leaves_what_ran_before() {
        let rt = Rt::new();
        drop(rt.start_headless().unwrap());
        assert_eq!(rt.seen(), Seen::Empty);
        rt.start_headless().unwrap().headless(Some("booted"));
        let (starting, _) = rt.start_full();
        drop(starting);
        assert_eq!(rt.seen(), Seen::Headless("booted"));
    }

    #[test]
    fn a_push_during_the_windows_setup_waits_for_it_and_starts_nothing() {
        let rt = Arc::new(Rt::new());
        let (starting, _) = rt.start_full();
        let push = std::thread::spawn({
            let rt = rt.clone();
            move || rt.start_headless().map(|s| s.headless(Some("second core"))).err()
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!push.is_finished(), "a start with no window during the window's setup");
        starting.full("app");
        assert_eq!(push.join().unwrap(), Some(Seen::Full("app")));
        assert_eq!(rt.seen(), Seen::Full("app"));
    }

    #[test]
    fn the_window_waits_for_a_start_under_way_and_takes_its_core() {
        let rt = Arc::new(Rt::new());
        let booting = rt.start_headless().unwrap();
        let window = std::thread::spawn({
            let rt = rt.clone();
            move || {
                let (starting, taken) = rt.start_full();
                starting.full("app");
                taken
            }
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!window.is_finished(), "the window set up during a start with no window");
        assert_eq!(rt.seen(), Seen::Empty);
        booting.headless(Some("booted"));
        assert_eq!(window.join().unwrap(), Some("booted"));
        assert_eq!(rt.seen(), Seen::Full("app"));
    }
}
