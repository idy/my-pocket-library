//! The listening screen: an album, a book's audio or a video set's sound,
//! played in order with the listening lock. A book's tracks play page by
//! page, then its plain tracks.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::lock::Lock;
use super::session::Session;
use super::text::Face;
use super::widgets::{self, Menu, MenuAction};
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
        };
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

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        if self.lock.dark() {
            return;
        }
        let item = self.queue[self.current].clone();
        if self.lock.locked {
            self.lock.draw(ctx, c, &self.entry.title, &item.title);
            return;
        }
        let root = ctx.root().unwrap_or_default();
        let tint = widgets::tint(&self.entry.id);
        c.fill(24.0, 24.0, 200.0, 200.0, 18.0, alpha(tint, 0.35));
        let renderer = &ctx.renderer;
        match ctx.covers.get(&self.entry, &root, renderer) {
            Some(tex) => {
                let tex = *tex;
                c.texture_fit(&tex, 28.0, 28.0, 192.0, 192.0, cv::WHITE);
            }
            None => widgets::kind_icon(c, self.entry.kind, 124.0, 124.0, 110.0, tint),
        }
        let title = ctx.text.fit(Face::Title, &self.entry.title, 22.0, 380.0);
        ctx.text.need(&title);
        c.text(&ctx.text, Face::Title, &title, 240.0, 30.0, 22.0, cv::TEXT);
        let now = ctx.text.fit(Face::Body, &item.title, 17.0, 380.0);
        c.text(&ctx.text, Face::Body, &now, 240.0, 64.0, 17.0, cv::ACCENT_HI);
        let (sec, dur, playing) = self
            .player
            .as_ref()
            .map_or((0.0, None, false), |p| (p.position(), p.duration(), p.playing() && !p.ended()));
        widgets::play_icon(c, 262.0, 122.0, 34.0, playing, cv::TEXT);
        widgets::bar(c, 296.0, 118.0, 320.0, 8.0, dur.map_or(0.0, |d| (sec / d) as f32), cv::ACCENT);
        let times = format!("{} / {}", clock(sec), dur.map_or("--:--".into(), clock));
        c.text(&ctx.text, Face::Body, &times, 296.0, 136.0, 14.0, cv::DIM);
        let mut extras = vec![speed_label(self.rate)];
        if self.repeat {
            extras.push(t("repeat").into());
        }
        if let Some(left) = self.bedtime {
            extras.push(format!("{} {}", t("bedtime"), clock(left)));
        }
        c.text_right(&ctx.text, Face::Body, &extras.join(" · "), 616.0, 145.0, 14.0, cv::DIM);

        let (top, row, rows) = (236.0, 34.0, 6usize);
        let first = self.focus.saturating_sub(rows / 2).min(self.queue.len().saturating_sub(rows));
        for (n, q) in self.queue.iter().enumerate().skip(first).take(rows) {
            let y = top + row * (n - first) as f32;
            if n == self.focus {
                c.fill(16.0, y, 608.0, row - 4.0, 10.0, cv::SURFACE_HI);
                c.outline(16.0, y, 608.0, row - 4.0, 10.0, 2.0, cv::ACCENT);
            }
            let color = if n == self.current { cv::ACCENT_HI } else { cv::TEXT };
            let label = q.title.clone();
            ctx.text.need(&label);
            let label = ctx.text.fit(Face::Body, &label, 16.0, 540.0);
            c.text_mid(&ctx.text, Face::Body, &format!("{}", n + 1), 30.0, y + (row - 4.0) / 2.0, 14.0, cv::FAINT);
            c.text_mid(&ctx.text, Face::Body, &label, 66.0, y + (row - 4.0) / 2.0, 16.0, color);
        }
        if self.menu.is_none() {
            widgets::hints(
                ctx,
                c,
                &[
                    ("A", t(if playing { "pause" } else { "play" })),
                    ("Y", t("listen")),
                    ("X", t("menu")),
                    ("L", t("prev")),
                    ("R", t("next")),
                    ("B", t("back")),
                ],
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
