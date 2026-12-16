use std::sync::{atomic::Ordering, Mutex, MutexGuard};

/// Task-context counters on targets without native 64-bit atomics.
/// ESP-IDF pthread mutexes inherit priority, unlike a spin-lock fallback.
#[derive(Debug)]
pub(crate) struct AtomicU64(Mutex<u64>);

impl AtomicU64 {
    pub(crate) const fn new(value: u64) -> Self {
        Self(Mutex::new(value))
    }

    fn lock(&self) -> MutexGuard<'_, u64> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn load(&self, _order: Ordering) -> u64 {
        *self.lock()
    }

    pub(crate) fn store(&self, value: u64, _order: Ordering) {
        *self.lock() = value;
    }

    pub(crate) fn fetch_add(&self, value: u64, _order: Ordering) -> u64 {
        let mut current = self.lock();
        let next = current.wrapping_add(value);
        std::mem::replace(&mut *current, next)
    }

    pub(crate) fn compare_exchange_weak(
        &self,
        expected: u64,
        next: u64,
        _success: Ordering,
        _failure: Ordering,
    ) -> Result<u64, u64> {
        let mut current = self.lock();
        if *current == expected {
            *current = next;
            Ok(expected)
        } else {
            Err(*current)
        }
    }
}
