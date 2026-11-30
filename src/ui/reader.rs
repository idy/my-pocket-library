//! Reading a book: its pages, whole or fitted to the width and scrolled,
//! with the audio that belongs to each page. A picture book (one track a
//! page) reads itself aloud and turns its pages; a textbook plays a page's
//! tracks when A is pressed.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::gfx::{self, Job, Loader};
use super::input::Button;
use super::playback::{self, speed_label, SPEEDS};
use super::session::Session;
use super::text::Face;
use super::widgets::{self, Menu, MenuAction};
use raylib_sys::Texture2D;
use shelf::gst::Player;
use shelf::i18n::{clock, t};
use shelf::index::Entry;
use shelf::pdf::{self, Fit, Reply};
use shelf::power::Hold;
use shelf::progress::{Mode, Position};
use std::collections::{HashMap, HashSet};

const TAG_CURRENT: u64 = 1;
const TAG_NEAR: u64 = 2;
const OVERLAY: f64 = 3.0;
const SCROLL_STEP: f32 = 140.0;

fn fit_index(fit: Fit) -> u8 {
    match fit {
        Fit::Page => 0,
        Fit::Width => 1,
    }
}

pub struct Reader {
    entry: Entry,
    session: Session,
    pages: u32,
    page: u32,
    fit: Fit,
    scroll: f32,
    textures: HashMap<(u32, u8), Texture2D>,
    asked: HashSet<(u32, u8)>,
    loader: Option<Loader>,
    player: Option<Player>,
    /// The track playing, as an index into the entry's tracks.
    track: Option<usize>,
    applied_volume: f64,
    auto_turn: bool,
    repeat: bool,
    rate: f64,
    menu: Option<Menu>,
    overlay_until: f64,
    failed: Option<String>,
    scale: f32,
}

impl Reader {
    pub fn open(ctx: &mut Ctx, entry: &Entry) -> Option<Reader> {
        if entry.pdf.is_some() {
            if let Some(e) = &ctx.renderer.error {
                ctx.toast(format!("{} ({e})", t("no_pdf")));
                return None;
            }
        }
        let session = Session::open(ctx, entry, Mode::Read);
        let page = session.pos.page.unwrap_or(1).max(1);
        let mut r = Reader {
            entry: entry.clone(),
            session,
            pages: entry.pages.len() as u32,
            page,
            fit: Fit::Page,
            scroll: 0.0,
            textures: HashMap::new(),
            asked: HashSet::new(),
            loader: (!entry.pages.is_empty()).then(Loader::start),
            player: None,
            track: None,
            applied_volume: -1.0,
            auto_turn: entry.auto_turn,
            repeat: false,
            rate: 1.0,
            menu: None,
            overlay_until: ctx.time + OVERLAY,
            failed: None,
            scale: Canvas::now().scale(),
        };
        if let Some(path) = r.pdf_path(ctx) {
            ctx.renderer.request(pdf::Request {
                path,
                page: 0,
                width: 0,
                height: 0,
                fit: Fit::Page,
                tag: TAG_CURRENT + 100,
            });
        }
        if r.pages > 0 {
            r.page = r.page.min(r.pages);
        }
        if r.auto_turn {
            r.play_page(ctx);
        }
        Some(r)
    }

    fn pdf_path(&self, ctx: &Ctx) -> Option<std::path::PathBuf> {
        ctx.entry_path(&self.entry, self.entry.pdf.as_ref()?)
    }

    fn box_size(&self, fit: Fit) -> (u32, u32) {
        let s = self.scale.max(1.0);
        match fit {
            Fit::Page => ((cv::W * s) as u32, (cv::H * s) as u32),
            Fit::Width => ((cv::W * s) as u32, 8192),
        }
    }

