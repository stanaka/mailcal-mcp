use std::time::{Duration, SystemTime};

/// A test-local clock that changes only when explicitly advanced.
pub struct ControlledClock {
    now: SystemTime,
}

impl ControlledClock {
    pub fn new(start: SystemTime) -> Self {
        Self { now: start }
    }

    pub fn now(&self) -> SystemTime {
        self.now
    }

    /// Return the new time, leaving the clock unchanged on overflow.
    pub fn checked_advance(&mut self, elapsed: Duration) -> Option<SystemTime> {
        self.now = self.now.checked_add(elapsed)?;
        Some(self.now)
    }
}
