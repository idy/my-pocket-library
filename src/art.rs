//! Pictures drawn on the CPU, once: the home screen's tiles and the shelf's
//! cards, composed from covers. Each becomes one texture, so a frame draws a
//! few textured quads, which can be turned in 3D, and the drawing can be
//! tested without a display. Shapes are signed distance fields, so edges are
//! smooth at any size.

use crate::images::Pixels;

/// A colour with straight alpha, each channel 0–1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

pub const fn rgb(hex: u32) -> Rgba {
    Rgba(((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, 1.0)
}

pub const WHITE: Rgba = Rgba(1.0, 1.0, 1.0, 1.0);
pub const BLACK: Rgba = Rgba(0.0, 0.0, 0.0, 1.0);
/// The bottom of every card's gradient: the app's background.
pub const BASE: Rgba = rgb(0x1d2027);

impl Rgba {
    pub fn with_alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * a)
    }

    pub fn mix(self, other: Rgba, t: f32) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        let l = |a: f32, b: f32| a + (b - a) * t;
        Rgba(l(self.0, other.0), l(self.1, other.1), l(self.2, other.2), l(self.3, other.3))
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub trait PixelsExt: Sized {
    /// A transparent picture.
    fn new(width: u32, height: u32) -> Self;
    fn get(&self, x: u32, y: u32) -> Rgba;
    fn set(&mut self, x: u32, y: u32, c: Rgba);
    /// Lays `c` over the pixel with coverage `cov`.
    fn blend(&mut self, x: u32, y: u32, c: Rgba, cov: f32);
    /// Multiplies every pixel's alpha by `mask(x, y)`.
    fn mask(&mut self, mask: impl Fn(f32, f32) -> f32);
    /// Bilinear sample at a position in pixels; outside is transparent, or
    /// the nearest edge with `clamp`.
    fn sample(&self, fx: f32, fy: f32, clamp: bool) -> Rgba;
}

impl PixelsExt for Pixels {
    fn new(width: u32, height: u32) -> Pixels {
        Pixels { width, height, rgba: vec![0; width as usize * height as usize * 4] }
    }

    fn get(&self, x: u32, y: u32) -> Rgba {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = &self.rgba[i..i + 4];
        Rgba(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0)
    }

    fn set(&mut self, x: u32, y: u32, c: Rgba) {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.rgba[i..i + 4].copy_from_slice(&[q(c.0), q(c.1), q(c.2), q(c.3)]);
    }

    fn blend(&mut self, x: u32, y: u32, c: Rgba, cov: f32) {
        let a = (c.3 * cov).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let d = self.get(x, y);
        let out = a + d.3 * (1.0 - a);
        if out <= 0.0 {
            return;
        }
        let ch = |s: f32, t: f32| (s * a + t * d.3 * (1.0 - a)) / out;
        self.set(x, y, Rgba(ch(c.0, d.0), ch(c.1, d.1), ch(c.2, d.2), out));
    }

    fn mask(&mut self, mask: impl Fn(f32, f32) -> f32) {
        for y in 0..self.height {
            for x in 0..self.width {
                let i = (y as usize * self.width as usize + x as usize) * 4 + 3;
                let m = mask(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                self.rgba[i] = (self.rgba[i] as f32 * m).round() as u8;
            }
        }
    }

    fn sample(&self, fx: f32, fy: f32, clamp: bool) -> Rgba {
        let (w, h) = (self.width as i64, self.height as i64);
        let (x, y) = (fx - 0.5, fy - 0.5);
        let (x0, y0) = (x.floor() as i64, y.floor() as i64);
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let px = |xi: i64, yi: i64| -> Rgba {
            if clamp {
                self.get(xi.clamp(0, w - 1) as u32, yi.clamp(0, h - 1) as u32)
            } else if xi < 0 || yi < 0 || xi >= w || yi >= h {
                Rgba(0.0, 0.0, 0.0, 0.0)
            } else {
                self.get(xi as u32, yi as u32)
            }
        };
        // Weight colours by alpha, so transparent neighbours do not darken edges.
        let mut acc = [0.0f32; 4];
        for (xi, yi, wgt) in [
            (x0, y0, (1.0 - tx) * (1.0 - ty)),
            (x0 + 1, y0, tx * (1.0 - ty)),
            (x0, y0 + 1, (1.0 - tx) * ty),
            (x0 + 1, y0 + 1, tx * ty),
        ] {
            let c = px(xi, yi);
            acc[0] += c.0 * c.3 * wgt;
            acc[1] += c.1 * c.3 * wgt;
            acc[2] += c.2 * c.3 * wgt;
            acc[3] += c.3 * wgt;
        }
        if acc[3] <= 1e-6 {
            return Rgba(0.0, 0.0, 0.0, 0.0);
        }
        Rgba(acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3], acc[3])
    }
}

/// Distance from (px, py) to a box centred on (cx, cy) with half sizes
/// (hw, hh), corner radius `r`, turned `angle` radians clockwise.
pub fn round_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32, angle: f32) -> f32 {
    let (s, c) = angle.sin_cos();
    let (dx, dy) = (px - cx, py - cy);
    let (x, y) = (dx * c + dy * s, -dx * s + dy * c);
    let r = r.min(hw).min(hh);
    let qx = x.abs() - (hw - r);
    let qy = y.abs() - (hh - r);
    (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r
}

pub fn circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

pub fn ring(px: f32, py: f32, cx: f32, cy: f32, inner: f32, outer: f32) -> f32 {
    ((px - cx).hypot(py - cy) - (inner + outer) / 2.0).abs() - (outer - inner) / 2.0
}

/// Distance to a line from (ax, ay) to (bx, by) with round ends of radius `r`.
pub fn capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let (pax, pay, bax, bay) = (px - ax, py - ay, bx - ax, by - ay);
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay)).clamp(0.0, 1.0);
    (pax - bax * h).hypot(pay - bay * h) - r
}

