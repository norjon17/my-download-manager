/// Token-bucket speed limiter, shareable across connections and downloads.
/// `None` rate = unlimited. The rate can change while downloads run.
pub struct Limiter {
    _private: (),
}

impl Limiter {
    pub fn new(bytes_per_sec: Option<u64>) -> Self {
        let _ = bytes_per_sec;
        todo!("engine-dev")
    }
    pub fn set_rate(&self, bytes_per_sec: Option<u64>) {
        let _ = bytes_per_sec;
        todo!("engine-dev")
    }
    pub fn rate(&self) -> Option<u64> {
        todo!("engine-dev")
    }
    /// Wait until `n` bytes may pass.
    pub async fn acquire(&self, n: usize) {
        let _ = n;
        todo!("engine-dev")
    }
}
