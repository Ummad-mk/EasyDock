//! Spring progress and hover latch shared by the Edge Panel and the Top Pill.
//!
//! Both islands used to keep the same fields twice on `Dock` (`edge_*` and `top_*`), and the
//! expand/collapse glide was written out twice. The numbers here are the ones those fields held.

use std::time::{Duration, Instant};

/// Critically damped entrance. Deliberate, so the panel arrives instead of popping.
pub(super) const EXPAND_SPRING_MS: f32 = 380.0;
/// Crisper exit than the entrance.
pub(super) const COLLAPSE_SPRING_MS: f32 = 280.0;
/// Clock Pill <-> slim Edge Strip while the Top Pill is idle.
pub(super) const MORPH_SPRING_MS: f32 = 320.0;
const SETTLE_EPS: f32 = 0.0008;

/// One spring glide: where it is (`value`), the pose it was released from, and a generation that
/// cancels the previous frame loop when a newer glide starts.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpringTrack {
    pub value: f32,
    vel: f32,
    from: f32,
    pub to: f32,
    started_ms: u64,
    settle_ms: u32,
    spring_ms: f32,
    generation: u32,
}

/// What [`SpringTrack::retarget`] decided.
pub(super) enum Retarget {
    /// Already there, or animations are off. The caller lays the dock out once and does not spawn a loop.
    Snap,
    /// A frame loop should run until [`SpringTrack::advance`] reports settled or a newer glide wins.
    /// `grow` is an open-from-rest: the swapchain has to expand before the first frame.
    Glide { generation: u32, grow: bool },
}

/// What [`SpringTrack::retarget_morph`] decided. `grow_bounds` asks for a layout so the idle
/// swapchain is the larger of the two resting sizes while the morph is in flight.
pub(super) enum Morph {
    Snap,
    Glide { generation: u32, grow_bounds: bool },
}

impl SpringTrack {
    /// Resting at `value`. `spring_ms` is what the next sample uses until a retarget replaces it.
    pub(super) fn rest(value: f32, spring_ms: f32) -> Self {
        Self {
            value,
            vel: 0.0,
            from: value,
            to: value,
            started_ms: 0,
            settle_ms: 0,
            spring_ms,
            generation: 0,
        }
    }

    /// Distance left, speed, and whether the glide has reached its settle time.
    fn sample(&self, now_ms: u64) -> (f32, f32, bool) {
        let elapsed = now_ms.saturating_sub(self.started_ms);
        if self.settle_ms == 0 || elapsed >= u64::from(self.settle_ms) {
            return (self.to, 0.0, true);
        }
        let spring = rf_win::dock::spring::Spring::smooth(self.spring_ms.max(120.0));
        let (err, v) = spring.at(self.from - self.to, self.vel, elapsed as f32);
        ((self.to + err).clamp(0.0, 1.0), v, false)
    }

    /// Drop any in-flight frame loop. The value itself is left for `hold` or `retarget`.
    pub(super) fn bump_gen(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    /// Sit at `value` with no velocity. Does not touch `spring_ms` or the generation.
    pub(super) fn hold(&mut self, value: f32, now_ms: u64) {
        self.value = value;
        self.from = value;
        self.to = value;
        self.vel = 0.0;
        self.settle_ms = 0;
        self.started_ms = now_ms;
    }

    /// Aim the expand/collapse spring at `to` (0 collapsed, 1 expanded).
    pub(super) fn retarget(
        &mut self,
        to: f32,
        spring_ms: f32,
        now_ms: u64,
        animations_on: bool,
    ) -> Retarget {
        self.bump_gen();
        let generation = self.generation;
        let (cur_x, cur_v, _) = self.sample(now_ms);
        if !animations_on || (cur_x - to).abs() < 0.002 && cur_v.abs() < 0.0005 {
            self.hold(to, now_ms);
            self.spring_ms = spring_ms;
            return Retarget::Snap;
        }
        let grow = to == 1.0 && cur_x <= 0.0;
        let spring = rf_win::dock::spring::Spring::smooth(spring_ms);
        self.from = cur_x;
        self.to = to;
        self.vel = cur_v;
        self.started_ms = now_ms;
        self.spring_ms = spring_ms;
        self.settle_ms = spring
            .settle_ms(cur_x - to, cur_v, SETTLE_EPS)
            .ceil()
            .min(2000.0) as u32;
        if grow {
            // A hair above 0 so the next layout allocates the expanded swapchain instead of the handle.
            self.value = 0.001;
        }
        Retarget::Glide { generation, grow }
    }

    /// Aim the idle Clock Pill / Edge Strip morph at `to`. `spring_ms` stays the morph spring.
    pub(super) fn retarget_morph(&mut self, to: f32, now_ms: u64, animations_on: bool) -> Morph {
        let to = to.clamp(0.0, 1.0);
        self.bump_gen();
        let generation = self.generation;
        let (cur_x, cur_v, _) = self.sample(now_ms);
        if !animations_on || (cur_x - to).abs() < 0.002 && cur_v.abs() < 0.0005 {
            self.hold(to, now_ms);
            return Morph::Snap;
        }
        let grow_bounds = to < cur_x && (cur_x >= 0.999 || cur_x <= 0.001);
        let spring = rf_win::dock::spring::Spring::smooth(self.spring_ms);
        self.from = cur_x;
        self.to = to;
        self.vel = cur_v;
        self.started_ms = now_ms;
        self.settle_ms = spring
            .settle_ms(cur_x - to, cur_v, SETTLE_EPS)
            .ceil()
            .min(2000.0) as u32;
        // Step off an endpoint so the morph is visible to the layout on the first frame.
        if to < 1.0 && self.value >= 1.0 {
            self.value = 0.998;
        } else if to > 0.0 && self.value <= 0.0 {
            self.value = 0.002;
        }
        Morph::Glide {
            generation,
            grow_bounds,
        }
    }

    /// One frame of the glide started by `generation`.
    /// `None`: a newer retarget cancelled it. `Some(true)`: it has settled.
    pub(super) fn advance(&mut self, now_ms: u64, generation: u32) -> Option<bool> {
        if self.generation != generation {
            return None;
        }
        let (x, _, settled) = self.sample(now_ms);
        self.value = if settled { self.to } else { x };
        Some(settled)
    }
}

/// Open / closed, plus the dwell timers that open after a hover and close after a leave.
#[derive(Clone, Copy, Debug)]
pub(super) struct HoverLatch {
    pub open: bool,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
}

impl HoverLatch {
    pub(super) fn closed() -> Self {
        Self {
            open: false,
            hover_since: None,
            leave_since: None,
        }
    }

