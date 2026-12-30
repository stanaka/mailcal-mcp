//! Pure time authorization using signed Unix seconds.

/// Mail receipts use optional absolute `[start, end)` bounds and an optional
/// rolling history window `[now - history, now]`.
#[derive(Clone, Copy, Debug)]
pub struct MailPolicy {
    start: Option<i64>,
    end: Option<i64>,
    history: Option<i64>,
}

impl MailPolicy {
    pub fn new(start: Option<i64>, end: Option<i64>, history: Option<i64>) -> Option<Self> {
        if !valid_absolute(start, end) || history.is_some_and(|seconds| seconds < 0) {
            return None;
        }
        Some(Self {
            start,
            end,
            history,
        })
    }

    pub fn allows_receipt(&self, now: i64, received_at: i64) -> bool {
        if !contains_point(self.start, self.end, received_at) {
            return false;
        }
        match self.history {
            Some(history) => now
                .checked_sub(history)
                .is_some_and(|lower| received_at >= lower && received_at <= now),
            None => true,
        }
    }
}

/// Calendar occurrences use optional absolute `[start, end)` bounds and
/// optional independent rolling bounds `[now - past, now + future)`.
#[derive(Clone, Copy, Debug)]
pub struct CalendarPolicy {
    start: Option<i64>,
    end: Option<i64>,
    past: Option<i64>,
    future: Option<i64>,
}

impl CalendarPolicy {
    pub fn new(
        start: Option<i64>,
        end: Option<i64>,
        past: Option<i64>,
        future: Option<i64>,
    ) -> Option<Self> {
        if !valid_absolute(start, end)
            || past.is_some_and(|seconds| seconds < 0)
            || future.is_some_and(|seconds| seconds < 0)
        {
            return None;
        }
        Some(Self {
            start,
            end,
            past,
            future,
        })
    }

    pub fn allows_occurrence(&self, now: i64, start: i64, end: i64) -> bool {
        if start >= end {
            return false;
        }
        if self.start.is_some_and(|bound| start < bound)
            || self.end.is_some_and(|bound| end > bound)
        {
            return false;
        }
        if let Some(past) = self.past {
            let Some(lower) = now.checked_sub(past) else {
                return false;
            };
            if start < lower {
                return false;
            }
        }
        if let Some(future) = self.future {
            let Some(upper) = now.checked_add(future) else {
                return false;
            };
            if end > upper {
                return false;
            }
        }
        true
    }
}

fn valid_absolute(start: Option<i64>, end: Option<i64>) -> bool {
    match (start, end) {
        (Some(start), Some(end)) => start < end,
        _ => true,
    }
}

fn contains_point(start: Option<i64>, end: Option<i64>, point: i64) -> bool {
    start.is_none_or(|bound| point >= bound) && end.is_none_or(|bound| point < bound)
}
