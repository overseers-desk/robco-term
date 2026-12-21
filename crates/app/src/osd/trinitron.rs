//! The trinitron, an 80s Sony Trinitron TV, which has no channel list. Its
//! chord is the remote's DISPLAY button: the channel mark with the clock, in
//! the corner, taking no keys, and the chord again while it shows takes it
//! away. A channel the user chooses shows its number alone.

use std::time::Instant;

use term::CellMetrics;

use crate::channels::CHANNEL_CAP;

use super::glass::Glass;
use super::mark::{ChannelMark, ClockFormat, MarkLook};
use super::picture::Picture;
use super::{AfterChoice, FrameCtx, OnAir, OsdState, OsdStyle, Raised};

/// Green blocks about a tenth of the glass high, the clock half that, each
/// on a black shadow.
pub const LOOK: MarkLook = MarkLook {
    color: [0.24, 1.0, 0.24, 1.0],
    number_scale: 0.1,
    clock_scale: 0.05,
    shadow: Some([0.0, 0.0, 0.0, 0.8]),
};

/// The trinitron's half of the OSD: the mark it shows, if any.
#[derive(Debug, Default)]
pub struct Trinitron {
    mark: Option<ChannelMark>,
}

impl OsdStyle for Trinitron {
    /// No list: one page holds every slot, so a chord's digits name the slot.
    fn page_rows(&self, _: &Glass, _: CellMetrics) -> i32 {
        CHANNEL_CAP as i32
    }

    fn raised(&mut self, now: Instant, on_air: OnAir) -> Raised {
        self.mark = match self.mark {
            Some(mark) if mark.alpha(now) > 0.0 => None,
            _ => Some(ChannelMark { since: now, number: on_air.slot, clock: Some(ClockFormat::HoursMinutes) }),
        };
        Raised::Glance
    }

    fn choice_landed(&mut self, now: Instant, _: bool, on_air: OnAir) -> AfterChoice {
        self.mark = Some(ChannelMark { since: now, number: on_air.slot, clock: None });
        AfterChoice::Gone
    }

    fn lowered(&mut self, _: Instant) {
        self.mark = None;
    }

    fn frame(&self, _: &OsdState, ctx: &FrameCtx) -> Option<Picture> {
        self.mark?.picture(ctx, &LOOK)
    }

    /// The mark's own changes, and once it has faded one frame more to draw
    /// it gone; then nothing.
    fn frame_drawn(&mut self, now: Instant, wall: chrono::NaiveDateTime, _: &OsdState) -> Option<Instant> {
        let mark = self.mark?;
        let next = mark.next_change(now, wall);
        if next.is_none() {
            self.mark = None;
            return Some(now);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{NOTICE_FADE, NOTICE_HOLD};

    const ON_AIR: OnAir = OnAir { bank: 0, slot: 12 };

    fn wall() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 21).unwrap().and_hms_opt(10, 42, 7).unwrap()
    }

    /// The chord shows the number with the clock and leaves the keys to the
    /// program; pressed again while it shows, it takes it away, and once it
    /// has gone it shows it afresh.
    #[test]
    fn the_chord_is_the_display_button() {
        let at = Instant::now();
        let mut tv = Trinitron::default();
        assert_eq!(tv.raised(at, ON_AIR), Raised::Glance);
        assert_eq!(tv.mark, Some(ChannelMark { since: at, number: 12, clock: Some(ClockFormat::HoursMinutes) }));
        assert_eq!(tv.raised(at + NOTICE_HOLD, ON_AIR), Raised::Glance);
        assert_eq!(tv.mark, None, "the chord again hides it");
        tv.raised(at, ON_AIR);
        let later = at + NOTICE_HOLD + NOTICE_FADE;
        tv.raised(later, ON_AIR);
        assert_eq!(tv.mark.map(|mark| mark.since), Some(later), "a faded mark is shown afresh");
    }

    #[test]
    fn a_choice_shows_the_number_alone() {
        let at = Instant::now();
        let mut tv = Trinitron::default();
        assert_eq!(tv.choice_landed(at, false, OnAir { bank: 0, slot: 3 }), AfterChoice::Gone);
        assert_eq!(tv.mark, Some(ChannelMark { since: at, number: 3, clock: None }));
        tv.lowered(at);
        assert_eq!(tv.mark, None);
    }

    /// A frame at the hold's end and each through the fade, one more once it
    /// has faded, and none after.
    #[test]
    fn it_wakes_through_the_mark_and_never_after() {
        let at = Instant::now();
        let mut tv = Trinitron::default();
        assert_eq!(tv.frame_drawn(at, wall(), &OsdState::Down), None, "nothing shown, nothing owed");
        tv.choice_landed(at, false, ON_AIR);
        assert_eq!(tv.frame_drawn(at, wall(), &OsdState::Down), Some(at + NOTICE_HOLD));
        let fading = at + NOTICE_HOLD + NOTICE_FADE / 2;
        assert_eq!(tv.frame_drawn(fading, wall(), &OsdState::Down), Some(fading));
        let gone = at + NOTICE_HOLD + NOTICE_FADE;
        assert_eq!(tv.frame_drawn(gone, wall(), &OsdState::Down), Some(gone), "the frame that draws it gone");
        assert_eq!(tv.frame_drawn(gone, wall(), &OsdState::Down), None);
    }

    #[test]
    fn its_face_is_the_egas_eight_by_eight() {
        let mut cfg = config::Config::default();
        cfg.chassis = config::presets::chassis_kit(config::ChassisName::Trinitron);
        let face = crate::osd::face(&cfg);
        assert_eq!(face.name, "IBM_EGA_8x8");
        let cell = crate::osd::cell(face);
        assert_eq!((cell.width, cell.height), (8, 8));
    }
}
