//! What Android does with the connections while Blether is off screen ([`crate::mobile`]): which
//! a push wakes, how long it waits for them, and closing them again without undoing what
//! happened meanwhile (the page back on screen, "Stay connected" turned on, a connection closed
//! by hand).

use crate::core::ConnState;

/// A connection that is up or on its way: checked by a push rather than connected again. A
/// failed one is not (it would be checked for nothing and never connected).
pub(crate) fn is_live(state: ConnState) -> bool {
    matches!(state, ConnState::Connecting | ConnState::Connected | ConnState::Reconnecting)
}

/// A profile to connect for a push: none open (`None`), closed, or failed.
pub(crate) fn wants_connecting(state: Option<ConnState>) -> bool {
    state.is_none_or(|s| matches!(s, ConnState::Idle | ConnState::Failed))
}

/// The connections a push started have all settled (up, or failed: no point waiting for
/// those), so it need not wait longer. One not open yet (`None`, or still idle) has not.
pub(crate) fn settled(states: impl IntoIterator<Item = Option<ConnState>>) -> bool {
    states.into_iter().all(|s| matches!(s, Some(ConnState::Connected | ConnState::Failed)))
}

/// Close `profiles` one at a time while `go_on()` holds (checked before each, as each close
/// waits), skipping those not open any more (`open`). Returns those it closed.
pub(crate) async fn close_while<F: Future<Output = ()>>(
    profiles: &[String],
    go_on: impl Fn() -> bool,
    open: impl Fn(&str) -> bool,
    close: impl Fn(String) -> F,
) -> Vec<String> {
    let mut closed = Vec::new();
    for profile in profiles {
        if !go_on() {
            break;
        }
        if !open(profile) {
            continue;
        }
        close(profile.clone()).await;
        closed.push(profile.clone());
    }
    closed
}

/// Every profile of `open` is connected (`state` of each, `None` when not open here).
pub(crate) fn all_connected(open: &[String], state: impl Fn(&str) -> Option<ConnState>) -> bool {
    open.iter().all(|p| state(p) == Some(ConnState::Connected))
}

/// Add `profiles` to those to connect again on screen, keeping those already there.
pub(crate) fn park(parked: &mut Vec<String>, profiles: impl IntoIterator<Item = String>) {
    for p in profiles {
        if !parked.contains(&p) {
            parked.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn a_failed_connection_is_connected_again_not_checked() {
        assert!(!is_live(ConnState::Failed));
        assert!(!is_live(ConnState::Idle));
        assert!(is_live(ConnState::Reconnecting) && is_live(ConnState::Connected) && is_live(ConnState::Connecting));
        assert!(wants_connecting(Some(ConnState::Failed)) && wants_connecting(Some(ConnState::Idle)) && wants_connecting(None));
        assert!(!wants_connecting(Some(ConnState::Reconnecting)));
    }

    #[test]
    fn the_wait_ends_when_the_connections_woken_are_up_or_failed() {
        assert!(settled([Some(ConnState::Connected), Some(ConnState::Failed)]));
        // Not started yet: the push's connect has not reached it.
        assert!(!settled([Some(ConnState::Connected), None]));
        assert!(!settled([Some(ConnState::Idle)]));
        assert!(!settled([Some(ConnState::Connected), Some(ConnState::Connecting)]));
        assert!(!settled([Some(ConnState::Reconnecting)]));
        assert!(settled([]));
    }

    fn run<T>(f: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
    }

    #[test]
    fn closing_stops_when_blether_comes_back_and_skips_those_closed_by_hand() {
        let profiles: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let closes = RefCell::new(Vec::new());
        let back = Cell::new(false);
        let closed = run(close_while(
            &profiles,
            || !back.get(),
            |p| p != "b",
            |p: String| {
                // Back on screen while "c" closes: "d" stays.
                back.set(back.get() || p == "c");
                closes.borrow_mut().push(p);
                std::future::ready(())
            },
        ));
        assert_eq!(closed, ["a", "c"]);
        assert_eq!(*closes.borrow(), ["a", "c"]);
    }

    #[test]
    fn a_push_address_is_kept_once_every_connection_open_took_it() {
        let open = ["a".to_owned(), "b".to_owned()];
        assert!(all_connected(&open, |_| Some(ConnState::Connected)));
        // "b" was parked, or failed: it gets the address when it connects.
        assert!(!all_connected(&open, |p| (p == "a").then_some(ConnState::Connected)));
        assert!(!all_connected(&open, |p| Some(if p == "a" { ConnState::Connected } else { ConnState::Failed })));
    }

    #[test]
    fn parking_adds_to_those_parked_before() {
        let mut parked = vec!["a".to_owned()];
        park(&mut parked, ["b".to_owned(), "a".to_owned()]);
        assert_eq!(parked, ["a", "b"]);
    }
}
