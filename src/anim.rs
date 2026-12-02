//! Motion: springs that follow a target with a little bounce, and easing
//! curves for timed moves. Kept apart from drawing so they can be tested.

/// A value pulled toward `target` by a damped spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    /// A quick spring with a slight overshoot, for focus and scrolling.
    pub fn new(value: f32) -> Spring {
        Spring { value, velocity: 0.0, target: value, stiffness: 260.0, damping: 24.0 }
    }

    /// A softer, bouncier spring, for things that wobble back into place.
    pub fn wobbly(value: f32) -> Spring {
        Spring { value, velocity: 0.0, target: value, stiffness: 180.0, damping: 11.0 }
    }

    /// A slow, smooth spring with almost no overshoot, for big things such
    /// as a page turning in.
    pub fn soft(value: f32) -> Spring {
        Spring { value, velocity: 0.0, target: value, stiffness: 90.0, damping: 17.0 }
    }

    pub fn to(&mut self, target: f32) {
        self.target = target;
    }

    /// Jumps to `value` with no motion.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    /// Advances `dt` seconds, in small steps so long frames stay stable.
    pub fn step(&mut self, dt: f32) -> f32 {
        let mut left = dt.clamp(0.0, 0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let force = self.stiffness * (self.target - self.value) - self.damping * self.velocity;
            self.velocity += force * h;
            self.value += self.velocity * h;
            left -= h;
        }
        if self.settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        self.value
    }

    pub fn settled(&self) -> bool {
        (self.target - self.value).abs() < 1e-3 && self.velocity.abs() < 1e-2
    }
}

pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - clamp01(t)).powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Overshoots a little past 1 before settling, for things popping in.
pub fn ease_out_back(t: f32) -> f32 {
    let t = clamp01(t);
    let (c1, c3) = (1.4, 2.4);
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_settle_on_their_target() {
        let mut s = Spring::new(0.0);
        s.to(1.0);
        let mut peak: f32 = 0.0;
        for _ in 0..120 {
            peak = peak.max(s.step(1.0 / 60.0));
        }
        assert_eq!(s.value, 1.0);
        assert!(s.settled());
        assert!(peak > 1.0 && peak < 1.08, "a slight overshoot: {peak}");
        let mut w = Spring::wobbly(10.0);
        w.to(0.0);
        let lows: Vec<f32> = (0..90).map(|_| w.step(1.0 / 60.0)).collect();
        assert!(lows.iter().any(|&v| v < -1.0), "a wobble swings past its rest");
        assert!(w.value.abs() < 0.05);
        let mut big = Spring::new(0.0);
        big.to(5.0);
        big.step(1.0);
        assert!(big.value.is_finite() && big.value > 0.0, "a long frame stays stable");
        big.snap(2.0);
        assert_eq!((big.value, big.velocity, big.target), (2.0, 0.0, 2.0));
    }

    #[test]
    fn curves_start_and_end_in_place() {
        for f in [ease_out_cubic, ease_in_out, ease_out_back] {
            assert!(f(0.0).abs() < 1e-6 && (f(1.0) - 1.0).abs() < 1e-6);
            assert_eq!(f(-1.0), f(0.0));
        }
        assert!(ease_out_back(0.75) > 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert_eq!(lerp(2.0, 4.0, 0.25), 2.5);
    }
}
