//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center),
//! Copyright (c) 2026 gizlet, under the MIT License; see NOTICE.md.
//!
//! Drawing on the 640×480 logical screen, letterboxed into the window, in
//! the launcher's dark theme.
// Drawing takes a position, a size and colours.
#![allow(clippy::too_many_arguments)]

use super::text::{Face, Text, EM};
use raylib_sys::{self as ffi, Color, Rectangle, Vector2};

pub const W: f32 = 640.0;
pub const H: f32 = 480.0;

/// Fraction of the font size from the top of a line to the middle of its glyphs.
const MIDLINE: f32 = 0.56;

pub const fn rgb(hex: u32) -> Color {
    Color { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a: 255 }
}

/// `a` moved toward `b` by `t`.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: l(a.a, b.a) }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a: (c.a as f32 * a.clamp(0.0, 1.0)) as u8, ..c }
}

// The launcher's dark theme.
pub const BG_BOTTOM: Color = rgb(0x121418);
/// The background's glow, above the middle, and the base it fades into.
pub const BG_GLOW: Color = rgb(0x262b36);
pub const BG_BASE: Color = rgb(0x171a20);
pub const SURFACE: Color = rgb(0x262a32);
pub const SURFACE_HI: Color = rgb(0x323743);
pub const TEXT: Color = rgb(0xf3f5f8);
pub const DIM: Color = rgb(0xa4abb8);
/// Secondary text: subtitles, paths and values.
pub const SUB: Color = rgb(0xa9b1bf);
/// The labels of the button hints.
pub const HINT: Color = rgb(0xdfe3ea);
pub const FAINT: Color = rgb(0x6c7380);
pub const ACCENT: Color = rgb(0x34b6ff);
pub const ACCENT_HI: Color = rgb(0x9ee3ff);
pub const ON_ACCENT: Color = rgb(0x06121c);
pub const SUCCESS: Color = rgb(0x3ddc97);
pub const WARM: Color = rgb(0xff9a3d);
pub const WHITE: Color = rgb(0xffffff);
pub const BLACK: Color = rgb(0x000000);
pub const CLEAR: Color = Color { r: 0, g: 0, b: 0, a: 0 };

fn segments(radius_px: f32) -> i32 {
    ((radius_px / 2.0).ceil() as i32).clamp(4, 24)
}

/// Maps the 640×480 logical screen onto the window, letterboxed.
#[derive(Clone, Copy)]
pub struct Canvas {
    scale: f32,
    ox: f32,
    oy: f32,
}

impl Canvas {
    pub fn now() -> Canvas {
        let (sw, sh) = unsafe { (ffi::GetScreenWidth() as f32, ffi::GetScreenHeight() as f32) };
        let scale = (sw / W).min(sh / H);
        Canvas { scale, ox: (sw - W * scale) / 2.0, oy: (sh - H * scale) / 2.0 }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// A canvas drawing into an off-screen target at `scale` pixels per
    /// logical unit, with the origin at its top left.
    pub fn for_target(scale: f32) -> Canvas {
        Canvas { scale, ox: 0.0, oy: 0.0 }
    }

    /// This canvas zoomed by `k` about the logical point (cx, cy), and moved
    /// down by `dy`, for screens moving in and out.
    pub fn zoomed(&self, k: f32, cx: f32, cy: f32, dy: f32) -> Canvas {
        let scale = self.scale * k;
        Canvas {
            scale,
            ox: self.ox + cx * self.scale - cx * scale,
            oy: self.oy + cy * self.scale - cy * scale + dy * self.scale,
        }
    }

    fn v(&self, x: f32, y: f32) -> Vector2 {
        Vector2 { x: self.ox + x * self.scale, y: self.oy + y * self.scale }
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle {
            x: self.ox + x * self.scale,
            y: self.oy + y * self.scale,
            width: w * self.scale,
            height: h * self.scale,
        }
    }

    pub fn gradient_v(&self, x: f32, y: f32, w: f32, h: f32, top: Color, bottom: Color) {
        let r = self.rect(x, y, w, h);
        unsafe {
            ffi::DrawRectangleGradientV(
                r.x as i32,
                r.y as i32,
                r.width.ceil() as i32,
                r.height.ceil() as i32,
                top,
                bottom,
            )
        };
    }

    /// A round glow from `inner` at (cx, cy) to `outer` at radius `r`.
    pub fn circle_gradient(&self, cx: f32, cy: f32, r: f32, inner: Color, outer: Color) {
        let p = self.v(cx, cy);
        unsafe { ffi::DrawCircleGradient(p, r * self.scale, inner, outer) };
    }

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, round: f32, color: Color) {
        if w <= 0.0 || h <= 0.0 || color.a == 0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        unsafe {
            if round <= 0.0 {
                ffi::DrawRectangleRec(r, color);
            } else {
                let roundness = (2.0 * round / w.min(h)).min(1.0);
                ffi::DrawRectangleRounded(r, roundness, segments(round * self.scale), color);
            }
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, color: Color) {
        if color.a > 0 {
            unsafe { ffi::DrawCircleV(self.v(cx, cy), r * self.scale, color) };
        }
    }

    /// An arc between angles in degrees, 0° pointing right and growing clockwise.
    pub fn ring(&self, cx: f32, cy: f32, inner: f32, outer: f32, start: f32, end: f32, color: Color) {
        if color.a == 0 {
            return;
        }
        let segs = (((end - start).abs() / 6.0).ceil() as i32).max(8);
        unsafe { ffi::DrawRing(self.v(cx, cy), inner * self.scale, outer * self.scale, start, end, segs, color) };
    }

    /// A line with round caps.
    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, thick: f32, color: Color) {
        unsafe { ffi::DrawLineEx(self.v(x1, y1), self.v(x2, y2), thick * self.scale, color) };
        self.circle(x1, y1, thick / 2.0, color);
        self.circle(x2, y2, thick / 2.0, color);
    }