    fn ask(&mut self, ctx: &Ctx, page: u32, tag: u64) {
        if page == 0 || (self.pages > 0 && page > self.pages) {
            return;
        }
        let key = (page, fit_index(self.fit));
        if self.textures.contains_key(&key) || self.asked.contains(&key) {
            return;
        }
        let (width, height) = self.box_size(self.fit);
        if let Some(path) = self.pdf_path(ctx) {
            self.asked.insert(key);
            ctx.renderer.request(pdf::Request { path, page, width, height, fit: self.fit, tag });
        } else if let (Some(loader), Some(file)) = (&self.loader, self.entry.pages.get(page as usize - 1)) {
            if let Some(path) = ctx.entry_path(&self.entry, file) {
                self.asked.insert(key);
                let max = match self.fit {
                    Fit::Page => (width, height),
                    Fit::Width => (width, 1 << 14),
                };
                loader.send(Job::File { key: format!("{page}:{}", key.1), path, max, save: None });
            }
        }
    }

    /// Takes finished pages and keeps only the ones near the current page.
    fn collect(&mut self, ctx: &mut Ctx) {
        let path = self.pdf_path(ctx);
        let mut replies = std::mem::take(&mut ctx.replies);
        replies.retain(|reply| match reply {
            Reply::Pages { path: p, count } if Some(p) == path.as_ref() => {
                self.pages = *count;
                self.page = self.page.clamp(1, (*count).max(1));
                false
            }
            Reply::Page { request, image } if Some(&request.path) == path.as_ref() && request.tag < 1000 => {
                let key = (request.page, fit_index(request.fit));
                self.asked.remove(&key);
                let tex = gfx::texture_from_rgba(image.width, image.height, &image.rgba);
                if let Some(old) = self.textures.insert(key, tex) {
                    gfx::unload(old);
                }
                false
            }
            Reply::Failed { request, error } if Some(&request.path) == path.as_ref() && request.tag < 1000 => {
                self.asked.remove(&(request.page, fit_index(request.fit)));
                self.failed = Some(error.clone());
                false
            }
            _ => true,
        });
        ctx.replies = replies;
        if let Some(loader) = &self.loader {
            for done in loader.done() {
                let Some((page, fit)) =
                    done.key.split_once(':').and_then(|(p, f)| Some((p.parse().ok()?, f.parse().ok()?)))
                else {
                    continue;
                };
                self.asked.remove(&(page, fit));
                match done.pixels {
                    Some(px) => {
                        let tex = gfx::texture_from_rgba(px.width, px.height, &px.rgba);
                        if let Some(old) = self.textures.insert((page, fit), tex) {
                            gfx::unload(old);
                        }
                    }
                    None => self.failed = Some(t("cannot_open").into()),
                }
            }
        }
        let (page, fit) = (self.page, fit_index(self.fit));
        let stale: Vec<(u32, u8)> =
            self.textures.keys().filter(|(p, f)| *f != fit || p.abs_diff(page) > 1).copied().collect();
        for key in stale {
            if let Some(tex) = self.textures.remove(&key) {
                gfx::unload(tex);
            }
        }
        self.ask(ctx, page, TAG_CURRENT);
        if self.textures.contains_key(&(page, fit)) {
            self.ask(ctx, page + 1, TAG_NEAR);
            if page > 1 {
                self.ask(ctx, page - 1, TAG_NEAR + 2);
            }
        }
    }

    fn page_tracks(&self, page: u32) -> Vec<usize> {
        self.entry.tracks.iter().enumerate().filter(|(_, tr)| tr.page == Some(page)).map(|(i, _)| i).collect()
    }

    fn plain_tracks(&self) -> Vec<usize> {
        self.entry.tracks.iter().enumerate().filter(|(_, tr)| tr.page.is_none()).map(|(i, _)| i).collect()
    }

    fn start(&mut self, ctx: &mut Ctx, index: usize, at: f64) {
        self.player = None;
        self.applied_volume = -1.0;
        self.track = Some(index);
        let tr = &self.entry.tracks[index];
        let Some(path) = ctx.entry_path(&self.entry, &tr.file) else { return };
        match Player::open(&path, false, at, true) {
            Ok(mut p) => {
                p.set_rate(self.rate);
                self.player = Some(p);
            }
            Err(e) => {
                self.track = None;
                ctx.toast(format!("{}: {e}", t("no_player")));
            }
        }
    }

