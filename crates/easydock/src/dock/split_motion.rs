//! Apple HIG split-mode spring tracks and choreographed opacity curves for the
//! Apps Edge Panel and Top-Center Dynamic-Island Pill.
//!
//! Pure arithmetic with zero Win32/UI dependencies so every transition, mid-flight
//! velocity handoff, and opacity curve is directly unit-tested.

use rf_win::dock::spring::Spring;

/// Default critically damped Apple HIG expand spring response (ms).
pub const DEFAULT_EXPAND_MS: f32 = 360.0;
/// Default critically damped Apple HIG collapse spring response (ms).
pub const DEFAULT_COLLAPSE_MS: f32 = 260.0;
/// Idle Clock Pill <-> Compact Top Edge Strip morph spring response (ms).
pub const DEFAULT_MORPH_MS: f32 = 300.0;
/// Settle epsilon for 0..=1 normalized spring tracks.
pub const SETTLE_EPS: f32 = 0.0006;

/// One normalized (`0.0..=1.0`) velocity-preserving analytical spring track.
#[derive(Clone, Copy, Debug)]
pub struct SpringTrack {
    pub value: f32,
    from: f32,
    pub to: f32,
    vel: f32,
    started_ms: u64,
    settle_ms: u32,
    duration_ms: f32,
    bounce: f32,
    pub generation: u32,
}

impl SpringTrack {
    pub fn settled(value: f32) -> Self {
        let v = value.clamp(0.0, 1.0);
        Self {
            value: v,
            from: v,
            to: v,
            vel: 0.0,
            started_ms: 0,
            settle_ms: 0,
            duration_ms: DEFAULT_EXPAND_MS,
            bounce: 0.0,
            generation: 0,
        }
    }

    /// Evaluates `(position, velocity, settled)` at `now_ms` using closed-form Apple spring math.
    pub fn sample(&self, now_ms: u64) -> (f32, f32, bool) {
        let elapsed = now_ms.saturating_sub(self.started_ms);
        if self.settle_ms == 0 || elapsed >= u64::from(self.settle_ms) {
            return (self.to, 0.0, true);
        }
        let spring = Spring::new(self.duration_ms.max(80.0), self.bounce.clamp(0.0, 0.30));
        let (err, vel) = spring.at(self.from - self.to, self.vel, elapsed as f32);
        ((self.to + err).clamp(0.0, 1.0), vel, false)
    }

    /// Snaps immediately to `target`, invalidating any in-flight animation generation.
    pub fn snap(&mut self, target: f32, now_ms: u64) {
        let t = target.clamp(0.0, 1.0);
        self.generation = self.generation.wrapping_add(1);
        self.value = t;
        self.from = t;
        self.to = t;
        self.vel = 0.0;
        self.started_ms = now_ms;
        self.settle_ms = 0;
    }

    /// Retargets the spring from its live on-screen position and velocity (interruptible).
    /// Returns `(generation, needs_animation, started_from_rest_zero)`.
    pub fn retarget(
        &mut self,
        target: f32,
        duration_ms: f32,
        bounce: f32,
        animations_on: bool,
        now_ms: u64,
    ) -> (u32, bool, bool) {
        let to = target.clamp(0.0, 1.0);
        let dur = duration_ms.clamp(80.0, 800.0);
        let b = bounce.clamp(0.0, 0.30);
        self.generation = self.generation.wrapping_add(1);
        let (cur_x, cur_v, _) = self.sample(now_ms);
        if !animations_on || ((cur_x - to).abs() < 0.002 && cur_v.abs() < 0.0005) {
            self.value = to;
            self.from = to;
            self.to = to;
            self.vel = 0.0;
            self.duration_ms = dur;
            self.bounce = b;
            self.started_ms = now_ms;
            self.settle_ms = 0;
            return (self.generation, false, false);
        }
        let started_from_zero = to > cur_x && cur_x <= 0.0;
        let spring = Spring::new(dur, b);
        self.from = cur_x;
        self.to = to;
        self.vel = cur_v;
        self.duration_ms = dur;
        self.bounce = b;
        self.started_ms = now_ms;
        self.settle_ms = spring.settle_ms(cur_x - to, cur_v, SETTLE_EPS).ceil().min(2200.0) as u32;
        if started_from_zero {
            self.value = 0.001;
        }
        (self.generation, true, started_from_zero)
    }

