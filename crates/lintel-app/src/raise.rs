//! What reaches the user while the window is hidden, minimized or covered. The
//! runtime asks here; the window's own thread answers (`tray.rs`). Everything
//! else waits until the window is seen again, so nothing wakes it for nothing.

use std::sync::{Mutex, PoisonError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// The user started Lintel again, or asked for it: come to the front.
    Show,
    /// Something needs an answer: be there, but take no focus.
    Look,
    /// This arrived. A quiet notification is enough.
    Arrived(String),
}

const MOST: usize = 8;
static CALLS: Mutex<Vec<Call>> = Mutex::new(Vec::new());

pub fn ask(call: Call) {
    let mut calls = CALLS.lock().unwrap_or_else(PoisonError::into_inner);
    if calls.len() < MOST && !calls.contains(&call) { calls.push(call); }
}

pub fn pending() -> bool {
    !CALLS.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
}

pub fn take() -> Vec<Call> {
    std::mem::take(&mut *CALLS.lock().unwrap_or_else(PoisonError::into_inner))
}
