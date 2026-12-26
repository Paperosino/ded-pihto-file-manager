/// Hard resource ceilings. Reservation can evict settled independent history.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Limits {
    /// Maximum on-disk segment size.
    pub bytes: usize,
    /// Maximum single JSONL record size including newline.
    pub record_bytes: usize,
    /// Maximum events retained in memory.
    pub events: usize,
    /// Maximum operation IDs retained in one segment.
    pub operations: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self { bytes: 64 * 1024 * 1024, record_bytes: 64 * 1024, events: 100_000, operations: 500 }
    }
}

impl Limits {
    /// Set all journal ceilings explicitly. Journal admission validates the limits.
    pub const fn new(bytes: usize, record_bytes: usize, events: usize, operations: usize) -> Self {
        Self { bytes, record_bytes, events, operations }
    }
}