    pub(super) fn clear(&mut self) {
        self.hover_since = None;
        self.leave_since = None;
    }

    /// `Some(true)` when it opens, `Some(false)` when it closes, `None` when it stays put.
    /// `kept` (a menu or preview is holding it) opens and stays open without waiting.
    pub(super) fn poll(
        &mut self,
        hot: bool,
        kept: bool,
        now: Instant,
        open_delay: Duration,
        close_delay: Duration,
    ) -> Option<bool> {
        if !self.open {
            if hot || kept {
                let since = *self.hover_since.get_or_insert(now);
                if kept || now.duration_since(since) >= open_delay {
                    self.open = true;
                    self.clear();
                    return Some(true);
                }
            } else {
                self.hover_since = None;
            }
        } else if hot || kept {
            self.leave_since = None;
        } else {
            let since = *self.leave_since.get_or_insert(now);
            if now.duration_since(since) >= close_delay {
                self.open = false;
                self.leave_since = None;
                return Some(false);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_waits_out_the_open_delay_unless_a_menu_keeps_it() {
        let t0 = Instant::now();
        let open_delay = Duration::from_millis(80);
        let close_delay = Duration::from_millis(200);
        let mut latch = HoverLatch::closed();
        assert_eq!(latch.poll(true, false, t0, open_delay, close_delay), None);
        assert!(!latch.open);
        assert_eq!(
            latch.poll(
                true,
                false,
                t0 + Duration::from_millis(79),
                open_delay,
                close_delay
            ),
            None
        );
        assert_eq!(
            latch.poll(true, false, t0 + open_delay, open_delay, close_delay),
            Some(true)
        );
        assert!(latch.open);

        let mut held = HoverLatch::closed();
        assert_eq!(
            held.poll(false, true, t0, open_delay, close_delay),
            Some(true)
        );
    }

    #[test]
    fn leaving_closes_only_after_the_close_delay() {
        let t0 = Instant::now();
        let mut latch = HoverLatch {
            open: true,
            hover_since: None,
            leave_since: None,
        };
        let open_delay = Duration::from_millis(40);
        let close_delay = Duration::from_millis(100);
        assert_eq!(latch.poll(false, false, t0, open_delay, close_delay), None);
        assert!(latch.open);
        assert_eq!(
            latch.poll(
                true,
                false,
                t0 + Duration::from_millis(50),
                open_delay,
                close_delay
            ),
            None
        );
        // a return clears the leave timer, so the next leave starts again
        assert_eq!(
            latch.poll(
                false,
                false,
                t0 + Duration::from_millis(60),
                open_delay,
                close_delay
            ),
            None
        );
        assert_eq!(
            latch.poll(
                false,
                false,
                t0 + Duration::from_millis(160),
                open_delay,
                close_delay
            ),
            Some(false)
        );
        assert!(!latch.open);
    }

    #[test]
    fn opening_from_rest_grows_the_swapchain_and_a_newer_glide_cancels_the_old_one() {
        let mut track = SpringTrack::rest(0.0, EXPAND_SPRING_MS);
        let started = track.retarget(1.0, EXPAND_SPRING_MS, 1_000, true);
        let Retarget::Glide { generation, grow } = started else {
            panic!("expected a glide")
        };
        assert!(grow);
        assert!((track.value - 0.001).abs() < f32::EPSILON);
        assert_eq!(track.advance(1_000, generation.wrapping_sub(1)), None);
        assert!(track.advance(1_000, generation).is_some());

        let mut snapped = SpringTrack::rest(0.0, EXPAND_SPRING_MS);
        assert!(matches!(
            snapped.retarget(1.0, EXPAND_SPRING_MS, 0, false),
            Retarget::Snap
        ));
        assert!((snapped.value - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn morph_steps_off_an_endpoint_so_the_first_frame_is_not_still_at_rest() {
        let mut from_strip = SpringTrack::rest(1.0, MORPH_SPRING_MS);
        let Morph::Glide { grow_bounds, .. } = from_strip.retarget_morph(0.0, 5_000, true) else {
            panic!("expected a glide")
        };
        assert!(grow_bounds);
        assert!((from_strip.value - 0.998).abs() < f32::EPSILON);

        let mut from_pill = SpringTrack::rest(0.0, MORPH_SPRING_MS);
        let Morph::Glide { .. } = from_pill.retarget_morph(1.0, 5_000, true) else {
            panic!("expected a glide")
        };
        assert!((from_pill.value - 0.002).abs() < f32::EPSILON);
    }
}
