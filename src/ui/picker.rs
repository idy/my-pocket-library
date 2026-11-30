//! Choosing the library folder: the TF2 card, home, /media and /mnt, then
//! their folders. A opens a folder, X uses the one shown, B goes up.

use super::app::{Ctx, Nav, Screen};
use super::canvas::{self as cv, Canvas};
use super::input::Button;
use super::text::Face;
use super::widgets;
use shelf::i18n::t;
use shelf::index::Scan;
use shelf::places::{self, PlaceKind};
use shelf::settings::Folder;
use std::path::PathBuf;

pub struct Picker {
    /// The folder shown, or the places when none.
    dir: Option<PathBuf>,
    /// Where the shown folder was entered from the places list.
    base: Option<(PlaceKind, PathBuf)>,
    names: Vec<String>,
    places: Vec<(PlaceKind, PathBuf)>,
    focus: usize,
    trail: Vec<usize>,
}

impl Picker {
    pub fn new(ctx: &Ctx) -> Picker {
        Picker {
            dir: None,
            base: None,
            names: Vec::new(),
            places: places::places(ctx.tf2.as_deref()),
            focus: 0,
            trail: Vec::new(),
        }
    }

    fn enter(&mut self, dir: PathBuf) {
        self.names = places::subfolders(&dir);
        self.dir = Some(dir);
        self.trail.push(self.focus);
        self.focus = 0;
    }

    fn rows(&self) -> usize {
        match &self.dir {
            None => self.places.len(),
            Some(_) => self.names.len(),
        }
    }

    fn choose(&mut self, ctx: &mut Ctx, folder: Folder) -> Nav {
        ctx.settings.folder = folder;
        ctx.save_settings();
        ctx.start_scan(Scan::Quick);
        Nav::Pop
    }
}

impl Screen for Picker {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        let n = self.rows();
        let i = &ctx.input;
        if i.pressed(Button::Down) && self.focus + 1 < n {
            self.focus += 1;
        }
        if i.pressed(Button::Up) && self.focus > 0 {
            self.focus -= 1;
        }
        if i.pressed(Button::B) {
            match &self.dir {
                None => return Nav::Pop,
                Some(dir) => {
                    let at_base = self.base.as_ref().is_some_and(|(_, b)| b == dir);
                    let parent = dir.parent().map(PathBuf::from);
                    self.focus = self.trail.pop().unwrap_or(0);
                    match (at_base, parent) {
                        (false, Some(p)) => {
                            self.names = places::subfolders(&p);
                            self.dir = Some(p);
                        }
                        _ => {
                            self.dir = None;
                            self.base = None;
                        }
                    }
                }
            }
            return Nav::Stay;
        }
        if i.pressed(Button::A) && n > 0 {
            match &self.dir {
                None => {
                    let place = self.places[self.focus].clone();
                    self.base = Some(place.clone());
                    self.enter(place.1);
                }
                Some(dir) => {
                    let next = dir.join(&self.names[self.focus]);
                    self.enter(next);
                }
            }
            return Nav::Stay;
        }
        if i.pressed(Button::X) {
            match &self.dir {
                None if n > 0 => {
                    let (kind, path) = self.places[self.focus].clone();
                    let folder = if kind == PlaceKind::Tf2 { Folder::Tf2 } else { Folder::Path(path) };
                    return self.choose(ctx, folder);
                }
                Some(dir) => {
                    let at_tf2 = self.base.as_ref().is_some_and(|(k, b)| *k == PlaceKind::Tf2 && b == dir);
                    let folder = if at_tf2 { Folder::Tf2 } else { Folder::Path(dir.clone()) };
                    return self.choose(ctx, folder);
                }
                _ => {}
            }
        }
        Nav::Stay
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        c.text_mid(&ctx.text, Face::Title, t("library_folder"), 20.0, 26.0, 20.0, cv::TEXT);
        let header = match &self.dir {
            None => String::new(),
            Some(d) => d.display().to_string(),
        };
        ctx.text.need(&header);
        let header = ctx.text.fit_start(Face::Body, &header, 14.0, 600.0);
        c.text_mid(&ctx.text, Face::Body, &header, 20.0, 56.0, 14.0, cv::DIM);
        let labels: Vec<String> = match &self.dir {
            None => self
                .places
                .iter()
                .map(|(k, p)| match k {
                    PlaceKind::Tf2 => format!("{} · {}", t("tf2_card"), p.display()),
                    PlaceKind::Home => format!("{} · {}", t("home_folder"), p.display()),
                    _ => p.display().to_string(),
                })
                .collect(),
            Some(_) => self.names.clone(),
        };
        let (top, row, rows) = (76.0, 46.0, 8usize);
        let first = self.focus.saturating_sub(rows / 2).min(labels.len().saturating_sub(rows));
        for (k, label) in labels.iter().enumerate().skip(first).take(rows) {
            let y = top + row * (k - first) as f32;
            if k == self.focus {
                c.fill(14.0, y, 612.0, row - 6.0, 12.0, cv::SURFACE_HI);
                c.outline(14.0, y, 612.0, row - 6.0, 12.0, 2.0, cv::ACCENT);
            }
            let cy = y + (row - 6.0) / 2.0;
            widgets::folder_icon(c, 40.0, cy, 26.0, cv::WARM);
            ctx.text.need(label);
            let shown = ctx.text.fit(Face::Body, label, 16.0, 540.0);
            c.text_mid(&ctx.text, Face::Body, &shown, 66.0, cy, 16.0, cv::TEXT);
        }
        if labels.is_empty() {
            c.text_center(&ctx.text, Face::Body, t("empty"), cv::W / 2.0, 220.0, 16.0, cv::DIM);
        }
        widgets::hints(ctx, c, &[("A", t("open")), ("X", t("use_folder")), ("B", t("back"))]);
    }
}
