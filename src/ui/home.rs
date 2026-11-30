//! The home screen's three tabs: the shelf, browsed by the library's own
//! folders; recent reading, including items whose files are gone; and the
//! settings.

use super::app::{open_entry, Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::picker::Picker;
use super::text::Face;
use super::widgets;
use shelf::i18n::{duration, lang, t};
use shelf::index::{Entry, Scan};
use shelf::library::Kind;
use shelf::settings::{next_choice, Folder, BEDTIME_CHOICES, LOCK_CHOICES};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Shelf,
    Recent,
    Settings,
}

const TABS: [Tab; 3] = [Tab::Shelf, Tab::Recent, Tab::Settings];
const COLS: usize = 3;
const TILE_W: f32 = 192.0;
const TILE_H: f32 = 176.0;
const GAP: f32 = 12.0;
const GRID_X: f32 = 20.0;
const GRID_Y: f32 = 82.0;

enum Cell {
    Folder { name: String, count: usize },
    Item(Entry),
}

pub struct Home {
    tab: Tab,
    path: Vec<String>,
    focus: Vec<usize>,
    recent_focus: usize,
    settings_focus: usize,
    study: Option<(f64, f64)>,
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

impl Home {
    pub fn new() -> Home {
        Home { tab: Tab::Shelf, path: Vec::new(), focus: vec![0], recent_focus: 0, settings_focus: 0, study: None }
    }

    fn cells(&self, ctx: &Ctx) -> Vec<Cell> {
        let mut folders: Vec<(String, usize)> = Vec::new();
        let mut items: Vec<Entry> = Vec::new();
        for e in ctx.index.present() {
            let parts: Vec<&str> = e.path.split('/').collect();
            if parts.len() <= self.path.len() || parts[..self.path.len()] != self.path[..] {
                continue;
            }
            if parts.len() == self.path.len() + 1 {
                items.push(e.clone());
            } else {
                let name = parts[self.path.len()];
                match folders.iter_mut().find(|(n, _)| n == name) {
                    Some((_, count)) => *count += 1,
                    None => folders.push((name.to_string(), 1)),
                }
            }
        }
        folders.sort_by(|a, b| shelf::natural::compare(&a.0, &b.0));
        items.sort_by(|a, b| shelf::natural::compare(&a.path, &b.path));
        folders
            .into_iter()
            .map(|(name, count)| Cell::Folder { name, count })
            .chain(items.into_iter().map(Cell::Item))
            .collect()
    }

    fn focus(&mut self) -> &mut usize {
        if self.focus.len() <= self.path.len() {
            self.focus.resize(self.path.len() + 1, 0);
        }
        &mut self.focus[self.path.len()]
    }

    fn shelf_input(&mut self, ctx: &mut Ctx) -> Nav {
        let cells = self.cells(ctx);
        let n = cells.len();
        let i = &ctx.input;
        if i.pressed(Button::B) {
            if self.path.pop().is_some() {
                self.focus.truncate(self.path.len() + 1);
                return Nav::Stay;
            }
            return Nav::Quit;
        }
        if n == 0 {
            return Nav::Stay;
        }
        let f = self.focus();
        *f = (*f).min(n - 1);
        if i.pressed(Button::Right) && *f + 1 < n {
            *f += 1;
        }
        if i.pressed(Button::Left) && *f > 0 {
            *f -= 1;
        }
        if i.pressed(Button::Down) && *f + COLS < n {
            *f += COLS;
        } else if i.pressed(Button::Down) && *f / COLS < (n - 1) / COLS {
            *f = n - 1;
        }
        if i.pressed(Button::Up) && *f >= COLS {
            *f -= COLS;
        }
        let f = *f;
        let listen = i.pressed(Button::Y);
        if i.pressed(Button::A) || listen {
            match &cells[f] {
                Cell::Folder { name, .. } if !listen => {
                    self.path.push(name.clone());
                    *self.focus() = 0;
                }
                Cell::Item(e) => {
                    if let Some(screen) = open_entry(ctx, &e.id, listen) {
                        return Nav::Push(screen);
                    }
                }
                _ => {}
            }
        }
        Nav::Stay
    }