    /// Plays the current page's first track, or stops when it has none.
    fn play_page(&mut self, ctx: &mut Ctx) {
        match self.page_tracks(self.page).first() {
            Some(&i) => self.start(ctx, i, 0.0),
            None => {
                self.player = None;
                self.track = None;
            }
        }
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing() && !p.ended())
    }

    fn toggle(&mut self, ctx: &mut Ctx) {
        let on_page = self.page_tracks(self.page);
        let current_fits = self.track.is_some_and(|i| on_page.contains(&i) || self.entry.tracks[i].page.is_none());
        if let (true, Some(p)) = (current_fits, self.player.as_mut()) {
            let play = !p.playing() || p.ended();
            if p.ended() {
                p.seek(0.0);
            }
            p.set_playing(play);
            return;
        }
        if let Some(&i) = on_page.first() {
            self.start(ctx, i, 0.0);
            return;
        }
        let plain = self.plain_tracks();
        let resume = self.session.pos.track.as_ref().and_then(|id| {
            plain.iter().copied().find(|&i| self.entry.file_id(&self.entry.tracks[i].file) == Some(id.as_str()))
        });
        match resume.or(plain.first().copied()) {
            Some(i) => {
                let at = if resume.is_some() { self.session.pos.sec.unwrap_or(0.0) } else { 0.0 };
                self.start(ctx, i, at);
            }
            None => ctx.toast(t("no_audio")),
        }
    }

    /// The next track after `index` that belongs with it: the same page's
    /// next part, or the next plain track.
    fn following(&self, index: usize) -> Option<usize> {
        let tr = &self.entry.tracks[index];
        let group: Vec<usize> = match tr.page {
            Some(p) => self.page_tracks(p),
            None => self.plain_tracks(),
        };
        group.iter().copied().find(|&i| i > index)
    }

    fn turn(&mut self, ctx: &mut Ctx, step: i32, scroll_end: bool) {
        let last = if self.pages > 0 { self.pages } else { u32::MAX };
        let target = (self.page as i64 + step as i64).clamp(1, last as i64) as u32;
        if target == self.page {
            return;
        }
        self.page = target;
        self.scroll = if scroll_end { f32::MAX } else { 0.0 };
        let page_audio = self.track.is_some_and(|i| self.entry.tracks[i].page.is_some());
        if page_audio {
            self.player = None;
            self.track = None;
        }
        if self.auto_turn {
            self.play_page(ctx);
        }
    }

    fn follow_player(&mut self, ctx: &mut Ctx) {
        let Some(p) = &mut self.player else { return };
        p.update();
        if (ctx.player_volume - self.applied_volume).abs() > 1e-3 {
            p.set_volume(ctx.player_volume);
            self.applied_volume = ctx.player_volume;
        }
        if let Some(e) = p.error().map(str::to_string) {
            ctx.toast(format!("{}: {e}", t("cannot_open")));
            self.player = None;
            self.track = None;
            return;
        }
        if !p.ended() {
            return;
        }
        let Some(index) = self.track else { return };
        if self.repeat {
            p.seek(0.0);
            return;
        }
        p.set_playing(false);
        if let Some(next) = self.following(index) {
            self.start(ctx, next, 0.0);
            return;
        }
        let page_bound = self.entry.tracks[index].page.is_some();
        if page_bound && self.auto_turn && (self.pages == 0 || self.page < self.pages) {
            self.turn(ctx, 1, false);
        }
    }

    fn menu_items(&self) -> Vec<(&'static str, String)> {
        let mut items = vec![("fit", t(if self.fit == Fit::Page { "fit_page" } else { "fit_width" }).into())];
        if !self.entry.tracks.is_empty() {
            items.push(("speed", speed_label(self.rate)));
            items.push(("repeat", t(if self.repeat { "on" } else { "off" }).into()));
            if self.entry.tracks.iter().any(|tr| tr.page.is_some()) {
                items.push(("auto_turn", t(if self.auto_turn { "on" } else { "off" }).into()));
            }
        }
        items
    }

    fn change(&mut self, key: &str, step: i32) {
        match key {
            "fit" => {
                self.fit = if self.fit == Fit::Page { Fit::Width } else { Fit::Page };
                self.scroll = 0.0;
            }
            "speed" => {
                let i = SPEEDS.iter().position(|&s| s == self.rate).unwrap_or(0) as i32;
                self.rate = SPEEDS[(i + step).rem_euclid(SPEEDS.len() as i32) as usize];
                if let Some(p) = &mut self.player {
                    p.set_rate(self.rate);
                }
            }
            "repeat" => self.repeat = !self.repeat,
            "auto_turn" => self.auto_turn = !self.auto_turn,
            _ => {}
        }
        let items = self.menu_items();
        if let Some(menu) = &mut self.menu {
            for (k, v) in items {
                menu.set(k, v);
            }
        }
    }

    /// The current page's texture and its height in logical units.
    fn current(&self) -> Option<(Texture2D, f32)> {
        let tex = *self.textures.get(&(self.page, fit_index(self.fit)))?;
        let h = match self.fit {
            Fit::Page => cv::H,
            Fit::Width => cv::W * tex.height as f32 / tex.width.max(1) as f32,
        };
        Some((tex, h))
    }
}

