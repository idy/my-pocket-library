//! The settings: the library folder, updating or rebuilding the library,
//! updating the online catalogue, when listening turns the screen off, the
//! bedtime timer and the time spent this day and week.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::picker::Picker;
use super::text::Face;
use super::widgets::{self, List};
use shelf::anim::ease_out_cubic;
use shelf::i18n::{duration, lang, t};
use shelf::index::Scan;
use shelf::settings::{next_choice, Folder, BEDTIME_CHOICES, LOCK_CHOICES};

const TOP: f32 = 76.0;
const ROW: f32 = 58.0;
/// Rows below this are under the hints.
const BOTTOM: f32 = 428.0;
/// The rows that can be chosen; the last one only shows the time spent.
const CHOOSABLE: usize = 6;

pub struct Options {
    list: List,
    age: f32,
    study: (f64, f64),
}

/// Seconds since the local midnight and since Monday's.
fn local_offsets(now: i64) -> (i64, i64) {
    #[cfg(unix)]
    unsafe {
        let t = now as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&t, &mut tm).is_null() {
            let today = (tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec) as i64;
            let weekday = ((tm.tm_wday + 6) % 7) as i64;
            return (today, today + weekday * 86400);
        }
    }
    let today = now.rem_euclid(86400);
    (today, today + ((now / 86400 + 3).rem_euclid(7)) * 86400)
}

fn study(ctx: &Ctx) -> (f64, f64) {
    let now = shelf::now();
    let (today, week) = local_offsets(now);
    (ctx.progress.seconds_since(now - today), ctx.progress.seconds_since(now - week))
}

impl Options {
    pub fn new(ctx: &Ctx) -> Options {
        Options { list: List::new(6), age: 0.0, study: study(ctx) }
    }

    fn rows(&self, ctx: &Ctx) -> Vec<(&'static str, String)> {
        let folder = match &ctx.settings.folder {
            Folder::Tf2 => match &ctx.tf2 {
                Some(_) => t("tf2_card").to_string(),
                None => format!("{} · {}", t("tf2_card"), t("card_missing")),
            },
            Folder::Path(p) => p.display().to_string(),
        };
        let bedtime = if ctx.settings.bedtime == 0 {
            t("off").to_string()
        } else {
            format!("{} {}", ctx.settings.bedtime, t("minutes"))
        };
        let (today, week) = self.study;
        let study = format!("{} {} · {} {}", t("today"), duration(lang(), today), t("this_week"), duration(lang(), week));
        vec![
            ("library_folder", folder),
            ("quick_scan", String::new()),
            ("full_scan", String::new()),
            ("update_catalog", if ctx.dl.syncing() { t("syncing").to_string() } else { String::new() }),
            ("lock_after", format!("{} {}", ctx.settings.lock_after, t("seconds"))),
            ("bedtime", bedtime),
            ("study_time", study),
        ]
    }
}

impl Screen for Options {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        self.age += ctx.dt;
        if ctx.input.pressed(Button::B) {
            return Nav::Pop;
        }
        self.list.keys(ctx, CHOOSABLE);
        self.list.step(ctx.dt, CHOOSABLE);
        let i = &ctx.input;
        let step = if i.pressed(Button::Left) {
            -1
        } else if i.pressed(Button::Right) || i.pressed(Button::A) {
            1
        } else {
            0
        };
        let activate = i.pressed(Button::A);
        match self.rows(ctx)[self.list.focus].0 {
            "library_folder" if activate => return Nav::Push(Box::new(Picker::new(ctx))),
            "quick_scan" | "full_scan" if activate => {
                let full = self.list.focus == 2;
                ctx.start_scan(if full { Scan::Full } else { Scan::Quick });
                if !ctx.online() {
                    ctx.toast(t("card_missing"));
                }
            }
            "update_catalog" if activate => ctx.sync_catalog(),
            "lock_after" if step != 0 => {
                ctx.settings.lock_after = next_choice(&LOCK_CHOICES, ctx.settings.lock_after, step);
                ctx.save_settings();
            }
            "bedtime" if step != 0 => {
                ctx.settings.bedtime = next_choice(&BEDTIME_CHOICES, ctx.settings.bedtime, step);
                ctx.save_settings();
            }
            _ => {}
        }
        Nav::Stay
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let scanning = if ctx.scan_mode.is_some() { t("scanning") } else { "" };
        widgets::title(ctx, c, t("settings"), scanning);
        let rows = self.rows(ctx);
        let (x, w, h) = (16.0, cv::W - 32.0, ROW - 6.0);
        let hy = self.list.bar_y(TOP, ROW);
        c.fill(x, hy, w, h, 16.0, alpha(cv::SURFACE_HI, 0.92));
        widgets::focus_ring(ctx, c, x, hy, w, h, 16.0, 1.0);
        for k in self.list.visible(rows.len()) {
            let (key, value) = &rows[k];
            let shown = ease_out_cubic((self.age - 0.04 * k as f32) / 0.35);
            let y = self.list.y(k, TOP, ROW);
            if y < TOP - 1.0 || y + h > BOTTOM {
                continue;
            }
            let dx = (1.0 - shown) * 40.0;
            let cy = y + h / 2.0;
            let focused = k == self.list.focus;
            let info = k >= CHOOSABLE;
            if !focused && !info {
                c.fill(x + dx, y, w, h, 16.0, alpha(cv::SURFACE, 0.55 * shown));
            }
            let label = if info { cv::SUB } else { cv::TEXT };
            let lw = c.text_mid(&ctx.text, Face::Body, t(key), x + 22.0 + dx, cy, 22.0, alpha(label, shown));
            ctx.text.need(value);
            let changes = matches!(*key, "lock_after" | "bedtime");
            let right = x + w - 22.0 + dx - if focused && changes { 22.0 } else { 0.0 };
            let room = right - (x + 22.0 + lw + 24.0);
            let size = if info { 20.0 } else { 22.0 };
            let shown_value = ctx.text.fit_start(Face::Bold, value, size, room);
            let color = if focused { cv::ACCENT_HI } else { cv::SUB };
            let left = c.text_right(&ctx.text, Face::Bold, &shown_value, right, cy, size, alpha(color, shown));
            if focused && changes {
                widgets::arrows(c, left - 22.0, x + w - 22.0, cy, cv::ACCENT_HI);
            }
        }
        widgets::hints(ctx, c, &[("A", t("choose")), ("B", t("back"))]);
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        self.study = study(ctx);
    }
}