    fn recent_input(&mut self, ctx: &mut Ctx) -> Nav {
        let records = ctx.progress.recent();
        let n = records.len();
        let i = &ctx.input;
        if i.pressed(Button::B) {
            return Nav::Quit;
        }
        if n == 0 {
            return Nav::Stay;
        }
        self.recent_focus = self.recent_focus.min(n - 1);
        if i.pressed(Button::Down) && self.recent_focus + 1 < n {
            self.recent_focus += 1;
        }
        if i.pressed(Button::Up) && self.recent_focus > 0 {
            self.recent_focus -= 1;
        }
        let listen = i.pressed(Button::Y);
        if i.pressed(Button::A) || listen {
            let id = records[self.recent_focus].id.clone();
            if let Some(screen) = open_entry(ctx, &id, listen) {
                return Nav::Push(screen);
            }
        }
        Nav::Stay
    }

    fn settings_rows(&self, ctx: &Ctx) -> Vec<(&'static str, String)> {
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
        let study = self.study.map_or(String::new(), |(today, week)| {
            format!("{} {} · {} {}", t("today"), duration(lang(), today), t("this_week"), duration(lang(), week))
        });
        vec![
            ("library_folder", folder),
            ("quick_scan", String::new()),
            ("full_scan", String::new()),
            ("lock_after", format!("{} {}", ctx.settings.lock_after, t("seconds"))),
            ("bedtime", bedtime),
            ("study_time", study),
        ]
    }

