//! The listening screen: an album, a book's audio or a video set's sound,
//! played in order with the listening lock. A book's tracks play page by
//! page, then its plain tracks. The tall cover stands on the left, the
//! queue scrolls on its right, and where it is runs across the screen
//! below; buttons play and pause, so there is no button drawn for it.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::covers::{Look, BOOK_RADIUS};
use super::input::Button;
use super::lock::Lock;
use super::session::Session;
use super::text::Face;
use super::widgets::{self, List, Menu, MenuAction};
use shelf::anim::{ease_out_cubic, Spring};
use shelf::gst::Player;
use shelf::i18n::{clock, duration, lang, t};
use shelf::index::Entry;
use shelf::library::Kind;
use shelf::power::Hold;
use shelf::progress::{Mode, Position};
use shelf::settings::{next_choice, BEDTIME_CHOICES};
use std::path::PathBuf;

pub const SPEEDS: [f64; 3] = [1.0, 0.75, 0.5];
const FADE: f64 = 10.0;

#[derive(Clone)]
pub struct QueueItem {
    pub path: PathBuf,
    pub id: String,
    pub title: String,
    pub page: Option<u32>,
}

/// What an item plays when listened to, in order.
pub fn queue(ctx: &Ctx, entry: &Entry) -> Vec<QueueItem> {
    let item = |file: &str, title: String, page: Option<u32>| -> Option<QueueItem> {
        Some(QueueItem { path: ctx.entry_path(entry, file)?, id: entry.file_id(file)?.to_string(), title, page })
    };
    match entry.kind {
        Kind::Video => entry
            .videos
            .iter()
            .filter_map(|v| item(v, v.rsplit_once('.').map_or(v.as_str(), |(s, _)| s).to_string(), None))
            .collect(),
        _ => entry
            .tracks
            .iter()
            .filter_map(|tr| item(&tr.file, shelf::i18n::track_label(lang(), tr.page, tr.part, &tr.title), tr.page))
            .collect(),
    }
}

pub fn speed_label(rate: f64) -> String {
    format!("{rate}×")
}

/// The cover's place and size, 3:4 as covers are.
const COVER: (f32, f32, f32, f32) = (24.0, 24.0, 222.0, 296.0);
const ROWS: usize = 6;

pub struct Playback {
    entry: Entry,
    session: Session,
    queue: Vec<QueueItem>,
    current: usize,
    focus: usize,
    player: Option<Player>,
    applied_volume: f64,
    lock: Lock,
    menu: Option<Menu>,
    repeat: bool,
    rate: f64,
    bedtime: Option<f64>,
    done: bool,
    rows: List,
    age: f32,
    /// 1 while playing, 0 when paused; the cover sways with it.
    beat: Spring,
    seeded_text: bool,
}

impl Playback {
    pub fn open(ctx: &mut Ctx, entry: &Entry) -> Option<Playback> {
        let queue = queue(ctx, entry);
        if queue.is_empty() {
            ctx.toast(t("no_audio"));
            return None;
        }
        if let Err(e) = shelf::gst::available() {
            ctx.toast(format!("{} ({e})", t("no_player")));
            return None;
        }
        let session = Session::open(ctx, entry, Mode::Listen);
        let pos = session.pos.clone();
        let (current, start) = match pos.track.as_ref().and_then(|id| queue.iter().position(|q| &q.id == id)) {
            Some(i) => (i, pos.sec.unwrap_or(0.0)),
            None => {
                let page = pos.page.unwrap_or(1);
                (queue.iter().position(|q| q.page.is_some_and(|p| p >= page)).unwrap_or(0), 0.0)
            }
        };
        let bedtime = (ctx.settings.bedtime > 0).then_some(ctx.settings.bedtime as f64 * 60.0);
        let mut p = Playback {
            entry: entry.clone(),
            session,
            queue,
            current,
            focus: current,
            player: None,
            applied_volume: -1.0,
            lock: Lock::default(),
            menu: None,
            repeat: false,
            rate: 1.0,
            bedtime,
            done: false,
            rows: List::new(ROWS),
            age: 0.0,
            beat: Spring::new(0.0),
            seeded_text: false,
        };
        p.rows.jump(current, p.queue.len());
        p.play(ctx, current, start);
        Some(p)
    }