    /// Advances the spring for `expected_gen`. Returns `None` if superseded, or `Some(settled)`.
    pub fn tick(&mut self, expected_gen: u32, now_ms: u64) -> Option<bool> {
        if self.generation != expected_gen {
            return None;
        }
        let (x, _, settled) = self.sample(now_ms);
        self.value = if settled { self.to } else { x };
        Some(settled)
    }
}

/// Cubic Hermite smoothstep clamped to `0.0..=1.0`.
pub fn smoothstep(x: f32) -> f32 {
    let u = x.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Choreographed Apple HIG opacity for Edge Panel app icons:
/// decor glides first on expand (`0.20..0.84`), icons clear out early on collapse (`0.36..0.94`).
pub fn panel_content_opacity(ea: f32, opening: bool) -> f32 {
    let u = if opening {
        (ea - 0.20) / 0.64
    } else {
        (ea - 0.36) / 0.58
    };
    smoothstep(u)
}

/// Soft crossfade for the vertical Edge Handle grip indicator during the final tail of collapse.
pub fn handle_grip_opacity(ea: f32) -> f32 {
    smoothstep((0.24 - ea) / 0.24)
}

/// Subtle horizontal glide offset (logical px) for Edge Panel icons entering/leaving the screen edge.
pub fn panel_glide_offset_px(ea: f32, left_edge: bool) -> f32 {
    let travel = (1.0 - smoothstep(ea)) * 10.0;
    if left_edge { -travel } else { travel }
}

/// Cutoff below which the Top-Center Pill renders its idle Clock/Edge-Strip surface.
pub fn top_pill_idle_cutoff(opening: bool) -> f32 {
    if opening { 0.16 } else { 0.24 }
}

/// Choreographed Apple HIG opacity for Top-Center Pill expanded Search + Tools content.
pub fn top_pill_content_opacity(anim: f32, opening: bool) -> f32 {
    let u = if opening {
        (anim - 0.20) / 0.64
    } else {
        (anim - 0.34) / 0.58
    };
    smoothstep(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_preserves_continuity_on_mid_flight_reversal() {
        let mut tr = SpringTrack::settled(0.0);
        let (g1, anim, from_zero) = tr.retarget(1.0, 360.0, 0.0, true, 100);
        assert!(anim && from_zero);
        assert_eq!(tr.tick(g1, 220), Some(false));
        let mid_val = tr.value;
        assert!(mid_val > 0.2 && mid_val < 0.95);

        let (g2, anim2, from_zero2) = tr.retarget(0.0, 260.0, 0.0, true, 220);
        assert!(anim2 && !from_zero2);
        assert_eq!(tr.tick(g1, 230), None, "stale generation must be ignored");
        let (start_x, _, _) = tr.sample(220);
        assert!((start_x - mid_val).abs() < 0.01, "reversal must start from live presentation value");
        assert_eq!(tr.tick(g2, 2500), Some(true));
        assert_eq!(tr.value, 0.0);
    }

    #[test]
    fn choreography_clears_content_earlier_on_collapse_than_expand() {
        assert!(panel_content_opacity(0.5, false) < panel_content_opacity(0.5, true));
        assert!(top_pill_content_opacity(0.5, false) < top_pill_content_opacity(0.5, true));
        assert_eq!(handle_grip_opacity(0.0), 1.0);
        assert_eq!(handle_grip_opacity(0.3), 0.0);
    }
}
