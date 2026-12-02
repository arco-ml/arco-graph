//! FIFO admission to the vault's existing single-writer transaction.
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

use crate::{Error, Result, history::DenseHints};

#[derive(Default)]
pub(crate) struct Writer {
    issued: AtomicU64,
    ready: Condvar,
    state: Mutex<State>,
}

#[derive(Default)]
pub(crate) struct State {
    serving: u64,
    pub(crate) hints: DenseHints,
}

pub(crate) struct Turn<'a> {
    guard: MutexGuard<'a, State>,
    writer: &'a Writer,
}

impl Writer {
    pub(crate) fn lock(&self) -> Result<Turn<'_>> {
        let ticket = self.issued.fetch_add(1, Ordering::Relaxed);
        let state = self.state.lock().map_err(|_| Error::WriterPoisoned)?;
        let guard = self
            .ready
            .wait_while(state, |s| s.serving != ticket)
            .map_err(|_| Error::WriterPoisoned)?;
        Ok(Turn {
            guard,
            writer: self,
        })
    }
}

impl Deref for Turn<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.guard
    }
}

impl DerefMut for Turn<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.guard
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.guard.serving = self.guard.serving.wrapping_add(1);
        // Condvar wake order is unspecified. All parked callers recheck their
        // ticket under the mutex; only the next transaction can acquire it.
        self.writer.ready.notify_all();
    }
}