    fn play(&mut self, ctx: &mut Ctx, index: usize, start: f64) {
        self.current = index;
        self.focus = index;
        self.player = None;
        self.applied_volume = -1.0;
        let item = &self.queue[index];
        match Player::open(&item.path, false, start, true) {
            Ok(mut p) => {
                p.set_rate(self.rate);
                self.player = Some(p);
            }
            Err(e) => ctx.toast(format!("{}: {e}", t("cannot_open"))),
        }
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing() && !p.ended())
    }

    fn next(&mut self, ctx: &mut Ctx, step: i32) {
        let n = self.queue.len() as i32;
        let target = self.current as i32 + step;
        if (0..n).contains(&target) {
            self.play(ctx, target as usize, 0.0);
        }
    }

    fn open_menu(&mut self) {
        self.menu = Some(Menu::new(vec![
            ("speed", speed_label(self.rate)),
            ("repeat", t(if self.repeat { "on" } else { "off" }).into()),
            ("bedtime", self.bedtime_label()),
        ]));
    }

    fn bedtime_label(&self) -> String {
        match self.bedtime {
            Some(s) => duration(lang(), s),
            None => t("off").into(),
        }
    }

    fn change(&mut self, ctx: &mut Ctx, key: &str, step: i32) {
        match key {
            "speed" => {
                let i = SPEEDS.iter().position(|&s| s == self.rate).unwrap_or(0) as i32;
                self.rate = SPEEDS[(i + step).rem_euclid(SPEEDS.len() as i32) as usize];
                if let Some(p) = &mut self.player {
                    p.set_rate(self.rate);
                }
            }
            "repeat" => self.repeat = !self.repeat,
            "bedtime" => {
                let minutes = self.bedtime.map(|s| (s / 60.0).ceil() as u32).unwrap_or(0);
                let snapped = BEDTIME_CHOICES.iter().copied().rfind(|&c| c <= minutes).unwrap_or(0);
                let next = next_choice(&BEDTIME_CHOICES, snapped, step);
                self.bedtime = (next > 0).then(|| next as f64 * 60.0);
                ctx.settings.bedtime = next;
                ctx.save_settings();
            }
            _ => {}
        }
        let labels = [
            ("speed", speed_label(self.rate)),
            ("repeat", t(if self.repeat { "on" } else { "off" }).into()),
            ("bedtime", self.bedtime_label()),
        ];
        if let Some(menu) = &mut self.menu {
            for (k, v) in labels {
                menu.set(k, v);
            }
        }
    }

    fn follow_player(&mut self, ctx: &mut Ctx) {
        let Some(p) = &mut self.player else { return };
        p.update();
        let mut volume = ctx.player_volume;
        if let Some(left) = self.bedtime.filter(|_| p.playing()) {
            volume *= (left / FADE).clamp(0.0, 1.0);
        }
        if (volume - self.applied_volume).abs() > 1e-3 {
            p.set_volume(volume);
            self.applied_volume = volume;
        }
        if let Some(e) = p.error().map(str::to_string) {
            ctx.toast(format!("{}: {e}", t("cannot_open")));
            self.player = None;
            return;
        }
        if p.ended() {
            if self.repeat {
                p.seek(0.0);
            } else if self.current + 1 < self.queue.len() {
                self.next(ctx, 1);
            } else if !self.done {
                self.done = true;
                p.set_playing(false);
                self.session.finish(ctx);
            }
        }
    }
}