/// Fills a shape with `color`, antialiased over one pixel, or blurred over
/// `soft` pixels.
pub fn paint(px: &mut Pixels, shape: impl Fn(f32, f32) -> f32, color: impl Fn(f32, f32) -> Rgba, soft: f32) {
    let all = (0.0, 0.0, px.width as f32, px.height as f32);
    paint_in(px, all, shape, color, soft);
}

/// `paint` within the box (x0, y0, x1, y1), where the shape lies.
pub fn paint_in(
    px: &mut Pixels,
    bounds: (f32, f32, f32, f32),
    shape: impl Fn(f32, f32) -> f32,
    color: impl Fn(f32, f32) -> Rgba,
    soft: f32,
) {
    let x0 = bounds.0.floor().max(0.0) as u32;
    let y0 = bounds.1.floor().max(0.0) as u32;
    let x1 = (bounds.2.ceil().max(0.0) as u32).min(px.width);
    let y1 = (bounds.3.ceil().max(0.0) as u32).min(px.height);
    for y in y0..y1 {
        for x in x0..x1 {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = shape(fx, fy);
            let cov = if soft > 1.0 { 1.0 - smoothstep(-soft, soft, d) } else { (0.5 - d).clamp(0.0, 1.0) };
            if cov > 0.0 {
                px.blend(x, y, color(fx, fy), cov);
            }
        }
    }
}

/// A rounded rectangle filling the picture, shading from `top` (top left) to
/// `bottom` (bottom right).
pub fn rounded_gradient(width: u32, height: u32, radius: f32, top: Rgba, bottom: Rgba) -> Pixels {
    let mut px = Pixels::new(width, height);
    let (w, h) = (width as f32, height as f32);
    paint(
        &mut px,
        |x, y| round_box(x, y, w / 2.0, h / 2.0, w / 2.0, h / 2.0, radius, 0.0),
        |x, y| top.mix(bottom, 0.25 * x / w + 0.75 * y / h),
        0.0,
    );
    px
}

