//! Id to object map. Ids start at 1, only grow and are never pointers, so a
//! stale id finds nothing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// Largest id: it must stay a positive `jlong`.
const MAX_ID: u64 = i64::MAX as u64;

pub struct HandleTable<T>(Mutex<Inner<T>>);

struct Inner<T> {
    last: u64,
    live: HashMap<u64, Arc<T>>,
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self(Mutex::new(Inner {
            last: 0,
            live: HashMap::new(),
        }))
    }
}

impl<T> HandleTable<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner<T>> {
        // Nothing here can be left half-updated by a panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` once the ids are used up.
    pub fn insert(&self, value: T) -> Option<u64> {
        let mut inner = self.lock();
        if inner.last >= MAX_ID {
            return None;
        }
        inner.last += 1;
        let id = inner.last;
        inner.live.insert(id, Arc::new(value));
        Some(id)
    }

    /// The caller keeps the object alive without holding the table lock.
    pub fn get(&self, id: u64) -> Option<Arc<T>> {
        self.lock().live.get(&id).cloned()
    }

    pub fn remove(&self, id: u64) -> Option<Arc<T>> {
        self.lock().live.remove(&id)
    }
}
