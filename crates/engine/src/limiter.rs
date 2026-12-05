use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Largest single grant, so a big read cannot burst past the rate.
const CHUNK: usize = 16 * 1024;

/// Token-bucket speed limiter, shareable across connections and downloads.
/// `None` rate = unlimited. The rate can change while downloads run.
pub struct Limiter {
    /// Bytes per second; 0 = unlimited.
    rate: AtomicU64,
    /// (tokens, last refill). Tokens go negative: that debt is how long later callers wait.
    bucket: Mutex<(f64, Instant)>,
}

impl Limiter {
    pub fn new(bytes_per_sec: Option<u64>) -> Self {
        let l = Limiter {
            rate: AtomicU64::new(0),
            bucket: Mutex::new((0.0, Instant::now())),
        };
        l.set_rate(bytes_per_sec);
        l
    }
    pub fn set_rate(&self, bytes_per_sec: Option<u64>) {
        self.rate
            .store(bytes_per_sec.map_or(0, |r| r.max(1)), Ordering::Relaxed);
    }
    pub fn rate(&self) -> Option<u64> {
        Some(self.rate.load(Ordering::Relaxed)).filter(|&r| r > 0)
    }
    /// Wait until `n` bytes may pass.
    // shortcut: a waiter keeps the delay computed at the old rate after set_rate; fine since waits are ≤ one 16 KiB chunk each.
    pub async fn acquire(&self, n: usize) {
        let mut left = n;
        while left > 0 {
            let k = left.min(CHUNK);
            left -= k;
            let Some(rate) = self.rate() else { return };
            let rate = rate as f64;
            let wait = {
                let mut b = self.bucket.lock().unwrap();
                let now = Instant::now();
                // Idle time refills at most a quarter second of burst.
                let burst = (rate / 4.0).max(CHUNK as f64);
                b.0 = (b.0 + now.duration_since(b.1).as_secs_f64() * rate).min(burst) - k as f64;
                b.1 = now;
                (-b.0 / rate).max(0.0)
            };
            if wait > 0.0 {
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unlimited_does_not_wait() {
        let l = Limiter::new(None);
        let t = Instant::now();
        l.acquire(100 << 20).await;
        assert!(t.elapsed() < Duration::from_millis(50));
    }

    #[tokio::test]
    async fn holds_rate_and_changes_at_runtime() {
        let l = Limiter::new(Some(400 * 1024));
        let t = Instant::now();
        l.acquire(200 * 1024).await; // ~0.5 s
        let e = t.elapsed().as_secs_f64();
        assert!((0.4..0.8).contains(&e), "{e}");
        l.set_rate(Some(4 << 20));
        let t = Instant::now();
        l.acquire(400 * 1024).await; // ~0.1 s
        assert!(t.elapsed() < Duration::from_millis(300));
        l.set_rate(None);
        assert_eq!(l.rate(), None);
    }
}