/// A soft dark shape, for the shadow under a card: a rounded box of
/// `width`×`height` blurred by `blur` pixels, in a picture `2 * blur` larger.
pub fn shadow(width: u32, height: u32, radius: f32, blur: f32) -> Pixels {
    let pad = (2.0 * blur).ceil() as u32;
    let mut px = Pixels::new(width + 2 * pad, height + 2 * pad);
    let (cx, cy) = (px.width as f32 / 2.0, px.height as f32 / 2.0);
    paint(
        &mut px,
        |x, y| round_box(x, y, cx, cy, width as f32 / 2.0, height as f32 / 2.0, radius, 0.0),
        |_, _| BLACK,
        blur,
    );
    px
}

/// A white rounded ring `thick` pixels wide just inside the picture's edge,
/// for the focus ring around a tile or card.
pub fn outline(width: u32, height: u32, radius: f32, thick: f32) -> Pixels {
    let mut px = Pixels::new(width, height);
    let (w, h) = (width as f32, height as f32);
    paint(
        &mut px,
        |x, y| {
            let d = round_box(x, y, w / 2.0, h / 2.0, w / 2.0, h / 2.0, radius, 0.0);
            d.max(-d - thick)
        },
        |_, _| WHITE,
        0.0,
    );
    px
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Shelf,
    Recent,
    Settings,
}

/// A home screen tile: a rounded square shading from `top` to `bottom`
/// with a white icon.
pub fn tile(icon: Icon, size: u32, top: Rgba, bottom: Rgba) -> Pixels {
    let s = size as f32;
    let mut px = rounded_gradient(size, size, s * 0.16, top, bottom);
    // The icons are drawn on a 100-unit grid in the middle 56 % of the tile.
    let k = s * 0.56 / 100.0;
    let o = s * 0.22;
    let u = |v: f32| o + v * k;
    let soft_white = WHITE.with_alpha(0.86);
    match icon {
        Icon::Shelf => {
            let books: [(f32, f32, f32, f32, f32, Rgba); 4] = [
                (18.0, 22.0, 15.0, 56.0, 0.0, WHITE),
                (37.0, 32.0, 13.0, 46.0, 0.0, soft_white),
                (54.0, 18.0, 15.0, 60.0, 0.0, WHITE),
                (73.8, 30.6, 13.0, 50.0, 12.0, soft_white),
            ];
            for (x, y, w, h, deg, color) in books {
                let (cx, cy) = (u(x + w / 2.0), u(y + h / 2.0));
                let reach = (w.max(h)) * k;
                paint_in(
                    &mut px,
                    (cx - reach, cy - reach, cx + reach, cy + reach),
                    |px, py| round_box(px, py, cx, cy, w * k / 2.0, h * k / 2.0, 3.0 * k, deg.to_radians()),
                    |_, _| color,
                    0.0,
                );
            }
            paint(
                &mut px,
                |x, y| round_box(x, y, u(50.0), u(84.0), 40.0 * k, 4.0 * k, 4.0 * k, 0.0),
                |_, _| WHITE,
                0.0,
            );
        }
        Icon::Recent => {
            paint(&mut px, |x, y| ring(x, y, u(50.0), u(50.0), 30.0 * k, 38.0 * k), |_, _| WHITE, 0.0);
            paint(&mut px, |x, y| capsule(x, y, u(50.0), u(30.0), u(50.0), u(52.0), 4.0 * k), |_, _| WHITE, 0.0);
            paint(&mut px, |x, y| capsule(x, y, u(50.0), u(52.0), u(64.0), u(61.0), 4.0 * k), |_, _| WHITE, 0.0);
        }
        Icon::Settings => {
            let (cx, cy) = (u(50.0), u(50.0));
            for n in 0..8 {
                let a = n as f32 * std::f32::consts::FRAC_PI_4;
                let (tx, ty) = (cx + a.sin() * 30.0 * k, cy - a.cos() * 30.0 * k);
                paint(&mut px, |x, y| round_box(x, y, tx, ty, 6.0 * k, 6.5 * k, 1.5 * k, a), |_, _| WHITE, 0.0);
            }
            paint(&mut px, |x, y| ring(x, y, cx, cy, 15.0 * k, 28.0 * k), |_, _| WHITE, 0.0);
            paint(&mut px, |x, y| circle(x, y, cx, cy, 7.0 * k), |_, _| WHITE, 0.0);
        }
    }
    px
}

