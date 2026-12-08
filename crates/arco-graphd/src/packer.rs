//! Background packing of originals, asynchronous with respect to ingestion.
//!
//! Imports keep writing LZ4 originals at full speed. In long-running processes (stdio, HTTP)
//! one thread per mounted vault moves them to the configured codec in small atomic batches,
//! compressing each batch on `originals_compression.threads` threads.
//! The thread holds only a weak reference to the vault, so it never keeps it mounted.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use arco_core::PackReport;
use arco_core::codec::Codec;
use serde::Serialize;

use crate::service::Mounted;

/// Originals per packing call and thread: small enough that unmount and writers never wait long.
const ORIGINALS_PER_ROUND: u64 = 64;
const BATCH_BYTES: u64 = 64 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(5);
const AFTER_ERROR: Duration = Duration::from_secs(30);

#[derive(Debug, Default, Clone, Serialize)]
pub struct PackProgress {
    pub running: bool,
    /// No LZ4 original was left at the last check.
    pub done: bool,
    pub packed: u64,
    pub stored: u64,
    pub raw_bytes: u64,
    pub packed_bytes: u64,
    pub millis: u64,
    /// Compactions of `ks_blobs` that gave back the space of moved originals.
    pub compactions: u64,
    pub error: Option<String>,
}

impl PackProgress {
    pub fn add(&mut self, report: &PackReport) {
        self.packed += report.packed;
        self.stored += report.stored;
        self.raw_bytes += report.raw_bytes;
        self.packed_bytes += report.packed_bytes;
        self.millis += report.millis;
        self.compactions += u64::from(report.compacted);
        self.done = report.done;
    }
}

pub struct Packer {
    pub codec: Codec,
    pub threads: usize,
    pub progress: Arc<Mutex<PackProgress>>,
    stop: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Packer {
    pub fn new(codec: Codec, threads: usize) -> Self {
        Self {
            codec,
            threads: threads.max(1),
            progress: Arc::default(),
            stop: Arc::default(),
            thread: Mutex::new(None),
        }
    }

    pub fn snapshot(&self) -> PackProgress {
        self.progress
            .lock()
            .map(|progress| progress.clone())
            .unwrap_or_default()
    }

    /// Start the background thread for `vault` unless it is already running.
    pub fn start(&self, vault: Weak<Mounted>) {
        let Ok(mut slot) = self.thread.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.stop.store(false, Ordering::SeqCst);
        let (codec, threads, stop, progress) = (
            self.codec,
            self.threads,
            Arc::clone(&self.stop),
            Arc::clone(&self.progress),
        );
        *slot = Some(thread::spawn(move || {
            run(codec, threads, &vault, &stop, &progress)
        }));
    }

    /// Stop and join the background thread; the current batch finishes or is not applied.
    pub fn stop(&self) {
        let Ok(mut slot) = self.thread.lock() else {
            return;
        };
        if let Some(handle) = slot.take() {
            self.stop.store(true, Ordering::SeqCst);
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

fn run(
    codec: Codec,
    threads: usize,
    vault: &Weak<Mounted>,
    stop: &AtomicBool,
    progress: &Mutex<PackProgress>,
) {
    set(progress, |p| p.running = true);
    while !stop.load(Ordering::SeqCst) {
        let Some(mounted) = vault.upgrade() else {
            break;
        };
        let result = mounted.vault.pack_originals_on(
            codec,
            ORIGINALS_PER_ROUND * threads as u64,
            BATCH_BYTES,
            threads,
        );
        drop(mounted);
        let pause = match result {
            Ok(report) => {
                set(progress, |p| {
                    p.add(&report);
                    p.error = None;
                });
                report.done.then_some(IDLE)
            }
            Err(error) => {
                set(progress, |p| p.error = Some(error.to_string()));
                Some(AFTER_ERROR)
            }
        };
        if let Some(pause) = pause
            && !stop.load(Ordering::SeqCst)
        {
            thread::park_timeout(pause);
        }
    }
    set(progress, |p| p.running = false);
}

fn set(progress: &Mutex<PackProgress>, update: impl FnOnce(&mut PackProgress)) {
    if let Ok(mut progress) = progress.lock() {
        update(&mut progress);
    }
}
