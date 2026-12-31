//! The ranges settings accept, set in Settings with a − / + stepper.
//!
//! Each setting takes any multiple of its step between its minimum and its
//! maximum, in milliseconds unless its comment says otherwise. Every range
//! lives here so the backend uses one set of numbers. The settings contract
//! test writes them to `src/settings/settingsContract.json`, which
//! `src/settings/timing.ts` reads.
//!
//! When you add a range, also list it in `contract()` in
//! `settings_contract.rs` and export it from `src/settings/timing.ts`.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TimeRange {
    pub min: u32,
    pub max: u32,
    pub step: u32,
}

impl TimeRange {
    pub const fn new(min: u32, max: u32, step: u32) -> Self {
        Self { min, max, step }
    }

    pub fn contains(self, ms: u32) -> bool {
        (self.min..=self.max).contains(&ms) && ms.is_multiple_of(self.step)
    }

    /// `contains` for a setting stored as `u64`.
    pub fn contains_u64(self, ms: u64) -> bool {
        u32::try_from(ms).is_ok_and(|ms| self.contains(ms))
    }

    /// Between the ends, on the step or not, for a setting that has always
    /// accepted any value in its range.
    pub fn within(self, value: u64) -> bool {
        (u64::from(self.min)..=u64::from(self.max)).contains(&value)
    }

    /// `value` moved to the nearer end when it is outside the range.
    pub fn clamp(self, value: u64) -> u64 {
        value.clamp(u64::from(self.min), u64::from(self.max))
    }
}

/// Click when I stop: the wait before clicking.
pub const DWELL_CLICK_DELAY: TimeRange = TimeRange::new(100, 10_000, 100);
/// Repeat held keys: the delay before the first repeat.
pub const KEY_REPEAT_INITIAL_DELAY: TimeRange = TimeRange::new(0, 2000, 50);
/// Repeat held keys: the time between repeats. Switchify Remote is told
/// 100 to 1000 ms, so the range stays inside it.
pub const KEY_REPEAT_INTERVAL: TimeRange = TimeRange::new(100, 1000, 50);
/// Repeat mouse movement and scrolling: the time between moves, and between
/// scrolls. Switchify Remote is told 100 to 2000 ms, so the range stays
/// inside it.
pub const MOUSE_REPEAT_INTERVAL: TimeRange = TimeRange::new(100, 2000, 50);
/// Repeat mouse movement: how long the pointer takes to reach full speed.
/// 0 turns acceleration off.
pub const MOUSE_REPEAT_ACCELERATION: TimeRange = TimeRange::new(0, 3000, 100);
/// Move in blocks: a set time between block hops. 0, the mouse panel's scan
/// speed, is allowed beside this range.
pub const MOUSE_BLOCK_INTERVAL: TimeRange = TimeRange::new(100, 10_000, 100);
/// Press timing: how long a switch is held before a press counts. 0 is off.
pub const SWITCH_ACCEPT: TimeRange = TimeRange::new(0, 2000, 50);
/// Press timing: how long presses are ignored after a press. 0 is off.
pub const SWITCH_IGNORE_REPEAT: TimeRange = TimeRange::new(0, 3000, 50);
/// Scanning: extra time on the first item. 0 is off. A saved time outside
/// this range falls back to off rather than failing the other settings.
pub const FIRST_ITEM: TimeRange = TimeRange::new(0, 3000, 100);
/// Scanning: how long an open panel goes without a switch before it hides,
/// while that is on. A saved time outside this range falls back to the
/// default rather than failing the other settings.
pub const HIDE_PANEL_AFTER: TimeRange = TimeRange::new(5000, 300_000, 5000);
/// Scanning: the auto scan rate, the time on each item, shared and per
/// scanner. Settings and the menu move it by the step, but any millisecond
/// in the range is accepted, as earlier builds did.
pub const SCAN_RATE: TimeRange = TimeRange::new(100, 10_000, 100);
/// Point scanning: the wait before auto select clicks.
pub const AUTO_SELECT_DELAY: TimeRange = TimeRange::new(100, 100_000, 100);
/// Switches: the time each hold action takes. Settings moves it by the step,
/// but any millisecond in the range is accepted, as earlier builds did.
pub const HOLD_INTERVAL: TimeRange = TimeRange::new(250, 5000, 50);
/// Pointer speed: a percentage of the base step, not a time. `pointer_speed`
/// and `src/settings/pointerSpeedScale.ts` show it as a level from 1 to 10.
pub const POINTER_SCALE_PERCENT: TimeRange = TimeRange::new(5, 1350, 5);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_takes_multiples_of_its_step_between_its_ends() {
        let range = TimeRange::new(100, 1000, 50);
        for ms in [100, 150, 250, 950, 1000] {
            assert!(range.contains(ms), "{ms}");
        }
        for ms in [0, 50, 125, 1050, u32::MAX] {
            assert!(!range.contains(ms), "{ms}");
        }
    }

    #[test]
    fn every_earlier_choice_is_still_accepted() {
        for ms in [500, 1000, 1500, 2000, 3000, 4000, 5000, 6000, 7000, 8000] {
            assert!(DWELL_CLICK_DELAY.contains(ms), "dwell {ms}");
        }
        for ms in [0, 250, 500, 1000] {
            assert!(KEY_REPEAT_INITIAL_DELAY.contains(ms), "delay {ms}");
        }
        for ms in [100, 250, 500, 1000] {
            assert!(KEY_REPEAT_INTERVAL.contains(ms), "interval {ms}");
        }
        for ms in [100, 250, 500, 1000] {
            assert!(MOUSE_REPEAT_INTERVAL.contains(ms), "mouse interval {ms}");
        }
        for ms in [0, 500, 1000, 2000] {
            assert!(MOUSE_REPEAT_ACCELERATION.contains(ms), "acceleration {ms}");
        }
        for ms in [0, 100, 200, 300, 500, 1000] {
            assert!(SWITCH_ACCEPT.contains_u64(ms), "accept {ms}");
        }
        for ms in [0, 250, 500, 1000, 2000] {
            assert!(SWITCH_IGNORE_REPEAT.contains_u64(ms), "ignore {ms}");
        }
        for ms in [0, 500, 1000, 1500, 2000] {
            assert!(FIRST_ITEM.contains_u64(ms), "first item {ms}");
        }
    }

    #[test]
    fn scan_rate_and_hold_interval_take_any_millisecond_between_their_ends() {
        for ms in [100, 150, 1234, 10_000] {
            assert!(SCAN_RATE.within(ms), "scan rate {ms}");
        }
        for ms in [99, 10_001] {
            assert!(!SCAN_RATE.within(ms), "scan rate {ms}");
        }
        for ms in [250, 333, 5000] {
            assert!(HOLD_INTERVAL.within(ms), "hold {ms}");
        }
        for ms in [249, 5001] {
            assert!(!HOLD_INTERVAL.within(ms), "hold {ms}");
        }
        assert_eq!(SCAN_RATE.clamp(0), 100);
        assert_eq!(SCAN_RATE.clamp(20_000), 10_000);
        assert_eq!(SCAN_RATE.clamp(150), 150);
    }

    #[test]
    fn a_u64_time_beyond_u32_is_outside_every_range() {
        let range = TimeRange::new(0, u32::MAX, 1);
        assert!(range.contains_u64(u64::from(u32::MAX)));
        assert!(!range.contains_u64(u64::from(u32::MAX) + 1));
    }
}