    /// A filled triangle; the vertex order does not matter.
    pub fn triangle(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: Color) {
        let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let (b, c) = if cross > 0.0 { (c, b) } else { (b, c) };
        unsafe { ffi::DrawTriangle(self.v(a.0, a.1), self.v(b.0, b.1), self.v(c.0, c.1), color) };
    }

    /// `s` with its top-left corner at (x, y).
    pub fn text(&self, t: &Text, face: Face, s: &str, x: f32, y: f32, size: f32, color: Color) {
        t.draw(face, s, self.v(x, y), size * self.scale, color);
    }

    /// `s` from `x`, centered vertically on `cy`. Returns its width.
    pub fn text_mid(&self, t: &Text, face: Face, s: &str, x: f32, cy: f32, size: f32, color: Color) -> f32 {
        self.text(t, face, s, x, cy - size * EM * MIDLINE, size, color);
        t.measure(face, s, size)
    }

    /// `s` ending at `right`, centered vertically on `cy`. Returns its left edge.
    pub fn text_right(&self, t: &Text, face: Face, s: &str, right: f32, cy: f32, size: f32, color: Color) -> f32 {
        let x = right - t.measure(face, s, size);
        self.text(t, face, s, x, cy - size * EM * MIDLINE, size, color);
        x
    }

    /// `s` centered on (cx, cy).
    pub fn text_center(&self, t: &Text, face: Face, s: &str, cx: f32, cy: f32, size: f32, color: Color) {
        let x = cx - t.measure(face, s, size) / 2.0;
        self.text(t, face, s, x, cy - size * EM * MIDLINE, size, color);
    }

    /// A texture stretched over the logical rectangle.
    pub fn texture(&self, tex: &ffi::Texture2D, x: f32, y: f32, w: f32, h: f32, tint: Color) {
        let src = Rectangle { x: 0.0, y: 0.0, width: tex.width as f32, height: tex.height as f32 };
        unsafe { ffi::DrawTexturePro(*tex, src, self.rect(x, y, w, h), Vector2 { x: 0.0, y: 0.0 }, 0.0, tint) };
    }

    /// A texture fitted inside the logical rectangle, centered; returns where it went.
    pub fn texture_fit(
        &self,
        tex: &ffi::Texture2D,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: Color,
    ) -> (f32, f32, f32, f32) {
        let (tw, th) = (tex.width.max(1) as f32, tex.height.max(1) as f32);
        let s = (w / tw).min(h / th);
        let (dw, dh) = (tw * s, th * s);
        let (dx, dy) = (x + (w - dw) / 2.0, y + (h - dh) / 2.0);
        self.texture(tex, dx, dy, dw, dh, tint);
        (dx, dy, dw, dh)
    }

    /// Restricts drawing to the logical rectangle until `unclip`.
    pub fn clip(&self, x: f32, y: f32, w: f32, h: f32) {
        let r = self.rect(x, y, w, h);
        unsafe { ffi::BeginScissorMode(r.x as i32, r.y as i32, r.width.ceil() as i32, r.height.ceil() as i32) };
    }

    pub fn unclip(&self) {
        unsafe { ffi::EndScissorMode() };
    }

    /// A texture `w`×`h` centred on (cx, cy), turned `degrees` about its
    /// vertical axis and seen in perspective: the near edge grows and the far
    /// one shrinks. `flip` draws a render target the right way up.
    pub fn turned(&self, tex: &ffi::Texture2D, cx: f32, cy: f32, w: f32, h: f32, degrees: f32, tint: Color, flip: bool) {
        if tint.a == 0 || w <= 0.0 || h <= 0.0 || tex.id == 0 {
            return;
        }
        const DISTANCE: f32 = 760.0;
        const STRIPS: usize = 14;
        let (s, c) = degrees.to_radians().sin_cos();
        let strips = if degrees.abs() < 0.05 { 1 } else { STRIPS };
        let corner = |u: f32| {
            let x = (u - 0.5) * w;
            let k = DISTANCE / (DISTANCE + x * s);
            (cx + x * c * k, h / 2.0 * k)
        };
        let (v_top, v_bottom) = if flip { (1.0, 0.0) } else { (0.0, 1.0) };
        unsafe {
            ffi::rlCheckRenderBatchLimit(4 * strips as i32);
            ffi::rlSetTexture(tex.id);
            ffi::rlBegin(ffi::RL_QUADS as i32);
            ffi::rlColor4ub(tint.r, tint.g, tint.b, tint.a);
            for i in 0..strips {
                let (u0, u1) = (i as f32 / strips as f32, (i + 1) as f32 / strips as f32);
                let ((x0, h0), (x1, h1)) = (corner(u0), corner(u1));
                let p = |x: f32, y: f32| self.v(x, y);
                for (u, v, pt) in [
                    (u0, v_top, p(x0, cy - h0)),
                    (u0, v_bottom, p(x0, cy + h0)),
                    (u1, v_bottom, p(x1, cy + h1)),
                    (u1, v_top, p(x1, cy - h1)),
                ] {
                    ffi::rlTexCoord2f(u, v);
                    ffi::rlVertex2f(pt.x, pt.y);
                }
            }
            ffi::rlEnd();
            ffi::rlSetTexture(0);
        }
    }
}
