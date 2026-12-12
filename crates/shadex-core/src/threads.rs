//! Threads whose work must not be lost to a panic.
//!
//! Every thread the layer runs is waited on by someone: the thread that
//! lands flights is waited on by each settle, the kept refresh threads by
//! the frame that spread work over them, the watcher of a queue's memory
//! value by the queue standing at it. A panic in one of them ends the thread
//! for good, and the wait on the other side never ends either: the title
//! stops, with no frame and no crash to report. That is the freeze this
//! module is here to prevent. The work is run inside [`guarded`], which says
//! what happened, counts it, and returns `None` so the caller settles what
//! the panic left and goes on.

use std::any::Any;
use std::panic::catch_unwind;
use std::panic::AssertUnwindSafe;
use std::sync::Mutex;

/// A site that panicked says so the first time, then every this many.
const SAY_EVERY: u32 = 64;

/// Panics caught per site since the run began: the site's name, and how
/// many times it panicked.
static SAID: Mutex<Vec<(&'static str, u32)>> = Mutex::new(Vec::new());

/// Runs `work`, catching a panic: `Some` of what it returned, or `None` if
/// it panicked (said on the first one, then every [`SAY_EVERY`]th, so a
/// thread that panics over and over cannot flood the log).
///
/// `what` names the thread or the place, and is the same for every run of
/// it: the count is kept by it.
pub fn guarded<T>(what: &'static str, work: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(value) => Some(value),
        Err(payload) => {
            say(what, &payload);
            None
        }
    }
}

/// For a caller that only needs to know: whether the work panicked.
#[must_use]
pub fn caught<T>(what: &'static str, work: impl FnOnce() -> T) -> bool {
    guarded(what, work).is_none()
}

/// How many times `what` has panicked since the run began (for a summary).
pub fn panics_at(what: &str) -> u32 {
    let said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    said.iter().find(|(site, _)| *site == what).map_or(0, |&(_, n)| n)
}

/// The text of a panic's payload, or a line for one that carries none.
fn payload_text(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("a panic with no message")
}

fn say(what: &'static str, payload: &(dyn Any + Send)) {
    let times = {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        match said.iter_mut().find(|(site, _)| *site == what) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                said.push((what, 1));
                1
            }
        }
    };
    if times == 1 || times % SAY_EVERY == 0 {
        tracing::error!(
            site = what,
            times,
            "{}: a panic was caught, {times} time(s) so far: {}; the thread goes on",
            what,
            payload_text(payload)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_caught_and_what_the_work_returns_comes_back() {
        assert_eq!(guarded("test: value", || 7), Some(7));
        assert_eq!(guarded::<()>("test: panic", || panic!("boom")), None);
        assert!(caught("test: panic again", || panic!("boom")));
        assert!(!caught("test: no panic", || 1));
    }

    #[test]
    fn a_panic_does_not_unwind_past_guarded_so_the_caller_goes_on() {
        let mut runs = 0;
        for _ in 0..5 {
            runs += usize::from(guarded::<()>("test: counting", || panic!("the third one")).is_none());
            runs += usize::from(guarded("test: counting", || 1).is_some());
        }
        assert_eq!(runs, 10);
    }

    #[test]
    fn the_payload_text_is_read_for_both_kinds() {
        assert_eq!(payload_text(&"text"), "text");
        assert_eq!(payload_text(&String::from("owned")), "owned");
        assert_eq!(payload_text(&7u32), "a panic with no message");
    }

    #[test]
    fn a_panic_is_counted_by_its_site() {
        let before = panics_at("test: counted site");
        for _ in 0..3 {
            assert!(guarded::<()>("test: counted site", || panic!("counted")).is_none());
        }
        assert_eq!(panics_at("test: counted site"), before + 3);
        assert_eq!(panics_at("test: a site never run"), 0);
    }
}
