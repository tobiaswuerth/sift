use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn waited<'a, T>(signal: &Condvar, guard: MutexGuard<'a, T>, most: Duration) -> MutexGuard<'a, T> {
    let waited = signal.wait_timeout(guard, most);
    waited.map_or_else(|poisoned| poisoned.into_inner().0, |(held, _)| held)
}

pub fn awaited<'a, T>(
    signal: &Condvar,
    guard: MutexGuard<'a, T>,
    most: Duration,
    pending: impl FnMut(&mut T) -> bool,
) -> MutexGuard<'a, T> {
    let waited = signal.wait_timeout_while(guard, most, pending);
    waited.map_or_else(|poisoned| poisoned.into_inner().0, |(held, _)| held)
}

#[derive(Clone, Default)]
pub struct Asker {
    left: Arc<AtomicBool>,
}

impl Asker {
    pub fn leave(&self) {
        self.left.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn left(&self) -> bool {
        self.left.load(Ordering::SeqCst)
    }
}

pub fn nap(most: Duration) {
    let held = Mutex::new(());
    let rested = awaited(&Condvar::new(), locked(&held), most, |()| true);
    drop(rested);
}
