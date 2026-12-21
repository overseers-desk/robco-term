//! The wall clock as an OSD chassis shows it: how it reads, and when it next
//! turns, which is when a frame is owed to draw the new reading.

use std::time::{Duration, Instant};

use chrono::Timelike;

/// How a clock reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockFormat {
    /// `10:42`
    HoursMinutes,
    /// `10:42:07`
    HoursMinutesSeconds,
}

impl ClockFormat {
    /// The clock at `wall`, on the 24-hour dial.
    pub fn text(self, wall: chrono::NaiveDateTime) -> String {
        match self {
            ClockFormat::HoursMinutes => format!("{:02}:{:02}", wall.hour(), wall.minute()),
            ClockFormat::HoursMinutesSeconds => {
                format!("{:02}:{:02}:{:02}", wall.hour(), wall.minute(), wall.second())
            }
        }
    }

    /// How long after `wall` the clock next reads differently.
    pub fn until_change(self, wall: chrono::NaiveDateTime) -> Duration {
        // A leap second's nanoseconds run past a whole second.
        let into_second = Duration::from_nanos(u64::from(wall.nanosecond().min(999_999_999)));
        let second = Duration::from_secs(1) - into_second;
        match self {
            ClockFormat::HoursMinutes => second + Duration::from_secs(u64::from(59 - wall.second().min(59))),
            ClockFormat::HoursMinutesSeconds => second,
        }
    }
}

/// A shown clock's turns, as [`super::OsdStyle::frame_drawn`] is asked for
/// them. Default while no clock shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockTurns {
    /// The turn last given, until it is reached.
    due: Option<Instant>,
}

impl ClockTurns {
    /// When a frame is next owed for a clock reading as `format`, asked at
    /// `now` with the wall reading `wall`: the clock's next turn, and once
    /// that turn is reached, `now`, the frame that draws the new reading,
    /// the turn after it being given when asked next.
    pub fn next(&mut self, now: Instant, wall: chrono::NaiveDateTime, format: ClockFormat) -> Instant {
        if let Some(due) = self.due.filter(|&due| due > now) {
            return due;
        }
        let owed = self.due.is_some();
        let due = now + format.until_change(wall);
        self.due = Some(due);
        if owed {
            now
        } else {
            due
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(h: u32, m: u32, s: u32, ms: u32) -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 21)
            .unwrap()
            .and_hms_milli_opt(h, m, s, ms)
            .unwrap()
    }

    #[test]
    fn it_reads_on_the_twenty_four_hour_dial() {
        assert_eq!(ClockFormat::HoursMinutes.text(wall(21, 5, 3, 0)), "21:05");
        assert_eq!(ClockFormat::HoursMinutesSeconds.text(wall(9, 5, 3, 0)), "09:05:03");
    }

    #[test]
    fn it_next_reads_differently_at_the_turn_of_its_last_field() {
        assert_eq!(ClockFormat::HoursMinutes.until_change(wall(10, 42, 58, 500)), Duration::from_millis(1500));
        assert_eq!(ClockFormat::HoursMinutesSeconds.until_change(wall(10, 42, 7, 250)), Duration::from_millis(750));
    }

    /// Woken when the clock turns, a frame is owed to draw the new reading,
    /// and asked again after that frame the turn after is given.
    #[test]
    fn the_clocks_turn_owes_a_frame() {
        let at = Instant::now();
        let mut minutes = ClockTurns::default();
        let turn = at + Duration::from_millis(1500);
        assert_eq!(minutes.next(at, wall(10, 42, 58, 500), ClockFormat::HoursMinutes), turn);
        let between = at + Duration::from_millis(500);
        assert_eq!(minutes.next(between, wall(10, 42, 59, 0), ClockFormat::HoursMinutes), turn, "nothing between");
        assert_eq!(minutes.next(turn, wall(10, 43, 0, 0), ClockFormat::HoursMinutes), turn, "owed as it turns");
        let frame = turn + Duration::from_millis(16);
        let after = frame + Duration::from_millis(59_984);
        assert_eq!(minutes.next(frame, wall(10, 43, 0, 16), ClockFormat::HoursMinutes), after, "then the turn after");

        let mut seconds = ClockTurns::default();
        let tick = at + Duration::from_millis(750);
        assert_eq!(seconds.next(at, wall(10, 42, 7, 250), ClockFormat::HoursMinutesSeconds), tick);
        assert_eq!(seconds.next(tick, wall(10, 42, 8, 0), ClockFormat::HoursMinutesSeconds), tick);
        let frame = tick + Duration::from_millis(16);
        let next = frame + Duration::from_millis(984);
        assert_eq!(seconds.next(frame, wall(10, 42, 8, 16), ClockFormat::HoursMinutesSeconds), next);
    }
}
