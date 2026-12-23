//! Progress numbers of a running transfer: bytes, rate over a short window and the time left.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How far back the transfer rate looks. Long enough to calm bursts, short enough to follow a
/// stalling link.
const RATE_WINDOW: Duration = Duration::from_secs(3);

/// A snapshot of a running transfer, sent about ten times a second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferUpdate {
    /// Bytes moved so far over all files of the transfer.
    pub bytes_done: u64,
    /// Bytes to move in total; `0` while a folder is still being measured.
    pub total_bytes: u64,
    /// Bytes per second over the last seconds.
    pub rate_bps: u64,
    /// Estimated seconds left, `None` while the rate is unknown.
    pub eta_secs: Option<u64>,
    /// Files finished.
    pub files_done: u32,
    /// Files in the whole transfer; `0` while a folder is still being measured.
    pub files_total: u32,
    /// The file being moved now.
    pub current: String,
    /// The transfer is still counting what it has to move.
    pub scanning: bool,
}

/// Turns byte counts at points in time into a rate and an ETA.
#[derive(Debug, Default)]
pub struct RateEstimator {
    samples: VecDeque<(Instant, u64)>,
}

impl RateEstimator {
    /// Records that `bytes` had been moved in total at `at`.
    pub fn push(&mut self, at: Instant, bytes: u64) {
        self.samples.push_back((at, bytes));
        while self
            .samples
            .front()
            .is_some_and(|(t, _)| at.saturating_duration_since(*t) > RATE_WINDOW)
        {
            self.samples.pop_front();
        }
    }

    /// Bytes per second across the window; `0` until two samples at least 200 ms apart exist.
    pub fn rate(&self) -> u64 {
        let (Some(&(t0, b0)), Some(&(t1, b1))) = (self.samples.front(), self.samples.back()) else {
            return 0;
        };
        let span = t1.saturating_duration_since(t0);
        if span < Duration::from_millis(200) {
            return 0;
        }
        (b1.saturating_sub(b0) as f64 / span.as_secs_f64()) as u64
    }

    /// Seconds until `total` bytes are done at the current rate.
    pub fn eta_secs(&self, done: u64, total: u64) -> Option<u64> {
        let rate = self.rate();
        (rate > 0 && total > done).then(|| (total - done).div_ceil(rate))
    }
}

/// Shared counters of one transfer, written by its file tasks and read by the progress ticker,
/// plus the temporary files that must go if it stops early.
#[derive(Default)]
pub(crate) struct Meter {
    done: AtomicU64,
    total: AtomicU64,
    files_done: AtomicU32,
    files_total: AtomicU32,
    scanning: AtomicBool,
    current: Mutex<String>,
    remote_parts: Mutex<Vec<String>>,
    local_parts: Mutex<Vec<PathBuf>>,
}

impl Meter {
    pub(crate) fn add_bytes(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    pub(crate) fn bytes_done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    pub(crate) fn set_plan(&self, files: u32, bytes: u64) {
        self.files_total.store(files, Ordering::Relaxed);
        self.total.store(bytes, Ordering::Relaxed);
    }

    pub(crate) fn set_scanning(&self, scanning: bool) {
        self.scanning.store(scanning, Ordering::Relaxed);
    }

    pub(crate) fn file_started(&self, name: &str) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = name.to_owned();
    }

    pub(crate) fn file_finished(&self) {
        self.files_done.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self, rate: &RateEstimator) -> TransferUpdate {
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        TransferUpdate {
            bytes_done: done,
            total_bytes: total,
            rate_bps: rate.rate(),
            eta_secs: rate.eta_secs(done, total),
            files_done: self.files_done.load(Ordering::Relaxed),
            files_total: self.files_total.load(Ordering::Relaxed),
            current: self.current.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            scanning: self.scanning.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn track_remote_part(&self, path: &str) {
        self.remote_parts.lock().unwrap_or_else(|e| e.into_inner()).push(path.to_owned());
    }

    pub(crate) fn release_remote_part(&self, path: &str) {
        self.remote_parts.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p != path);
    }

    pub(crate) fn take_remote_parts(&self) -> Vec<String> {
        std::mem::take(&mut *self.remote_parts.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(crate) fn track_local_part(&self, path: PathBuf) {
        self.local_parts.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    }

    pub(crate) fn release_local_part(&self, path: &Path) {
        self.local_parts.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p.as_path() != path);
    }

    pub(crate) fn take_local_parts(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.local_parts.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_follows_the_recent_window_not_the_whole_history() {
        let start = Instant::now();
        let mut est = RateEstimator::default();
        est.push(start, 0);
        est.push(start + Duration::from_secs(1), 10_000_000);
        assert_eq!(est.rate(), 10_000_000);
        // The link then slows to 1 MB/s: five seconds later the fast start has left the window.
        for s in 2..=6u64 {
            est.push(start + Duration::from_secs(s), 10_000_000 + (s - 1) * 1_000_000);
        }
        assert_eq!(est.rate(), 1_000_000);
        assert_eq!(est.eta_secs(15_000_000, 20_000_000), Some(5));
    }

    #[test]
    fn no_rate_and_no_eta_before_two_samples_are_far_enough_apart() {
        let start = Instant::now();
        let mut est = RateEstimator::default();
        est.push(start, 0);
        est.push(start + Duration::from_millis(50), 500);
        assert_eq!(est.rate(), 0);
        assert_eq!(est.eta_secs(500, 5000), None);
    }
}
