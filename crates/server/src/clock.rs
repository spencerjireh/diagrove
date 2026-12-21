//! The server's clock. In production it is the system clock. With
//! `DIAGROVE_TEST_CLOCK=1` (only allowed on a localhost public URL) tests can move it
//! forward through `POST /api/test/clock`, so that session expiry, link and token
//! expiry, rate-limit windows and the 30-day purge can be checked without waiting.

use std::sync::atomic::{AtomicI64, Ordering};
use time::{Duration, OffsetDateTime};

#[derive(Debug, Default)]
pub struct Clock {
    offset_ms: AtomicI64,
}

impl Clock {
    pub fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc() + Duration::milliseconds(self.offset_ms.load(Ordering::SeqCst))
    }

    /// Moves the clock forward; never backward.
    pub fn advance(&self, seconds: i64) {
        self.offset_ms
            .fetch_add(seconds.max(0).saturating_mul(1000), Ordering::SeqCst);
    }

    pub fn offset_seconds(&self) -> i64 {
        self.offset_ms.load(Ordering::SeqCst) / 1000
    }
}
