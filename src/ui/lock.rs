//! The listening lock. While something plays and no button is pressed for
//! the profile's `lock_after` seconds, the screen locks and goes dark, and
//! the power service turns the backlight off without sleeping. Volume keys
//! work without lighting the screen. Any other button, the power key
//! included, lights it for three seconds with "Hold A to unlock"; holding A
//! for two seconds fills a ring and unlocks. Letting go early runs the ring
//! back.

use super::app::Ctx;
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::text::Face;
use shelf::anim::{ease_out_back, ease_out_cubic, lerp};
use shelf::i18n::t;
use shelf::power::{Hold, PowerEvent};

pub const HOLD_SECONDS: f32 = 2.0;
pub const WAKE_SECONDS: f64 = 3.0;

#[derive(Default)]
pub struct Lock {
    pub locked: bool,
    idle: f64,
    wake_until: f64,
    /// The unlock ring, 0–1.
    ring: f32,
    now: f64,
    #[cfg(feature = "gizlet-os")]
    warned: bool,
}

impl Lock {
    pub fn lock_now(&mut self, ctx: &mut Ctx) {
        self.locked = true;
        self.wake_until = 0.0;
        self.ring = 0.0;
        #[cfg(feature = "gizlet-os")]
        if !ctx.power.available() && !self.warned {
            self.warned = true;
            ctx.toast(t("no_power"));
        }
        #[cfg(not(feature = "gizlet-os"))]
        let _ = ctx;
    }

    /// Follows the controls; true while locked, when the screen must not act
    /// on them.
    pub fn update(&mut self, ctx: &mut Ctx, playing: bool) -> bool {
        self.now = ctx.time;
        let dt = ctx.dt;
        if !self.locked {
            if ctx.input.any() || ctx.input.any_down() || !playing {
                self.idle = 0.0;
            } else {
                self.idle += dt as f64;
            }
            if playing && self.idle >= ctx.settings.lock_after as f64 {
                self.lock_now(ctx);
            }
            return false;
        }
        let power = ctx.power_events.contains(&PowerEvent::PowerKey) || ctx.input.pressed(Button::Power);
        if ctx.input.any() || power {
            self.wake_until = ctx.time + WAKE_SECONDS;
        }
        let a = ctx.input.held(Button::A);
        if a > 0.0 && ctx.time < self.wake_until + 0.5 {
            self.ring = (a / HOLD_SECONDS).min(1.0);
            self.wake_until = self.wake_until.max(ctx.time + 1.0);
            if a >= HOLD_SECONDS {
                self.locked = false;
                self.idle = 0.0;
                self.ring = 0.0;
            }
        } else {
            self.ring = (self.ring - dt * 1.5).max(0.0);
        }
        true
    }

    pub fn dark(&self) -> bool {
        self.locked && self.now >= self.wake_until && self.ring == 0.0
    }

    pub fn hold(&self, playing: bool) -> Hold {
        match (self.locked, self.dark(), playing) {
            (true, true, true) => Hold::ScreenOff,
            (true, false, _) => Hold::Lit,
            (false, _, true) => Hold::Awake,
            _ => Hold::None,
        }
    }

    /// The lit lock screen, over whatever plays.
    pub fn draw(&self, ctx: &mut Ctx, c: &Canvas, title: &str, detail: &str) {
        if !self.locked || self.dark() {
            return;
        }
        c.fill(0.0, 0.0, c.w(), c.h(), 0.0, cv::rgb(0x0b0c0f));
        // Lit by a press: everything rises in, and the hint nudges once.
        let lit = (WAKE_SECONDS - (self.wake_until - self.now)) as f32;
        let e = ease_out_cubic(lit / 0.35);
        let dy = (1.0 - e) * 18.0;
        let cx = c.w() / 2.0;
        let cy = c.h() * 0.52;
        let max_w = (c.w() - 60.0).min(680.0);
        ctx.text.need(title);
        ctx.text.need(detail);
        let title = ctx.text.fit(Face::Title, title, 28.0, max_w);
        let detail = ctx.text.fit(Face::Body, detail, 22.0, max_w);
        let breathe = 1.0 + 0.04 * (self.now as f32 * 3.0).sin() * (1.0 - self.ring);
        let pop = 1.0 + 0.08 * self.ring;
        c.ring(cx, cy, 58.0, 68.0, 0.0, 360.0, alpha(cv::WHITE, 0.12 * e));
        if self.ring > 0.0 {
            c.ring_capped(cx, cy, 58.0, 68.0, -90.0, -90.0 + 360.0 * self.ring, cv::SUCCESS);
        }
        let r = 46.0 * breathe * pop * lerp(0.7, 1.0, ease_out_back(lit / 0.4));
        c.circle(cx, cy, r, if self.ring > 0.0 { cv::SUCCESS } else { cv::rgb(0x2f9e6f) });
        c.text_center(&ctx.text, Face::Title, &title, cx, cy - 166.0 + dy, 28.0, alpha(cv::TEXT, e));
        c.text_center(&ctx.text, Face::Body, &detail, cx, cy - 126.0 + dy, 22.0, alpha(cv::SUB, e));
        c.text_center(&ctx.text, Face::Title, "A", cx, cy + 1.0, 46.0 * pop, cv::ON_ACCENT);
        let wiggle = (lit * 18.0).sin() * 6.0 * (1.0 - (lit / 0.6).clamp(0.0, 1.0));
        c.text_center(&ctx.text, Face::Bold, t("unlock_hint"), cx + wiggle, cy + 112.0, 30.0, alpha(cv::TEXT, e));
        c.text_center(&ctx.text, Face::Body, t("locked"), cx, cy + 156.0, 20.0, alpha(cv::FAINT, e));
    }
}
