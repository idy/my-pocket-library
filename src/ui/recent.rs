//! Recent reading, newest first, including items whose files are gone, so
//! their records stay. A continues, Y listens, B goes back.

use super::app::{open_entry, Ctx, Nav, Screen};
use super::canvas::{self as cv, alpha, Canvas};
use super::covers::Look;
use super::input::Button;
use super::text::Face;
use super::widgets::{self, List};
use shelf::anim::ease_out_cubic;
use shelf::i18n::{duration, lang, t};
use shelf::library::Kind;
use shelf::progress::Record;

const TOP: f32 = 76.0;
const ROW: f32 = 86.0;
const ROWS: usize = 4;

pub struct Recent {
    list: List,
    age: f32,
    seeded_text: bool,
}

impl Recent {
    pub fn new(_ctx: &Ctx) -> Recent {
        Recent { list: List::new(ROWS), age: 0.0, seeded_text: false }
    }

    fn records(ctx: &Ctx) -> Vec<Record> {
        ctx.progress.recent().into_iter().cloned().collect()
    }
}

impl Screen for Recent {
    fn update(&mut self, ctx: &mut Ctx) -> Nav {
        self.age += ctx.dt;
        let records = ctx.progress.recent();
        let n = records.len();
        if ctx.input.pressed(Button::B) {
            return Nav::Pop;
        }
        self.list.keys(ctx, n);
        self.list.step(ctx.dt, n);
        if n == 0 {
            return Nav::Stay;
        }
        let listen = ctx.input.pressed(Button::Y);
        if ctx.input.pressed(Button::A) || listen {
            let id = records[self.list.focus].id.clone();
            if let Some(screen) = open_entry(ctx, &id, listen) {
                return Nav::Push(screen);
            }
        }
        Nav::Stay
    }

    fn prepare(&mut self, ctx: &mut Ctx, _c: &Canvas) {
        if self.seeded_text {
            return;
        }
        self.seeded_text = true;
        for r in ctx.progress.recent() {
            let title = if r.title.is_empty() { &r.id } else { &r.title };
            ctx.text.queue(Face::Bold, title);
        }
    }

    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas) {
        widgets::title(ctx, c, t("recent"), "");
        let records = Self::records(ctx);
        if records.is_empty() {
            widgets::message(ctx, c, t("never"), "");
            widgets::hints(ctx, c, &[("B", t("back"))]);
            return;
        }
        let root = ctx.root();
        let vis_rows = (((c.h() - TOP - 56.0) / ROW).floor() as usize).max(3);
        self.list.set_rows(vis_rows);
        let has_scroll = records.len() > vis_rows;
        let (x, mut w) = c.column(860.0, 16.0);
        if has_scroll {
            w -= 10.0;
        }
        let h = ROW - 8.0;
        let clip_h = (c.h() - 62.0 - 56.0).max(ROW);
        c.clip(x - 8.0, 62.0, w + 16.0, clip_h);
        let hy = self.list.bar_y(TOP, ROW);
        let vis = self.list.visible(records.len());
        let start = vis.start;

        // Pass 1: focus fill, placeholder tiles, icons, and progress bars.
        c.fill(x, hy, w, h, 18.0, alpha(cv::SURFACE_HI, 0.92));
        let mut covers_to_draw = Vec::new();
        let mut texts_to_draw = Vec::new();
        for k in vis {
            let r = &records[k];
            let shown = ease_out_cubic((self.age - 0.05 * (k as f32 - start as f32)) / 0.35);
            let y = self.list.y(k, TOP, ROW);
            let dx = (1.0 - shown) * 48.0;
            let entry = ctx.index.by_id(&r.id).cloned();
            let gone = entry.as_ref().is_none_or(|e| e.missing);
            let usable = !gone;
            let fade = shown * if usable { 1.0 } else { 0.5 };
            let th = h - 12.0;
            let (tx, ty, tw) = (x + 14.0 + dx, y + 6.0, th * 0.75);
            let tint = widgets::tint(&r.id);
            let look = match entry.as_ref().filter(|_| usable) {
                Some(e) => ctx.covers.filled(e, tw, th, 12.0, &root, &ctx.renderer),
                None => Look::Plain,
            };
            match look {
                Look::Picture(tex) => covers_to_draw.push((tex, tx, ty, tw, th, fade)),
                look => {
                    c.fill(tx, ty, tw, th, 12.0, alpha(tint, 0.35 * fade));
                    if matches!(look, Look::Plain) {
                        widgets::kind_icon(
                            c,
                            r.kind.unwrap_or(Kind::Book),
                            tx + tw / 2.0,
                            ty + th / 2.0,
                            40.0,
                            alpha(tint, fade),
                        );
                    }
                }
            }
            let title = if r.title.is_empty() { r.id.clone() } else { r.title.clone() };
            let text_x = tx + tw + 18.0;
            let time = duration(lang(), r.seconds);
            let time_w = ctx.text.measure(Face::Body, &time, 20.0);
            let title_room = (x + w - 18.0 + dx - time_w - 18.0 - text_x).max(80.0);
            let title = ctx.text.fit(Face::Bold, &title, 24.0, title_room);
            let status = if gone {
                t("missing").to_string()
            } else if r.finished {
                format!("{} ×{}", t("finished"), r.finish_count)
            } else {
                format!("{}%", (r.pct * 100.0).round())
            };
            let color = if usable {
                if r.finished {
                    cv::SUCCESS
                } else {
                    cv::ACCENT_HI
                }
            } else {
                cv::FAINT
            };
            let sw = ctx.text.measure(Face::Bold, &status, 20.0);
            let bx = text_x + sw + 16.0;
            let bw = (x + w - 18.0 + dx - bx).max(40.0);
            let bar_color = if r.finished { cv::SUCCESS } else { cv::ACCENT };
            widgets::bar(c, bx, y + 53.0, bw, 6.0, r.pct as f32, alpha(bar_color, fade));
            texts_to_draw.push((text_x, y, x + w - 18.0 + dx, title, status, color, time, fade, shown));
        }

        // Pass 2: cover textures + SDF focus ring.
        for (tex, tx, ty, tw, th, fade) in covers_to_draw {
            c.texture(&tex, tx, ty, tw, th, alpha(cv::WHITE, fade));
        }
        widgets::focus_ring(ctx, c, x, hy, w, h, 18.0, 1.0);

        // Pass 3a: all Face::Bold titles and statuses in one font batch.
        for (text_x, y, _, title, status, color, _, fade, shown) in &texts_to_draw {
            c.text_mid(&ctx.text, Face::Bold, title, *text_x, y + 26.0, 24.0, alpha(cv::TEXT, *fade));
            c.text_mid(&ctx.text, Face::Bold, status, *text_x, y + 56.0, 20.0, alpha(*color, *shown));
        }
        // Pass 3b: all Face::Body durations in one font batch.
        for (_, y, right_x, _, _, _, time, fade, _) in &texts_to_draw {
            c.text_right(&ctx.text, Face::Body, time, *right_x, y + 26.0, 20.0, alpha(cv::SUB, *fade));
        }
        c.unclip();
        if has_scroll {
            widgets::scrollbar(
                c,
                x + w + 6.0,
                TOP,
                clip_h - 18.0,
                self.list.scroll_pos(),
                vis_rows,
                records.len(),
                1.0,
            );
        }
        widgets::hints(ctx, c, &[("A", t("continue")), ("Y", t("listen")), ("B", t("back"))]);
    }
}
