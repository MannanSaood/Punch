//! How much a device may send without anybody being asked. What goes beyond it
//! is not refused: then a person is asked, like for everything else.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(crate) const BYTES_A_DAY: u64 = 1_000_000_000;
/// So that nobody finds a hundred thousand tiny files, and so that one device
/// cannot push everything else out of the history. Folders count as well.
const FILES_A_DAY: u64 = 500;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Kept in memory only, so it starts again with the program.
#[derive(Default)]
pub(crate) struct Allowance(HashMap<String, Vec<(Instant, u64, u64)>>);

impl Allowance {
    /// Whether that much is still possible. If so, it counts from now on, also if
    /// not everything arrives.
    pub fn take(&mut self, device: &str, bytes: u64, files: u64, now: Instant) -> bool {
        let past = self.0.entry(device.into()).or_default();
        past.retain(|(at, ..)| now.duration_since(*at) < DAY);
        let sum = |start: u64, of: fn(&(Instant, u64, u64)) -> u64| {
            past.iter().map(of).fold(start, u64::saturating_add)
        };
        if sum(bytes, |it| it.1) > BYTES_A_DAY || sum(files, |it| it.2) > FILES_A_DAY {
            return false;
        }
        past.push((now, bytes, files));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_has_a_limit_for_each_device() {
        let mut all = Allowance::default();
        let now = Instant::now();
        assert!(all.take("a", BYTES_A_DAY - 1, 1, now));
        assert!(!all.take("a", 2, 1, now));
        assert!(all.take("a", 1, 1, now), "what was refused does not count");
        assert!(!all.take("a", 1, 1, now + DAY / 2));
        assert!(all.take("b", 1, FILES_A_DAY, now));
        assert!(!all.take("b", 1, 1, now));
        assert!(!all.take("c", u64::MAX, 1, now));
        assert!(all.take("a", BYTES_A_DAY, 1, now + DAY));
    }
}