impl Screen for Reader {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        self.collect(ctx);
        self.follow_player(ctx);
        if ctx.input.any() {
            self.overlay_until = ctx.time + OVERLAY;
        }
        if let Some(menu) = &mut self.menu {
            self.overlay_until = ctx.time + OVERLAY;
            match menu.update(ctx) {
                MenuAction::Close => self.menu = None,
                MenuAction::Change(key, step) => self.change(key, step),
                MenuAction::None => {}
            }
        } else {
            if ctx.input.pressed(Button::B) {
                return Nav::Pop;
            }
            if ctx.input.pressed(Button::Y) {
                self.player = None;
                self.track = None;
                self.session.write(ctx);
                return match playback::Playback::open(ctx, &self.entry) {
                    Some(p) => Nav::Push(Box::new(p)),
                    None => Nav::Stay,
                };
            }
            let max_scroll = self.current().map_or(0.0, |(_, h)| (h - cv::H).max(0.0));
            self.scroll = self.scroll.min(max_scroll);
            if ctx.input.pressed(Button::Right) {
                self.turn(ctx, 1, false);
            }
            if ctx.input.pressed(Button::Left) {
                self.turn(ctx, -1, false);
            }
            if ctx.input.pressed(Button::Down) {
                if self.fit == Fit::Width && self.scroll < max_scroll - 0.5 {
                    self.scroll = (self.scroll + SCROLL_STEP).min(max_scroll);
                } else if ctx.input.held(Button::Down) < 0.2 {
                    self.turn(ctx, 1, false);
                }
            }
            if ctx.input.pressed(Button::Up) {
                if self.fit == Fit::Width && self.scroll > 0.5 {
                    self.scroll = (self.scroll - SCROLL_STEP).max(0.0);
                } else if ctx.input.held(Button::Up) < 0.2 {
                    self.turn(ctx, -1, true);
                }
            }
            if ctx.input.pressed(Button::A) {
                self.toggle(ctx);
            }
            if ctx.input.pressed(Button::L) || ctx.input.pressed(Button::R) {
                let step: i32 = if ctx.input.pressed(Button::R) { 1 } else { -1 };
                let group = match self.track.map(|i| self.entry.tracks[i].page) {
                    Some(None) => self.plain_tracks(),
                    _ => self.page_tracks(self.page),
                };
                let at = self.track.and_then(|i| group.iter().position(|&g| g == i));
                let next = match at {
                    Some(k) => (k as i32 + step).clamp(0, group.len() as i32 - 1) as usize,
                    None => 0,
                };
                if let Some(&target) = group.get(next) {
                    self.start(ctx, target, 0.0);
                }
            }
            if ctx.input.pressed(Button::X) {
                self.menu = Some(Menu::new(self.menu_items()));
            }
        }
        let sec = self.player.as_ref().map(|p| p.position());
        let track_id = self.track.and_then(|i| self.entry.file_id(&self.entry.tracks[i].file)).map(str::to_string);
        self.session.pos = Position { page: Some(self.page), track: track_id, sec };
        if self.pages > 0 {
            self.session.total = Some(self.pages as f64);
            self.session.pct = self.page as f64 / self.pages as f64;
            if self.page == self.pages {
                self.session.finish(ctx);
            }
        }
        let playing = self.playing();
        self.session.tick(ctx, playing);
        Nav::Stay
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        c.fill(0.0, 0.0, cv::W, cv::H, 0.0, cv::rgb(0x2a2d33));
        match self.current() {
            Some((tex, h)) => match self.fit {
                Fit::Page => {
                    c.texture_fit(&tex, 0.0, 0.0, cv::W, cv::H, cv::WHITE);
                }
                Fit::Width => {
                    let max_scroll = (h - cv::H).max(0.0);
                    self.scroll = self.scroll.clamp(0.0, max_scroll);
                    c.clip(0.0, 0.0, cv::W, cv::H);
                    c.texture(&tex, 0.0, -self.scroll, cv::W, h, cv::WHITE);
                    c.unclip();
                    if max_scroll > 0.0 {
                        let frac = cv::H / h;
                        let y = (self.scroll / h) * cv::H;
                        c.fill(cv::W - 6.0, y, 4.0, cv::H * frac, 2.0, alpha(cv::BLACK, 0.45));
                    }
                }
            },
            None => {
                let s = self.failed.clone().unwrap_or_else(|| "…".into());
                ctx.text.need(&s);
                c.text_center(&ctx.text, Face::Body, &s, cv::W / 2.0, cv::H / 2.0, 18.0, cv::DIM);
            }
        }
        let show = ctx.time < self.overlay_until || self.menu.is_some();
        let playing = self.playing();
        if show {
            c.fill(0.0, 0.0, cv::W, 40.0, 0.0, alpha(cv::BLACK, 0.6));
            ctx.text.need(&self.entry.title);
            let title = ctx.text.fit(Face::Bold, &self.entry.title, 17.0, 430.0);
            c.text_mid(&ctx.text, Face::Bold, &title, 16.0, 20.0, 17.0, cv::TEXT);
            let total = if self.pages > 0 { self.pages.to_string() } else { "…".into() };
            c.text_right(&ctx.text, Face::Bold, &format!("{} / {total}", self.page), 624.0, 20.0, 17.0, cv::ACCENT_HI);
            let audio = self.track.map(|i| {
                let tr = &self.entry.tracks[i];
                shelf::i18n::track_label(shelf::i18n::lang(), tr.page, tr.part, &tr.title)
            });
            let mut hints: Vec<(&str, &str)> = Vec::new();
            if !self.entry.tracks.is_empty() {
                hints.push(("A", t(if playing { "pause" } else { "play" })));
                hints.push(("Y", t("listen")));
            }
            hints.push(("X", t("menu")));
            hints.push(("B", t("back")));
            if self.menu.is_none() {
                widgets::hints(ctx, c, &hints);
            }
            if let (Some(title), Some(p)) = (audio, &self.player) {
                ctx.text.need(&title);
                let label = format!("{title}  {}", clock(p.position()));
                let label = ctx.text.fit(Face::Body, &label, 14.0, 250.0);
                c.text_right(&ctx.text, Face::Body, &label, 624.0, widgets::HINT_Y + 14.0, 14.0, cv::ACCENT_HI);
            } else if !self.entry.tracks.is_empty() && self.page_tracks(self.page).is_empty() {
                c.text_right(&ctx.text, Face::Body, t("no_audio"), 624.0, widgets::HINT_Y + 14.0, 14.0, cv::FAINT);
            }
        } else if playing {
            c.circle(cv::W - 22.0, 22.0, 13.0, alpha(cv::BLACK, 0.5));
            widgets::play_icon(c, cv::W - 22.0, 22.0, 12.0, true, cv::ACCENT_HI);
        }
        if let Some(menu) = &self.menu {
            menu.draw(ctx, c);
        }
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        if let Some(r) = ctx.progress.get(&self.entry.id) {
            if let Some(p) = r.pos.page {
                self.page = p.max(1);
                self.scroll = 0.0;
            }
            self.session.pos = r.pos.clone();
        }
        self.session.mode = Mode::Read;
        self.overlay_until = ctx.time + OVERLAY;
    }

    fn close(&mut self, ctx: &mut Ctx) {
        self.session.close(ctx);
        self.player = None;
        for (_, tex) in self.textures.drain() {
            gfx::unload(tex);
        }
    }

    fn hold(&self) -> Hold {
        if self.playing() {
            Hold::Awake
        } else {
            Hold::None
        }
    }
}