/// `cover` cropped to fill `width`×`height` (centred across, a little above
/// centre down, where titles usually are), with rounded corners, and with
/// `scrim` darkening its lower half for a title.
pub fn cover_card(cover: &Pixels, width: u32, height: u32, radius: f32, scrim: bool) -> Pixels {
    let (w, h) = (width as f32, height as f32);
    let (cw, ch) = (cover.width.max(1) as f32, cover.height.max(1) as f32);
    let scale = (w / cw).max(h / ch);
    let ox = (cw - w / scale) / 2.0;
    // A cover cut a little keeps its top, where the title is; one cut
    // deeply, as a tall cover on a wide card, is centred on its picture.
    let kept = h / scale / ch;
    let oy = (ch - h / scale) * ((0.7 - kept) / 0.2).clamp(0.0, 1.0) * 0.5;
    let mut px = Pixels::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let c = cover.sample((x as f32 + 0.5) / scale + ox, (y as f32 + 0.5) / scale + oy, true);
            px.set(x, y, BASE.mix(Rgba(c.0, c.1, c.2, 1.0), c.3));
        }
    }
    if scrim {
        darken_bottom(&mut px);
    }
    px.mask(|x, y| (0.5 - round_box(x, y, w / 2.0, h / 2.0, w / 2.0, h / 2.0, radius, 0.0)).clamp(0.0, 1.0));
    px
}

/// Darkens the lower half, where a card's title sits.
fn darken_bottom(px: &mut Pixels) {
    let h = px.height as f32;
    for y in 0..px.height {
        let t = ((y as f32 + 0.5) / h - 0.46) / 0.54;
        if t <= 0.0 {
            continue;
        }
        let a = 0.78 * t.clamp(0.0, 1.0).powf(1.3);
        for x in 0..px.width {
            let d = px.get(x, y);
            px.set(x, y, Rgba(d.0 * (1.0 - a), d.1 * (1.0 - a), d.2 * (1.0 - a), d.3));
        }
    }
}

/// The whole cover scaled to fit in `max_w`×`max_h`, keeping its shape,
/// with rounded corners: a book as it is, not cut to a card.
pub fn cover_fit(cover: &Pixels, max_w: u32, max_h: u32, radius: f32) -> Pixels {
    let (cw, ch) = (cover.width.max(1) as f32, cover.height.max(1) as f32);
    let k = (max_w as f32 / cw).min(max_h as f32 / ch);
    let (w, h) = ((cw * k).round().max(1.0) as u32, (ch * k).round().max(1.0) as u32);
    cover_card(cover, w, h, radius, false)
}

/// A folder without a cover of its own: its first books' covers, up to
/// four, each whole and in its own shape, side by side in a grid on a
/// clear `width`×`height` picture, so none hides another.
pub fn fan(width: u32, height: u32, covers: &[Pixels]) -> Pixels {
    let (w, h) = (width as f32, height as f32);
    let mut px = Pixels::new(width, height);
    let n = covers.len().min(4);
    let (cols, rows) = match n {
        0 => return px,
        1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    };
    let gap = 0.06 * w;
    let cw = (w - gap * (cols as f32 + 1.0)) / cols as f32;
    let ch = (h - gap * (rows as f32 + 1.0)) / rows as f32;
    for (k, cover) in covers.iter().take(n).enumerate() {
        let thumb = cover_fit(cover, cw as u32, ch as u32, 0.04 * w);
        let (tw, th) = (thumb.width as f32, thumb.height as f32);
        let (col, row) = (k % cols, k / cols);
        let in_row = if row + 1 == rows { n - row * cols } else { cols };
        let row_w = in_row as f32 * cw + (in_row as f32 - 1.0) * gap;
        let cx = (w - row_w) / 2.0 + col as f32 * (cw + gap) + cw / 2.0;
        let cy = gap + row as f32 * (ch + gap) + ch / 2.0;
        blit_turned(&mut px, &thumb, cx, cy, tw, th, 0.0);
    }
    px
}