impl Screen for Playback {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        self.follow_player(ctx);
        let playing = self.playing();
        if let Some(left) = self.bedtime.as_mut().filter(|_| playing) {
            *left -= ctx.dt as f64;
            if *left <= 0.0 {
                self.bedtime = None;
                if let Some(p) = &mut self.player {
                    p.set_playing(false);
                }
                self.session.write(ctx);
                ctx.toast(t("goodnight"));
                ctx.power.sleep_now();
            }
        }
        let locked = self.lock.update(ctx, playing);
        if !locked {
            if let Some(menu) = &mut self.menu {
                match menu.update(ctx) {
                    MenuAction::Close => self.menu = None,
                    MenuAction::Change(key, step) => self.change(ctx, key, step),
                    MenuAction::None => {}
                }
            } else {
                if ctx.input.pressed(Button::B) {
                    return Nav::Pop;
                }
                if ctx.input.pressed(Button::Up) && self.focus > 0 {
                    self.focus -= 1;
                }
                if ctx.input.pressed(Button::Down) && self.focus + 1 < self.queue.len() {
                    self.focus += 1;
                }
                if ctx.input.pressed(Button::A) {
                    if self.focus == self.current && self.player.is_some() {
                        let p = self.player.as_mut().unwrap();
                        let play = !p.playing() || p.ended();
                        p.set_playing(play);
                        self.done = false;
                    } else {
                        self.play(ctx, self.focus, 0.0);
                    }
                }
                let seek = if ctx.input.pressed(Button::Left) {
                    -10.0
                } else if ctx.input.pressed(Button::Right) {
                    10.0
                } else {
                    0.0
                };
                if seek != 0.0 {
                    if let Some(p) = &mut self.player {
                        let at = p.position() + seek;
                        p.seek(at);
                    }
                }
                if ctx.input.pressed(Button::L) {
                    self.next(ctx, -1);
                }
                if ctx.input.pressed(Button::R) {
                    self.next(ctx, 1);
                }
                if ctx.input.pressed(Button::X) {
                    self.open_menu();
                }
                if ctx.input.pressed(Button::Y) {
                    self.lock.lock_now(ctx);
                }
            }
        }
        if let Some(item) = self.queue.get(self.current) {
            let (sec, dur) = self.player.as_ref().map_or((0.0, None), |p| (p.position(), p.duration()));
            self.session.pos = Position { page: item.page, track: Some(item.id.clone()), sec: Some(sec) };
            self.session.total = dur;
            let frac = dur.map_or(0.0, |d| (sec / d).clamp(0.0, 1.0));
            if !self.done {
                self.session.pct = (self.current as f64 + frac) / self.queue.len() as f64;
            }
        }
        self.session.tick(ctx, playing);
        Nav::Stay
    }

    fn prepare(&mut self, ctx: &mut Ctx, _c: &Canvas) {
        if self.seeded_text {
            return;
        }
        self.seeded_text = true;
        ctx.text.queue(Face::Title, &self.entry.title);
        for q in &self.queue {
            ctx.text.queue(Face::Body, &q.title);
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        if self.lock.dark() {
            return;
        }
        let item = self.queue[self.current].clone();
        if self.lock.locked {
            self.lock.draw(ctx, c, &self.entry.title, &item.title);
            return;
        }
        let (sec, dur, playing) = self
            .player
            .as_ref()
            .map_or((0.0, None, false), |p| (p.position(), p.duration(), p.playing() && !p.ended()));
        self.age += ctx.dt;
        self.beat.to(if playing { 1.0 } else { 0.0 });
        self.beat.step(ctx.dt);
        let time = ctx.time as f32;

        let (frame_x, frame_w) = c.column(960.0, 24.0);
        let cover_x = frame_x;
        let cover_y = 24.0;
        let list_x = cover_x + COVER.2 + 10.0;

        // The cover stands still on the left; while paused a pause mark
        // lies over it.
        let root = ctx.root();
        let tint = widgets::tint(&self.entry.id);
        // The book in its own shape, at the top of its place.
        let look = ctx.covers.fitted(&self.entry, COVER.2, COVER.3, &root, &ctx.renderer);
        let (cx, cy, cw, ch, r) = match look {
            Look::Picture(tex) => {
                let (w, h) = ctx.covers.size(&tex);
                (cover_x + (COVER.2 - w) / 2.0, cover_y, w, h, BOOK_RADIUS)
            }
            _ => (cover_x, cover_y, COVER.2, COVER.3, 18.0),
        };
        let (mx, my) = (cx + cw / 2.0, cy + ch / 2.0);
        let a = ease_out_cubic(self.age / 0.3);
        widgets::shadow(ctx, c, cx, cy, cw, ch, r, 12.0, 0.8 * a);
        match look {
            Look::Picture(tex) => c.texture(&tex, cx, cy, cw, ch, alpha(cv::WHITE, a)),
            look => {
                c.fill(cx, cy, cw, ch, r, alpha(cv::mix(tint, cv::BG_BASE, 0.5), a));
                if matches!(look, Look::Plain) {
                    widgets::kind_icon(c, self.entry.kind, mx, my, 110.0, alpha(cv::WHITE, a));
                }
            }
        }
        let paused = (1.0 - self.beat.value).clamp(0.0, 1.0);
        if paused > 0.01 && self.player.is_some() {
            c.fill(cx, cy, cw, ch, r, alpha(cv::BLACK, 0.3 * paused));
            c.circle(mx, my, 38.0, alpha(cv::BLACK, 0.55 * paused));
            widgets::play_icon(c, mx, my, 30.0, true, alpha(cv::WHITE, paused));
        }

        // Where it is: a smooth antialiased SDF ring right of the cover, the time played inside.
        let frac = dur.map_or(0.0, |d| (sec / d).clamp(0.0, 1.0) as f32);
        let (rx, ry, outer, inner) = (list_x + 64.0, 76.0, 54.0, 45.0);
        c.ring(rx, ry, inner, outer, 0.0, 360.0, alpha(cv::WHITE, 0.12));
        let arc = alpha(cv::ACCENT, if playing { 1.0 } else { 0.5 });
        if frac > 0.0 {
            let end = -90.0 + 360.0 * frac;
            c.ring_capped(rx, ry, inner, outer, -90.0, end, arc);
        }
        c.text_center(&ctx.text, Face::Bold, &clock(sec), rx, ry - 6.0, 24.0, cv::TEXT);
        let total = dur.map_or("--:--".into(), clock);
        c.text_center(&ctx.text, Face::Body, &format!("/ {total}"), rx, ry + 20.0, 16.0, cv::SUB);

        let right_edge = frame_x + frame_w;
        let x = rx + outer + 16.0;
        let info_w = (right_edge - x).max(80.0);
        let title = ctx.text.fit(Face::Title, &self.entry.title, 24.0, info_w);
        c.text_mid(&ctx.text, Face::Title, &title, x, 46.0, 24.0, cv::TEXT);
        let now = ctx.text.fit(Face::Body, &item.title, 20.0, info_w);
        c.text_mid(&ctx.text, Face::Body, &now, x, 78.0, 20.0, cv::ACCENT_HI);
        let mut extras = vec![format!("{} / {}", self.current + 1, self.queue.len()), speed_label(self.rate)];
        if self.repeat {
            extras.push(t("repeat").into());
        }
        if let Some(left) = self.bedtime {
            extras.push(format!("{} {}", t("bedtime"), clock(left)));
        }
        let extras = ctx.text.fit(Face::Body, &extras.join(" · "), 17.0, info_w);
        c.text_mid(&ctx.text, Face::Body, &extras, x, 106.0, 17.0, cv::SUB);

        // The queue, below the ring (batched shapes then text).
        let n = self.queue.len();
        let (top, row) = (150.0, 44.0);
        let vis_rows = (((c.h() - top - 58.0) / row).floor() as usize).max(4);
        self.rows.set_rows(vis_rows);
        self.rows.focus = self.focus;
        self.rows.step(ctx.dt, n);
        let has_scroll = n > vis_rows;
        let lw = (right_edge - list_x - if has_scroll { 12.0 } else { 0.0 }).max(180.0);
        let clip_h = vis_rows as f32 * row + 6.0;
        c.clip(list_x - 6.0, top - 4.0, lw + 12.0, clip_h);
        let hy = self.rows.bar_y(top, row);
        // Pass 1: highlight fill + animated equalizer bars.
        c.fill(list_x, hy, lw, row - 6.0, 14.0, alpha(cv::SURFACE_HI, 0.92));
        let vis = self.rows.visible(n);
        for k in vis.clone() {
            if k == self.current && playing {
                let ry = self.rows.y(k, top, row) + (row - 6.0) / 2.0;
                for b in 0..3 {
                    let hgt = 6.0 + 10.0 * ((time * 7.0 + b as f32 * 1.9).sin() * 0.5 + 0.5);
                    c.fill(list_x + 14.0 + b as f32 * 7.0, ry + 8.0 - hgt, 4.0, hgt, 2.0, cv::ACCENT_HI);
                }
            }
        }
        // Pass 2: SDF focus ring.
        widgets::focus_ring(ctx, c, list_x, hy, lw, row - 6.0, 14.0, 1.0);
        // Pass 3: all queue track numbers and titles in one font batch.
        for k in vis {
            let q = &self.queue[k];
            let ry = self.rows.y(k, top, row) + (row - 6.0) / 2.0;
            let current = k == self.current;
            if !(current && playing) {
                c.text_center(&ctx.text, Face::Body, &format!("{}", k + 1), list_x + 24.0, ry, 18.0, cv::FAINT);
            }
            let label = ctx.text.fit(Face::Body, &q.title, 21.0, lw - 64.0);
            let color = if current { cv::ACCENT_HI } else { cv::TEXT };
            c.text_mid(&ctx.text, Face::Body, &label, list_x + 50.0, ry, 21.0, color);
        }
        c.unclip();
        if has_scroll {
            widgets::scrollbar(c, list_x + lw + 6.0, top, clip_h - 8.0, self.rows.scroll_pos(), vis_rows, n, 1.0);
        }

        if self.menu.is_none() {
            let a = if self.focus != self.current { t("play") } else { t(if playing { "pause" } else { "play" }) };
            widgets::hints(
                ctx,
                c,
                &[("A", a), ("L R", t("prev_next")), ("Y", t("screen_off")), ("X", t("menu")), ("B", t("back"))],
            );
        }
        if let Some(menu) = &self.menu {
            menu.draw(ctx, c);
        }
    }

    fn close(&mut self, ctx: &mut Ctx) {
        self.session.close(ctx);
        self.player = None;
    }

    fn hold(&self) -> Hold {
        self.lock.hold(self.playing())
    }

    fn dark(&self) -> bool {
        self.lock.dark()
    }
}
