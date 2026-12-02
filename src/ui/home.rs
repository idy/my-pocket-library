//! The home screen: three big tiles in a row, for the shelf, recent reading
//! and the settings, the ones aside turned toward the middle like a
//! carousel. Left and Right turn it and A opens the tile in front; Fn, not
//! B, leaves the app.

use super::app::{Ctx, Nav, Screen};
use super::browse::Browse;
use super::canvas::{self as cv, alpha, Canvas};
use super::input::Button;
use super::options::Options;
use super::recent::Recent;
use super::text::Face;
use super::widgets;
use shelf::anim::{ease_out_cubic, lerp, Spring};
use shelf::art::Icon;
use shelf::i18n::t;
use std::collections::BTreeSet;

/// Each tile's icon, name and the two colours of its gradient.
const TILES: [(Icon, &str, u32, u32); 3] = [
    (Icon::Shelf, "shelf", 0x4aa3f5, 0x1f5aa8),
    (Icon::Recent, "recent", 0xffb25a, 0xe0663a),
    (Icon::Settings, "settings", 0x8a93a6, 0x454b5a),
];
const BIG: f32 = 236.0;
const SMALL: f32 = 160.0;
const SPACING: f32 = 246.0;
/// The middle of the tile in front.
const TILE_Y: f32 = 178.0;
/// How far the tiles aside are turned, in degrees.
const TURN: f32 = 32.0;

pub struct Home {
    focus: usize,
    /// Where the carousel is, in tiles.
    pos: Spring,
    /// An extra turn of the tile in front, which wobbles back after a move.
    swing: Spring,
    age: f32,
    /// The shelf's folders and items, counted for each library update.
    counts: Option<(u64, usize, usize)>,
}

impl Home {
    pub fn new() -> Home {
        Home { focus: 0, pos: Spring::new(0.0), swing: Spring::wobbly(0.0), age: 0.0, counts: None }
    }

    fn subtitle(&mut self, ctx: &mut Ctx, tile: usize) -> String {
        match tile {
            0 => {
                if !ctx.online() {
                    return t("card_missing").into();
                }
                let generation = ctx.index_generation;
                if self.counts.is_none_or(|(g, _, _)| g != generation) {
                    let mut groups = BTreeSet::new();
                    let mut items = 0;
                    for e in ctx.index.present() {
                        items += 1;
                        if let Some((first, _)) = e.path.split_once('/') {
                            groups.insert(first.to_string());
                        }
                    }
                    self.counts = Some((generation, groups.len(), items));
                }
                match self.counts {
                    Some((_, _, 0)) | None => t("empty").into(),
                    Some((_, 0, items)) => format!("{items} {}", t("books")),
                    Some((_, groups, items)) => format!("{groups} {} · {items} {}", t("kinds"), t("books")),
                }
            }
            1 => match ctx.progress.recent().first() {
                Some(r) => {
                    let title = if r.title.is_empty() { r.id.clone() } else { r.title.clone() };
                    format!("{} {title}", t("recent_sub"))
                }
                None => t("recent_none").into(),
            },
            _ => t("settings_sub").into(),
        }
    }
}

impl Default for Home {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for Home {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        let dt = ctx.dt;
        self.age += dt;
        let i = &ctx.input;
        let step = if i.pressed(Button::Right) || i.pressed(Button::R) {
            1
        } else if i.pressed(Button::Left) || i.pressed(Button::L) {
            -1
        } else {
            0
        };
        if step != 0 {
            let next = self.focus as i32 + step;
            if (0..TILES.len() as i32).contains(&next) {
                self.focus = next as usize;
                self.swing.velocity -= step as f32 * 260.0;
            } else {
                // At either end the carousel nudges and springs back.
                self.swing.velocity -= step as f32 * 200.0;
                self.pos.velocity += step as f32 * 2.2;
            }
        }
        self.pos.to(self.focus as f32);
        self.pos.step(dt);
        self.swing.step(dt);
        if i.pressed(Button::A) {
            let screen: Box<dyn Screen> = match self.focus {
                0 => Box::new(Browse::new(ctx, Vec::new())),
                1 => Box::new(Recent::new(ctx)),
                _ => Box::new(Options::new(ctx)),
            };
            return Nav::Push(screen);
        }
        Nav::Stay
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        let time = ctx.time as f32;
        let pos = self.pos.value;
        // The tiles furthest from the front are drawn first.
        let mut order: Vec<usize> = (0..TILES.len()).collect();
        order.sort_by(|&a, &b| (b as f32 - pos).abs().total_cmp(&(a as f32 - pos).abs()));
        for n in order {
            let (icon, _, top, bottom) = TILES[n];
            let d = n as f32 - pos;
            let near = 1.0 - d.abs().min(1.0);
            let appear = ease_out_cubic((self.age - 0.08 * n as f32) / 0.55);
            let size = lerp(SMALL, BIG, near);
            let cx = cv::W / 2.0 + d * SPACING;
            let bob = (time * 1.7).sin() * 3.0 * near;
            let cy = TILE_Y + bob + (1.0 - appear) * 46.0;
            let idle = (time * 0.9).sin() * 2.5 * near;
            let turn = (-d * TURN).clamp(-TURN * 1.2, TURN * 1.2) + (self.swing.value + idle) * near;
            let a = lerp(0.42, 1.0, near) * appear;
            if near > 0.0 {
                widgets::shadow(ctx, c, cx - size / 2.0, cy - size / 2.0, size, size, size * 0.16, 14.0, 0.75 * near * a);
            }
            let tex = ctx.covers.tile(icon, BIG, top, bottom);
            c.turned(&tex, cx, cy, size, size, turn, alpha(cv::WHITE, a), false);
            let ring_a = ((near - 0.5) * 2.0).clamp(0.0, 1.0) * appear;
            if ring_a > 0.0 {
                let ring = ctx.covers.ring(BIG, BIG, BIG * 0.16);
                let k = size / BIG;
                let rs = (BIG + 8.0) * k;
                c.turned(&ring, cx, cy, rs, rs, turn, alpha(cv::WHITE, ring_a), false);
            }
        }
        for n in 0..TILES.len() {
            let d = n as f32 - pos;
            let shown = (1.0 - d.abs() * 1.8).clamp(0.0, 1.0) * ease_out_cubic((self.age - 0.2) / 0.5);
            if shown <= 0.0 {
                continue;
            }
            let x = cv::W / 2.0 + d * 140.0;
            let label = t(TILES[n].1);
            c.text_center(&ctx.text, Face::Title, label, x, 348.0, 38.0, alpha(cv::TEXT, shown));
            let sub = self.subtitle(ctx, n);
            ctx.text.need(&sub);
            let sub = ctx.text.fit(Face::Body, &sub, 20.0, 560.0);
            c.text_center(&ctx.text, Face::Body, &sub, x, 394.0, 20.0, alpha(cv::SUB, shown));
        }
        if ctx.scan_mode.is_some() {
            let a = 0.6 + 0.4 * (time * 3.0).sin().abs();
            c.text_center(&ctx.text, Face::Body, t("scanning"), cv::W / 2.0, 30.0, 18.0, alpha(cv::ACCENT_HI, a));
        }
        widgets::hints(ctx, c, &[("A", t("open")), ("LR", t("switch"))]);
    }
}