/// A folder without a cover of its own: a subtle dark tinted rounded card
/// holding its first books' covers (up to four) in a clean grid so every
/// folder card has a clear silhouette, shadow and focus ring.
pub fn folder_fan_card(width: u32, height: u32, radius: f32, tint: Rgba, covers: &[Pixels]) -> Pixels {
    let top = tint.mix(rgb(0x282d38), 0.72);
    let bottom = BASE.mix(rgb(0x181b22), 0.65);
    let mut px = rounded_gradient(width, height, radius, top, bottom);
    let (w, h) = (width as f32, height as f32);
    let n = covers.len().min(4);
    let (cols, rows) = match n {
        0 => return px,
        1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    };
    let pad = 0.08 * w;
    let gap = 0.06 * w;
    let cw = (w - 2.0 * pad - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = (h - 2.0 * pad - gap * (rows as f32 - 1.0)) / rows as f32;
    for (k, cover) in covers.iter().take(n).enumerate() {
        let thumb = cover_fit(cover, cw.round().max(1.0) as u32, ch.round().max(1.0) as u32, (0.04 * w).max(2.0));
        let (tw, th) = (thumb.width as f32, thumb.height as f32);
        let (col, row) = (k % cols, k / cols);
        let in_row = if row + 1 == rows { n - row * cols } else { cols };
        let row_w = in_row as f32 * cw + (in_row as f32 - 1.0) * gap;
        let grid_h = rows as f32 * ch + (rows as f32 - 1.0) * gap;
        let cx = (w - row_w) / 2.0 + col as f32 * (cw + gap) + cw / 2.0;
        let cy = (h - grid_h) / 2.0 + row as f32 * (ch + gap) + ch / 2.0;
        blit_turned(&mut px, &thumb, cx, cy, tw, th, 0.0);
    }
    px.mask(|x, y| (0.5 - round_box(x, y, w / 2.0, h / 2.0, w / 2.0, h / 2.0, radius, 0.0)).clamp(0.0, 1.0));
    px
}

/// Lays `src` over `dst` centred on (cx, cy), `w`×`h` pixels, turned
/// `angle` radians, with a soft shadow below it.
pub fn blit_turned(dst: &mut Pixels, src: &Pixels, cx: f32, cy: f32, w: f32, h: f32, angle: f32) {
    let blur = (w * 0.05).max(2.0);
    let r = w * 0.08;
    let reach = (w.hypot(h) / 2.0).ceil() + 1.0;
    let shadow_reach = reach + 2.0 * blur;
    paint_in(
        dst,
        (cx - shadow_reach, cy - shadow_reach, cx + shadow_reach, cy + shadow_reach + blur),
        |x, y| round_box(x, y, cx, cy + blur * 0.8, w / 2.0, h / 2.0, r, angle),
        |_, _| BLACK.with_alpha(0.4),
        blur,
    );
    let (s, c) = angle.sin_cos();
    let x0 = (cx - reach).max(0.0) as u32;
    let y0 = (cy - reach).max(0.0) as u32;
    let x1 = ((cx + reach) as u32).min(dst.width);
    let y1 = ((cy + reach) as u32).min(dst.height);
    let (sx, sy) = (src.width as f32 / w, src.height as f32 / h);
    for y in y0..y1 {
        for x in x0..x1 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let (lx, ly) = (dx * c + dy * s, -dx * s + dy * c);
            let p = src.sample((lx + w / 2.0) * sx, (ly + h / 2.0) * sy, false);
            if p.3 > 0.0 {
                dst.blend(x, y, Rgba(p.0, p.1, p.2, 1.0), p.3);
            }
        }
    }
}