    fn settings_input(&mut self, ctx: &mut Ctx) -> Nav {
        let rows = self.settings_rows(ctx);
        let i = &ctx.input;
        if i.pressed(Button::B) {
            return Nav::Quit;
        }
        if i.pressed(Button::Down) && self.settings_focus + 1 < rows.len() - 1 {
            self.settings_focus += 1;
        }
        if i.pressed(Button::Up) && self.settings_focus > 0 {
            self.settings_focus -= 1;
        }
        let step = if i.pressed(Button::Left) {
            -1
        } else if i.pressed(Button::Right) || i.pressed(Button::A) {
            1
        } else {
            0
        };
        let activate = i.pressed(Button::A);
        match rows[self.settings_focus].0 {
            "library_folder" if activate => return Nav::Push(Box::new(Picker::new(ctx))),
            "quick_scan" if activate => {
                ctx.start_scan(Scan::Quick);
                if !ctx.online() {
                    ctx.toast(t("card_missing"));
                }
            }
            "full_scan" if activate => {
                ctx.start_scan(Scan::Full);
                if !ctx.online() {
                    ctx.toast(t("card_missing"));
                }
            }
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

    fn draw_header(&self, ctx: &Ctx, c: &Canvas) {
        c.text_mid(&ctx.text, Face::Title, t("app"), 20.0, 26.0, 22.0, cv::TEXT);
        widgets::glyph(ctx, c, "R", cv::W - 36.0, 26.0);
        let mut x = cv::W - 44.0;
        for tab in TABS.iter().rev() {
            let label = t(match tab {
                Tab::Shelf => "shelf",
                Tab::Recent => "recent",
                Tab::Settings => "settings",
            });
            let w = ctx.text.measure(Face::Bold, label, 16.0) + 28.0;
            x -= w;
            let active = *tab == self.tab;
            if active {
                c.fill(x, 10.0, w, 32.0, 16.0, cv::ACCENT);
            }
            c.text_center(
                &ctx.text,
                Face::Bold,
                label,
                x + w / 2.0,
                26.0,
                16.0,
                if active { cv::ON_ACCENT } else { cv::DIM },
            );
            x -= 6.0;
        }
        widgets::glyph(ctx, c, "L", x - 18.0, 26.0);
    }

    fn message(&self, ctx: &mut Ctx, c: &Canvas, title: &str, hint: &str) {
        ctx.text.need(title);
        ctx.text.need(hint);
        c.text_center(&ctx.text, Face::Bold, title, cv::W / 2.0, 220.0, 20.0, cv::TEXT);
        let hint = ctx.text.fit(Face::Body, hint, 15.0, 580.0);
        c.text_center(&ctx.text, Face::Body, &hint, cv::W / 2.0, 254.0, 15.0, cv::DIM);
    }

    fn draw_shelf(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let crumb = if self.path.is_empty() { t("shelf").to_string() } else { self.path.join(" / ") };
        ctx.text.need(&crumb);
        let crumb = ctx.text.fit_start(Face::Body, &crumb, 15.0, 500.0);
        c.text_mid(&ctx.text, Face::Body, &crumb, 20.0, 64.0, 15.0, cv::DIM);
        if ctx.scan_mode.is_some() {
            c.text_right(&ctx.text, Face::Body, t("scanning"), 620.0, 64.0, 14.0, cv::ACCENT_HI);
        }
        let cells = self.cells(ctx);
        if cells.is_empty() {
            let root = ctx.root();
            if root.is_none() || !ctx.online() {
                self.message(ctx, c, t("offline"), t("offline_hint"));
            } else if ctx.scan_mode.is_some() {
                self.message(ctx, c, t("scanning"), "");
            } else {
                self.message(ctx, c, t("empty"), t("empty_hint"));
            }
            widgets::hints(ctx, c, &[("L", t("recent")), ("R", t("settings")), ("B", t("back"))]);
            return;
        }
        let focus = (*self.focus()).min(cells.len() - 1);
        let row = focus / COLS;
        let top_row = row.saturating_sub(1);
        let root = ctx.root().unwrap_or_default();
        for (k, cell) in cells.iter().enumerate().skip(top_row * COLS).take(COLS * 2) {
            let (col, r) = (k % COLS, k / COLS - top_row);
            let x = GRID_X + col as f32 * (TILE_W + GAP);
            let y = GRID_Y + r as f32 * (TILE_H + GAP);
            let focused = k == focus;
            c.fill(x, y, TILE_W, TILE_H, 16.0, if focused { cv::SURFACE_HI } else { cv::SURFACE });
            let (name, meta, frac): (String, String, Option<f32>) = match cell {
                Cell::Folder { name, count } => {
                    widgets::folder_icon(c, x + TILE_W / 2.0, y + 62.0, 86.0, alpha(cv::WARM, 0.9));
                    (name.clone(), format!("{count} {}", t("items")), None)
                }
                Cell::Item(e) => {
                    let tint = widgets::tint(&e.id);
                    c.fill(x + 8.0, y + 8.0, TILE_W - 16.0, 112.0, 10.0, alpha(tint, 0.3));
                    let renderer = &ctx.renderer;
                    match ctx.covers.get(e, &root, renderer) {
                        Some(tex) => {
                            let tex = *tex;
                            c.texture_fit(&tex, x + 8.0, y + 8.0, TILE_W - 16.0, 112.0, cv::WHITE);
                        }
                        None => widgets::kind_icon(c, e.kind, x + TILE_W / 2.0, y + 64.0, 64.0, tint),
                    }
                    let record = ctx.progress.get(&e.id);
                    let meta = match e.kind {
                        Kind::Book => match e.pdf.is_some() {
                            true => t("book").to_string(),
                            false => format!("{} {}", e.pages.len(), t("pages")),
                        },
                        Kind::Album => format!("{} {}", e.tracks.len(), t("tracks")),
                        Kind::Video => format!("{} {}", e.videos.len(), t("episodes")),
                    };
                    let meta = match record {
                        Some(r) if r.finished => format!("{meta} · {}", t("finished")),
                        _ => meta,
                    };
                    (e.title.clone(), meta, record.map(|r| r.pct as f32))
                }
            };
            ctx.text.need(&name);
            let shown = ctx.text.fit(Face::Bold, &name, 15.0, TILE_W - 20.0);
            c.text_mid(&ctx.text, Face::Bold, &shown, x + 10.0, y + 138.0, 15.0, cv::TEXT);
            let meta_w = c.text_mid(&ctx.text, Face::Body, &meta, x + 10.0, y + 160.0, 13.0, cv::DIM);
            if let Some(f) = frac.filter(|f| *f > 0.0) {
                let bx = x + 18.0 + meta_w;
                widgets::bar(c, bx, y + 157.0, (x + TILE_W - 12.0 - bx).max(20.0), 6.0, f, cv::SUCCESS);
            }
            if focused {
                c.outline(x - 2.0, y - 2.0, TILE_W + 4.0, TILE_H + 4.0, 18.0, 3.0, cv::ACCENT);
            }
        }
        let total_rows = cells.len().div_ceil(COLS);
        if total_rows > 2 {
            let h = 2.0 * TILE_H + GAP;
            let bar_h = h * 2.0 / total_rows as f32;
            let y = GRID_Y + (h - bar_h) * top_row as f32 / (total_rows - 2).max(1) as f32;
            c.fill(cv::W - 8.0, y, 4.0, bar_h, 2.0, alpha(cv::WHITE, 0.25));
        }
        let open = match &cells[focus] {
            Cell::Folder { .. } => t("open"),
            Cell::Item(e) if e.kind == Kind::Video => t("watch"),
            Cell::Item(e) if e.kind == Kind::Album => t("listen"),
            Cell::Item(_) => t("read"),
        };
        let mut hints = vec![("A", open)];
        if matches!(&cells[focus], Cell::Item(e) if e.kind != Kind::Album) {
            hints.push(("Y", t("listen")));
        }
        hints.push(("B", t("back")));
        widgets::hints(ctx, c, &hints);
    }

    fn draw_recent(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let records: Vec<_> = ctx.progress.recent().into_iter().cloned().collect();
        if records.is_empty() {
            self.message(ctx, c, t("never"), "");
            widgets::hints(ctx, c, &[("B", t("back"))]);
            return;
        }
        let online = ctx.online();
        let root = ctx.root().unwrap_or_default();
        let (top, row, rows) = (56.0, 64.0, 6usize);
        let focus = self.recent_focus.min(records.len() - 1);
        let first = focus.saturating_sub(rows / 2).min(records.len().saturating_sub(rows));
        for (k, r) in records.iter().enumerate().skip(first).take(rows) {
            let y = top + row * (k - first) as f32;
            let entry = ctx.index.by_id(&r.id).cloned();
            let gone = entry.as_ref().is_none_or(|e| e.missing);
            let usable = online && !gone;
            let focused = k == focus;
            if focused {
                c.fill(14.0, y, 612.0, row - 6.0, 12.0, cv::SURFACE_HI);
                c.outline(14.0, y, 612.0, row - 6.0, 12.0, 2.0, cv::ACCENT);
            }
            let fade = if usable { 1.0 } else { 0.45 };
            let tint = widgets::tint(&r.id);
            c.fill(24.0, y + 6.0, 64.0, row - 18.0, 8.0, alpha(tint, 0.3 * fade));
            let kind = r.kind.unwrap_or(Kind::Book);
            let renderer = &ctx.renderer;
            match entry.as_ref().filter(|_| usable).and_then(|e| ctx.covers.get(e, &root, renderer)) {
                Some(tex) => {
                    let tex = *tex;
                    c.texture_fit(&tex, 24.0, y + 6.0, 64.0, row - 18.0, cv::WHITE);
                }
                None => widgets::kind_icon(c, kind, 56.0, y + (row - 6.0) / 2.0, 34.0, alpha(tint, fade)),
            }
            let title = if r.title.is_empty() { r.id.clone() } else { r.title.clone() };
            ctx.text.need(&title);
            ctx.text.need(&r.path);
            let title = ctx.text.fit(Face::Bold, &title, 16.0, 360.0);
            c.text_mid(&ctx.text, Face::Bold, &title, 100.0, y + 18.0, 16.0, alpha(cv::TEXT, fade));
            let status = if gone && online {
                t("missing").to_string()
            } else if !online {
                t("card_missing").to_string()
            } else if r.finished {
                format!("{} ×{}", t("finished"), r.finish_count)
            } else {
                format!("{}%", (r.pct * 100.0).round())
            };
            let path = ctx.text.fit_start(Face::Body, &r.path, 13.0, 300.0);
            c.text_mid(&ctx.text, Face::Body, &path, 100.0, y + 40.0, 13.0, alpha(cv::DIM, fade));
            c.text_right(
                &ctx.text,
                Face::Bold,
                &status,
                612.0,
                y + 18.0,
                14.0,
                if usable { cv::ACCENT_HI } else { cv::FAINT },
            );
            c.text_right(
                &ctx.text,
                Face::Body,
                &duration(lang(), r.seconds),
                612.0,
                y + 40.0,
                13.0,
                alpha(cv::DIM, fade),
            );
            widgets::bar(c, 420.0, y + 37.0, 100.0, 6.0, r.pct as f32, alpha(cv::SUCCESS, fade));
        }
        widgets::hints(ctx, c, &[("A", t("continue")), ("Y", t("listen")), ("B", t("back"))]);
    }

    fn draw_settings(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let rows = self.settings_rows(ctx);
        let (top, row) = (60.0, 60.0);
        for (k, (key, value)) in rows.iter().enumerate() {
            let y = top + row * k as f32;
            let focused = k == self.settings_focus;
            let info = *key == "study_time";
            if focused {
                c.fill(14.0, y, 612.0, row - 8.0, 12.0, cv::SURFACE_HI);
                c.outline(14.0, y, 612.0, row - 8.0, 12.0, 2.0, cv::ACCENT);
            } else if !info {
                c.fill(14.0, y, 612.0, row - 8.0, 12.0, alpha(cv::SURFACE, 0.6));
            }
            let cy = y + (row - 8.0) / 2.0;
            c.text_mid(&ctx.text, Face::Body, t(key), 32.0, cy, 17.0, if info { cv::DIM } else { cv::TEXT });
            ctx.text.need(value);
            let shown = ctx.text.fit_start(Face::Bold, value, 15.0, 380.0);
            let shown =
                if focused && matches!(*key, "lock_after" | "bedtime") { format!("< {shown} >") } else { shown };
            c.text_right(&ctx.text, Face::Bold, &shown, 608.0, cy, 15.0, if focused { cv::ACCENT_HI } else { cv::DIM });
        }
        if ctx.scan_mode.is_some() {
            c.text_center(&ctx.text, Face::Body, t("scanning"), cv::W / 2.0, 430.0, 14.0, cv::ACCENT_HI);
        }
        widgets::hints(ctx, c, &[("A", t("choose")), ("B", t("back"))]);
    }
}

impl Default for Home {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for Home {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        let step = if ctx.input.pressed(Button::R) {
            1
        } else if ctx.input.pressed(Button::L) {
            -1
        } else {
            0
        };
        if step != 0 {
            let i = TABS.iter().position(|&tab| tab == self.tab).unwrap() as i32;
            self.tab = TABS[(i + step).rem_euclid(3) as usize];
            if self.tab == Tab::Settings {
                self.resume(ctx);
            }
            return Nav::Stay;
        }
        match self.tab {
            Tab::Shelf => self.shelf_input(ctx),
            Tab::Recent => self.recent_input(ctx),
            Tab::Settings => self.settings_input(ctx),
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        self.draw_header(ctx, c);
        match self.tab {
            Tab::Shelf => self.draw_shelf(ctx, c),
            Tab::Recent => self.draw_recent(ctx, c),
            Tab::Settings => self.draw_settings(ctx, c),
        }
    }

    fn resume(&mut self, ctx: &mut Ctx) {
        let now = shelf::now();
        let (today, week) = local_offsets(now);
        self.study = Some((ctx.progress.seconds_since(now - today), ctx.progress.seconds_since(now - week)));
        let valid = self.cells(ctx).len();
        if valid == 0 && !self.path.is_empty() {
            self.path.clear();
            self.focus = vec![0];
        }
    }
}