/// A folder's card without a cover of its own: a gradient from `tint` with
/// the covers of its first books fanned across it.
pub fn folder_card(width: u32, height: u32, radius: f32, tint: Rgba, covers: &[Pixels]) -> Pixels {
    let (w, h) = (width as f32, height as f32);
    let mut px = Pixels::new(width, height);
    paint(
        &mut px,
        |x, y| round_box(x, y, w / 2.0, h / 2.0, w / 2.0, h / 2.0, 0.0, 0.0),
        |_, y| tint.mix(BASE, y / h),
        0.0,
    );
    // Tall 3:4 covers, half the card wide, fanned around the upper middle.
    let (tw, th) = (0.5 * w, 0.5 * w * 4.0 / 3.0);
    let places: &[(f32, f32, f32)] = match covers.len() {
        0 => &[],
        1 => &[(0.0, 0.42, 0.0)],
        2 => &[(-0.16, 0.44, -8.0), (0.16, 0.42, 7.0)],
        _ => &[(-0.22, 0.45, -11.0), (0.22, 0.45, 10.0), (0.0, 0.41, 0.0)],
    };
    for (cover, (dx, y, deg)) in covers.iter().zip(places) {
        let thumb = cover_card(cover, tw.round() as u32, th.round() as u32, tw * 0.08, false);
        blit_turned(&mut px, &thumb, w / 2.0 + dx * w, y * h, tw, th, deg.to_radians());
    }
    darken_bottom(&mut px);
    px.mask(|x, y| (0.5 - round_box(x, y, w / 2.0, h / 2.0, w / 2.0, h / 2.0, radius, 0.0)).clamp(0.0, 1.0));
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: Rgba) -> Pixels {
        let mut p = Pixels::new(w, h);
        for y in 0..h {
            for x in 0..w {
                p.set(x, y, c);
            }
        }
        p
    }

    #[test]
    fn blends_over() {
        let mut p = Pixels::new(1, 1);
        p.blend(0, 0, rgb(0xff0000), 0.5);
        assert_eq!(p.rgba, [255, 0, 0, 128]);
        p.blend(0, 0, rgb(0x0000ff), 1.0);
        assert_eq!(p.rgba, [0, 0, 255, 255]);
        let mut q = solid(1, 1, WHITE);
        q.blend(0, 0, BLACK, 0.25);
        assert_eq!(q.rgba, [191, 191, 191, 255]);
    }

    #[test]
    fn distances() {
        assert_eq!(circle(3.0, 4.0, 0.0, 0.0, 5.0), 0.0);
        assert!(round_box(0.0, 0.0, 0.0, 0.0, 10.0, 5.0, 2.0, 0.0) < 0.0);
        assert!((round_box(10.0, 0.0, 0.0, 0.0, 10.0, 5.0, 2.0, 0.0)).abs() < 1e-4);
        let turned = round_box(0.0, 9.0, 0.0, 0.0, 10.0, 2.0, 0.0, std::f32::consts::FRAC_PI_2);
        assert!(turned < 0.0, "a wide box turned upright covers points above and below");
        assert!(ring(7.0, 0.0, 0.0, 0.0, 5.0, 9.0) < 0.0 && ring(2.0, 0.0, 0.0, 0.0, 5.0, 9.0) > 0.0);
        assert!((capsule(5.0, 3.0, 0.0, 0.0, 10.0, 0.0, 1.0) - 2.0).abs() < 1e-4);
    }

    #[test]
    fn tiles_are_rounded_squares_with_white_icons() {
        for icon in [Icon::Shelf, Icon::Recent, Icon::Settings] {
            let t = tile(icon, 200, rgb(0x4aa3f5), rgb(0x1f5aa8));
            assert_eq!((t.width, t.height), (200, 200));
            assert_eq!(t.get(0, 0).3, 0.0, "{icon:?}: corners are cut");
            assert_eq!(t.get(100, 4).3, 1.0, "{icon:?}: edges are solid");
            let white = (0..200 * 200).filter(|i| t.rgba[i * 4] > 250 && t.rgba[i * 4 + 2] > 250).count();
            assert!(white > 1500, "{icon:?} draws a white icon ({white} pixels)");
        }
        let clock = tile(Icon::Recent, 200, rgb(0xffb25a), rgb(0xe0663a));
        assert!(clock.get(100, 100).0 > 0.95 && clock.get(100, 100).1 > 0.95, "the hands meet in the middle");
        let gear = tile(Icon::Settings, 200, rgb(0x8a93a6), rgb(0x454b5a));
        assert!(gear.get(100, 100).2 > 0.95, "the axle is white");
        assert!(gear.get(100 + 15, 100).2 < 0.9, "the gear has a hole around the axle");
    }

    #[test]
    fn crops_covers_into_cards() {
        let mut cover = solid(100, 200, rgb(0x5b8def));
        for y in 75..125 {
            for x in 0..100 {
                cover.set(x, y, rgb(0xff0000));
            }
        }
        let card = cover_card(&cover, 120, 60, 10.0, true);
        assert_eq!((card.width, card.height), (120, 60));
        assert_eq!(card.get(0, 0).3, 0.0);
        assert_eq!(card.get(60, 10).3, 1.0);
        assert!(card.get(60, 5).0 > 0.95, "a tall cover on a wide card is centred");
        assert!(card.get(60, 58).0 < card.get(60, 5).0 * 0.5, "the bottom is darkened for the title");
        let plain = cover_card(&cover, 120, 60, 10.0, false);
        assert!(plain.get(60, 58).0 > 0.9);
        let mut portrait = solid(100, 140, rgb(0x5b8def));
        for y in 0..10 {
            for x in 0..100 {
                portrait.set(x, y, rgb(0xff0000));
            }
        }
        let square = cover_card(&portrait, 100, 100, 10.0, false);
        assert!(square.get(50, 3).0 > 0.95, "a cover cut a little keeps its top");
    }

    #[test]
    fn fans_book_covers_on_folder_cards() {
        let empty = folder_card(200, 267, 16.0, rgb(0x3a4a6b), &[]);
        let covers = [solid(40, 30, rgb(0xff0000)), solid(40, 30, rgb(0x00ff00)), solid(40, 30, rgb(0xffffff))];
        let full = folder_card(200, 267, 16.0, rgb(0x3a4a6b), &covers);
        assert_eq!(full.get(0, 0).3, 0.0);
        let top = full.get(100, 110);
        assert!(top.0 > 0.95 && top.1 > 0.95 && top.2 > 0.95, "the third cover lies on top in the middle");
        assert!(full.get(18, 120).0 > 0.9 && full.get(18, 120).1 < 0.2, "the first is on the left");
        assert_eq!(empty.get(40, 64).3, 1.0);
        assert!(empty.get(40, 64).0 < 0.4);
        let shade = shadow(20, 10, 4.0, 6.0);
        assert_eq!((shade.width, shade.height), (44, 34));
        assert!(shade.get(22, 17).3 > 0.9 && shade.get(0, 0).3 < 0.05);
    }

    #[test]
    fn keeps_each_books_shape() {
        let wide = cover_fit(&solid(400, 300, rgb(0xff0000)), 200, 267, 8.0);
        assert_eq!((wide.width, wide.height), (200, 150));
        let tall = cover_fit(&solid(300, 600, rgb(0xff0000)), 200, 267, 8.0);
        assert_eq!((tall.width, tall.height), (134, 267));
        let covers = [solid(40, 30, rgb(0xff0000)), solid(30, 60, rgb(0x00ff00)), solid(30, 40, rgb(0xffffff))];
        let shelf = fan(200, 267, &covers);
        assert_eq!(shelf.get(100, 5).3, 0.0, "no card behind the books");
        let front = shelf.get(100, 200);
        assert!(front.0 > 0.95 && front.1 > 0.95 && front.2 > 0.95, "the third book sits alone on the second row");
    }
}
