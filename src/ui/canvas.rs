//! Adapted from Emulation Center (https://github.com/gizlet/emulation-center)
//! and rayui (https://github.com/gizlet/rayui), Copyright (c) 2026 gizlet,
//! under the MIT License; see NOTICE.md.
//!
//! Responsive drawing in logical units (640×480 minimum on handhelds, expanding
//! edge-to-edge on wider/taller desktop windows) with a procedural 128×128
//! `ShapeAtlas` and dual-track GLSL 330 / GLES 300 es SDF shaders so 2D UI
//! primitives batch into a single `RL_QUADS` stream inside Mali-G31's vertex
//! budget.
// Drawing takes a position, a size and colours.
#![allow(clippy::too_many_arguments)]

use super::profile;
use super::text::{Face, Text};
use raylib_sys::{self as ffi, Color, Rectangle, Vector2};
use std::cell::RefCell;

/// Baseline logical size on 4:3 handhelds (R36S 640×480, R36MAX2 1024×768).
pub const W: f32 = 640.0;
pub const H: f32 = 480.0;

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
pub const WHITE: Color = rgb(0xffffff);
pub const BLACK: Color = rgb(0x000000);
pub const CLEAR: Color = Color { r: 0, g: 0, b: 0, a: 0 };

// Procedural 256×256 shape atlas layout (4 quadrants of 128×128):
// - (0, 0): crisp antialiased disc centered at (64, 64), R = 58; center texel
//           at WHITE_UV is solid white and reused for rects, lines, triangles.
// - (1, 0): soft drop shadow disc centered at (192, 64), fade 28..60 (9-slice).
// - (0, 1): radial glow centered at (64, 192), fade 0..60.
const ATLAS_SIZE: usize = 256;
const ATLAS_F: f32 = ATLAS_SIZE as f32;
const DISC_C: f32 = 64.0;
const DISC_R: f32 = 58.0;
const DISC_SPAN: f32 = 61.0;
const WHITE_UV: f32 = DISC_C / ATLAS_F;

const ARC_FS_330: &std::ffi::CStr = c"#version 330
in vec2 fragTexCoord;
in vec4 fragColor;
uniform vec4 uArc;
uniform vec4 uDir;
out vec4 finalColor;
void main() {
    float rPx = uArc.x;
    float halfW = uArc.y;
    float full = uArc.z;
    float roundCap = uArc.w;
    vec2 p = fragTexCoord;
    float dist;
    if (full > 0.5) {
        dist = abs(length(p) - 1.0) * rPx;
    } else {
        vec2 q = vec2(p.x * uDir.x + p.y * uDir.y, abs(-p.x * uDir.y + p.y * uDir.x));
        float ca = uDir.z;
        float sa = uDir.w;
        if (sa * q.x > ca * q.y) {
            dist = abs(length(q) - 1.0) * rPx;
        } else if (roundCap > 0.5) {
            dist = length(q - vec2(ca, sa)) * rPx;
        } else {
            float radial = abs(length(q) - 1.0);
            float ang = max(0.0, ca * q.y - sa * q.x);
            dist = max(radial, ang) * rPx;
        }
    }
    float cov = clamp(halfW + 0.5 - dist, 0.0, 1.0);
    if (cov <= 0.0) discard;
    finalColor = vec4(fragColor.rgb, fragColor.a * cov);
}
";

const ARC_FS_ES300: &std::ffi::CStr = c"#version 300 es
precision highp float;
in vec2 fragTexCoord;
in vec4 fragColor;
uniform vec4 uArc;
uniform vec4 uDir;
out vec4 finalColor;
void main() {
    float rPx = uArc.x;
    float halfW = uArc.y;
    float full = uArc.z;
    float roundCap = uArc.w;
    vec2 p = fragTexCoord;
    float dist;
    if (full > 0.5) {
        dist = abs(length(p) - 1.0) * rPx;
    } else {
        vec2 q = vec2(p.x * uDir.x + p.y * uDir.y, abs(-p.x * uDir.y + p.y * uDir.x));
        float ca = uDir.z;
        float sa = uDir.w;
        if (sa * q.x > ca * q.y) {
            dist = abs(length(q) - 1.0) * rPx;
        } else if (roundCap > 0.5) {
            dist = length(q - vec2(ca, sa)) * rPx;
        } else {
            float radial = abs(length(q) - 1.0);
            float ang = max(0.0, ca * q.y - sa * q.x);
            dist = max(radial, ang) * rPx;
        }
    }
    float cov = clamp(halfW + 0.5 - dist, 0.0, 1.0);
    if (cov <= 0.0) discard;
    finalColor = vec4(fragColor.rgb, fragColor.a * cov);
}
";

const OUTLINE_FS_330: &std::ffi::CStr = c"#version 330
in vec2 fragTexCoord;
in vec4 fragColor;
uniform vec4 uBox;
out vec4 finalColor;
void main() {
    vec2 q = abs(fragTexCoord) - (uBox.xy - uBox.z);
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - uBox.z;
    float edge = max(d, -d - uBox.w);
    float cov = clamp(0.5 - edge, 0.0, 1.0);
    if (cov <= 0.0) discard;
    finalColor = vec4(fragColor.rgb, fragColor.a * cov);
}
";

const OUTLINE_FS_ES300: &std::ffi::CStr = c"#version 300 es
precision highp float;
in vec2 fragTexCoord;
in vec4 fragColor;
uniform vec4 uBox;
out vec4 finalColor;
void main() {
    vec2 q = abs(fragTexCoord) - (uBox.xy - uBox.z);
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - uBox.z;
    float edge = max(d, -d - uBox.w);
    float cov = clamp(0.5 - edge, 0.0, 1.0);
    if (cov <= 0.0) discard;
    finalColor = vec4(fragColor.rgb, fragColor.a * cov);
}
";

struct ArcShader {
    shader: ffi::Shader,
    loc_arc: i32,
    loc_dir: i32,
}

struct OutlineShader {
    shader: ffi::Shader,
    loc_box: i32,
}

struct Gfx {
    atlas: ffi::Texture2D,
    arc: Option<ArcShader>,
    outline: Option<OutlineShader>,
    active_clip: Option<(i32, i32, i32, i32)>,
}

fn shape_atlas_pixels() -> Vec<Color> {
    let mut pixels = vec![Color { r: 255, g: 255, b: 255, a: 0 }; ATLAS_SIZE * ATLAS_SIZE];
    for py in 0..ATLAS_SIZE {
        let row = py * ATLAS_SIZE;
        let fy = py as f32 + 0.5;
        for px in 0..ATLAS_SIZE {
            let fx = px as f32 + 0.5;
            let cov = if px < 128 && py < 128 {
                let d = (fx - DISC_C).hypot(fy - DISC_C) - DISC_R;
                (0.5 - d).clamp(0.0, 1.0)
            } else if px >= 128 && py < 128 {
                let d = (fx - 192.0).hypot(fy - 64.0);
                let t = ((d - 28.0) / 32.0).clamp(0.0, 1.0);
                (1.0 - t) * (1.0 - t)
            } else if px < 128 && py >= 128 {
                let t = ((fx - 64.0).hypot(fy - 192.0) / 60.0).clamp(0.0, 1.0);
                1.0 - t
            } else {
                0.0
            };
            pixels[row + px].a = (cov * 255.0).round() as u8;
        }
    }
    pixels
}

fn load_shader(fs_330: &std::ffi::CStr, fs_es300: &std::ffi::CStr) -> Option<ffi::Shader> {
    let src = match unsafe { ffi::rlGetVersion() } as u32 {
        v if v == ffi::rlGlVersion::RL_OPENGL_33 as u32 || v == ffi::rlGlVersion::RL_OPENGL_43 as u32 => fs_330,
        v if v == ffi::rlGlVersion::RL_OPENGL_ES_30 as u32 => fs_es300,
        _ => return None,
    };
    unsafe {
        let s = ffi::LoadShaderFromMemory(std::ptr::null(), src.as_ptr());
        let def = ffi::rlGetShaderIdDefault();
        if s.id == 0 || s.id == def {
            None
        } else {
            Some(s)
        }
    }
}

impl Gfx {
    fn init() -> Option<Gfx> {
        if !unsafe { ffi::IsWindowReady() } {
            return None;
        }
        let mut pixels = shape_atlas_pixels();
        let image = ffi::Image {
            data: pixels.as_mut_ptr().cast(),
            width: ATLAS_SIZE as i32,
            height: ATLAS_SIZE as i32,
            mipmaps: 1,
            format: ffi::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
        };
        let atlas = unsafe {
            let tex = ffi::LoadTextureFromImage(image);
            if tex.id != 0 {
                ffi::SetTextureFilter(tex, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32);
                ffi::SetTextureWrap(tex, ffi::TextureWrap::TEXTURE_WRAP_CLAMP as i32);
            }
            tex
        };
        let arc = load_shader(ARC_FS_330, ARC_FS_ES300).and_then(|shader| unsafe {
            let loc_arc = ffi::GetShaderLocation(shader, c"uArc".as_ptr());
            let loc_dir = ffi::GetShaderLocation(shader, c"uDir".as_ptr());
            if loc_arc < 0 || loc_dir < 0 {
                ffi::UnloadShader(shader);
                None
            } else {
                Some(ArcShader { shader, loc_arc, loc_dir })
            }
        });
        let outline = load_shader(OUTLINE_FS_330, OUTLINE_FS_ES300).and_then(|shader| unsafe {
            let loc_box = ffi::GetShaderLocation(shader, c"uBox".as_ptr());
            if loc_box < 0 {
                ffi::UnloadShader(shader);
                None
            } else {
                Some(OutlineShader { shader, loc_box })
            }
        });
        Some(Gfx { atlas, arc, outline, active_clip: None })
    }

    fn unload(&mut self) {
        unsafe {
            let def = ffi::rlGetShaderIdDefault();
            if let Some(a) = self.arc.take() {
                if a.shader.id != 0 && a.shader.id != def {
                    ffi::UnloadShader(a.shader);
                }
            }
            if let Some(o) = self.outline.take() {
                if o.shader.id != 0 && o.shader.id != def {
                    ffi::UnloadShader(o.shader);
                }
            }
            if self.atlas.id != 0 {
                ffi::UnloadTexture(self.atlas);
                self.atlas.id = 0;
            }
        }
    }
}

thread_local! {
    static GFX: RefCell<Option<Gfx>> = const { RefCell::new(None) };
}

fn with_gfx<R>(f: impl FnOnce(&mut Gfx) -> R) -> Option<R> {
    GFX.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Gfx::init();
        }
        slot.as_mut().map(f)
    })
}

/// Releases cached GPU resources (shape atlas and SDF shaders) before closing
/// the raylib window.
pub fn shutdown() {
    GFX.with(|slot| {
        if let Some(mut gfx) = slot.borrow_mut().take() {
            gfx.unload();
        }
    });
}

#[inline]
unsafe fn emit_quad(x0: f32, y0: f32, x1: f32, y1: f32, u0: f32, v0: f32, u1: f32, v1: f32) {
    ffi::rlTexCoord2f(u0, v0);
    ffi::rlVertex2f(x0, y0);
    ffi::rlTexCoord2f(u0, v1);
    ffi::rlVertex2f(x0, y1);
    ffi::rlTexCoord2f(u1, v1);
    ffi::rlVertex2f(x1, y1);
    ffi::rlTexCoord2f(u1, v0);
    ffi::rlVertex2f(x1, y0);
}

fn segments(radius_px: f32) -> i32 {
    // Keep >= 4: raylib treats segments < 4 as auto-tessellation (12-20+ segs).
    ((radius_px * 0.25).ceil() as i32).clamp(4, 6)
}

/// An arc/ring specification for [`Canvas::draw_rings`], allowing many rings
/// (such as download badges in a list) to share a single SDF shader pass.
#[derive(Clone, Copy)]
pub struct RingSpec {
    pub cx: f32,
    pub cy: f32,
    pub inner: f32,
    pub outer: f32,
    pub start: f32,
    pub end: f32,
    pub color: Color,
    pub round_caps: bool,
}

/// Responsive logical canvas filling the entire screen or window.
///
/// On 4:3 panels (640×480 R36S, 1024×768 R36MAX2), `w = 640`, `h = 480`.
/// Wider or taller desktop windows expand `w` or `h` edge-to-edge without
/// letterboxing.
#[derive(Clone, Copy)]
pub struct Canvas {
    scale: f32,
    dpi: f32,
    w: f32,
    h: f32,
    ox: f32,
    oy: f32,
}

impl Canvas {
    pub fn now() -> Canvas {
        let (sw, sh) = unsafe { (ffi::GetScreenWidth().max(1) as f32, ffi::GetScreenHeight().max(1) as f32) };
        let dpi = if cfg!(feature = "gizlet-os") {
            1.0
        } else {
            let rw = unsafe { ffi::GetRenderWidth().max(1) as f32 };
            (rw / sw).clamp(1.0, 4.0)
        };
        let scale = (sw / W).min(sh / H).max(0.25);
        Canvas { scale, dpi, w: sw / scale, h: sh / scale, ox: 0.0, oy: 0.0 }
    }

    #[allow(dead_code)]
    pub fn scale(&self) -> f32 {
        self.scale
    }

    #[allow(dead_code)]
    pub fn dpi(&self) -> f32 {
        self.dpi
    }

    /// Physical pixels per logical unit (accounts for Retina / HiDPI scaling).
    pub fn px_scale(&self) -> f32 {
        self.scale * self.dpi
    }

    /// Logical width of the current viewport (>= 640).
    pub fn w(&self) -> f32 {
        self.w
    }

    /// Logical height of the current viewport (>= 480).
    pub fn h(&self) -> f32 {
        self.h
    }

    /// Centered horizontal frame `(x, width)` clamped to `max_w` with at least
    /// `margin` on each side, for readable lists/menus on wide desktop windows.
    pub fn column(&self, max_w: f32, margin: f32) -> (f32, f32) {
        let width = (self.w - 2.0 * margin).min(max_w).max(200.0);
        ((self.w - width) / 2.0, width)
    }

    /// A canvas drawing into an off-screen target of logical size `w`×`h` at
    /// `scale` pixels per logical unit, with the origin at its top left.
    pub fn for_target(w: f32, h: f32, scale: f32) -> Canvas {
        Canvas { scale, dpi: 1.0, w, h, ox: 0.0, oy: 0.0 }
    }

    /// This canvas zoomed by `k` about the logical point (cx, cy), and moved
    /// down by `dy`, for screens moving in and out.
    pub fn zoomed(&self, k: f32, cx: f32, cy: f32, dy: f32) -> Canvas {
        let scale = self.scale * k;
        Canvas {
            scale,
            dpi: self.dpi,
            w: self.w,
            h: self.h,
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
        if w <= 0.0 || h <= 0.0 || (top.a == 0 && bottom.a == 0) {
            return;
        }
        let r = self.rect(x, y, w, h);
        let drawn = with_gfx(|g| {
            if g.atlas.id == 0 {
                return false;
            }
            unsafe {
                ffi::rlSetTexture(g.atlas.id);
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlTexCoord2f(WHITE_UV, WHITE_UV);
                ffi::rlColor4ub(top.r, top.g, top.b, top.a);
                ffi::rlVertex2f(r.x, r.y);
                ffi::rlColor4ub(bottom.r, bottom.g, bottom.b, bottom.a);
                ffi::rlVertex2f(r.x, r.y + r.height);
                ffi::rlVertex2f(r.x + r.width, r.y + r.height);
                ffi::rlColor4ub(top.r, top.g, top.b, top.a);
                ffi::rlVertex2f(r.x + r.width, r.y);
                ffi::rlEnd();
                ffi::rlSetTexture(0);
            }
            true
        })
        .unwrap_or(false);
        if !drawn {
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
    }

    /// A round glow from `inner` at (cx, cy) to `outer` at radius `r`.
    /// Large radii (> 200 px) use an untextured 16-segment RL_QUADS fan so
    /// Mali-G31 does zero texture sampling over full-screen glows.
    pub fn circle_gradient(&self, cx: f32, cy: f32, r: f32, inner: Color, outer: Color) {
        if r <= 0.0 || (inner.a == 0 && outer.a == 0) {
            return;
        }
        let p = self.v(cx, cy);
        let rp = r * self.scale;
        if rp > 200.0 {
            const SEGS: usize = 16;
            unsafe {
                ffi::rlSetTexture(ffi::rlGetTextureIdDefault());
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlTexCoord2f(0.0, 0.0);
                for i in 0..SEGS {
                    let a0 = std::f32::consts::TAU * i as f32 / SEGS as f32;
                    let a1 = std::f32::consts::TAU * (i + 1) as f32 / SEGS as f32;
                    ffi::rlColor4ub(inner.r, inner.g, inner.b, inner.a);
                    ffi::rlVertex2f(p.x, p.y);
                    ffi::rlVertex2f(p.x, p.y);
                    ffi::rlColor4ub(outer.r, outer.g, outer.b, outer.a);
                    ffi::rlVertex2f(p.x + a1.cos() * rp, p.y + a1.sin() * rp);
                    ffi::rlVertex2f(p.x + a0.cos() * rp, p.y + a0.sin() * rp);
                }
                ffi::rlEnd();
                ffi::rlSetTexture(0);
            }
            return;
        }
        if outer.a == 0 {
            let drawn = with_gfx(|g| {
                if g.atlas.id == 0 {
                    return false;
                }
                unsafe {
                    ffi::rlSetTexture(g.atlas.id);
                    ffi::rlBegin(ffi::RL_QUADS as i32);
                    ffi::rlNormal3f(0.0, 0.0, 1.0);
                    ffi::rlColor4ub(inner.r, inner.g, inner.b, inner.a);
                    emit_quad(
                        p.x - rp,
                        p.y - rp,
                        p.x + rp,
                        p.y + rp,
                        4.0 / ATLAS_F,
                        132.0 / ATLAS_F,
                        124.0 / ATLAS_F,
                        252.0 / ATLAS_F,
                    );
                    ffi::rlEnd();
                    ffi::rlSetTexture(0);
                }
                true
            })
            .unwrap_or(false);
            if drawn {
                return;
            }
        }
        unsafe { ffi::DrawCircleGradient(p, rp, inner, outer) };
    }

    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, round: f32, color: Color) {
        if w <= 0.0 || h <= 0.0 || color.a == 0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        let rad = (round * self.scale).min(r.width * 0.5).min(r.height * 0.5);
        if rad <= 1.5 {
            let drawn = with_gfx(|g| {
                if g.atlas.id == 0 {
                    return false;
                }
                unsafe {
                    ffi::rlSetTexture(g.atlas.id);
                    ffi::rlBegin(ffi::RL_QUADS as i32);
                    ffi::rlNormal3f(0.0, 0.0, 1.0);
                    ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                    emit_quad(r.x, r.y, r.x + r.width, r.y + r.height, WHITE_UV, WHITE_UV, WHITE_UV, WHITE_UV);
                    ffi::rlEnd();
                    ffi::rlSetTexture(0);
                }
                true
            })
            .unwrap_or(false);
            if !drawn {
                unsafe { ffi::DrawRectangleRec(r, color) };
            }
            return;
        }
        if rad <= 84.0 {
            let drawn = with_gfx(|g| {
                if g.atlas.id == 0 {
                    return false;
                }
                // 7-quad rounded rect in a single ShapeAtlas batch (28 verts).
                let pad = rad * ((DISC_SPAN - DISC_R) / DISC_R);
                let u0 = (DISC_C - DISC_SPAN) / ATLAS_F;
                let u1 = (DISC_C + DISC_SPAN) / ATLAS_F;
                let (x0, x1, x2, x3) = (r.x - pad, r.x + rad, r.x + r.width - rad, r.x + r.width + pad);
                let (y0, y1, y2, y3) = (r.y - pad, r.y + rad, r.y + r.height - rad, r.y + r.height + pad);
                unsafe {
                    ffi::rlSetTexture(g.atlas.id);
                    ffi::rlBegin(ffi::RL_QUADS as i32);
                    ffi::rlNormal3f(0.0, 0.0, 1.0);
                    ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                    emit_quad(x0, y0, x1, y1, u0, u0, WHITE_UV, WHITE_UV);
                    if x2 > x1 + 0.01 {
                        emit_quad(x1, y0, x2, y1, WHITE_UV, u0, WHITE_UV, WHITE_UV);
                    }
                    emit_quad(x2, y0, x3, y1, WHITE_UV, u0, u1, WHITE_UV);
                    if y2 > y1 + 0.01 {
                        emit_quad(r.x, y1, r.x + r.width, y2, WHITE_UV, WHITE_UV, WHITE_UV, WHITE_UV);
                    }
                    emit_quad(x0, y2, x1, y3, u0, WHITE_UV, WHITE_UV, u1);
                    if x2 > x1 + 0.01 {
                        emit_quad(x1, y2, x2, y3, WHITE_UV, WHITE_UV, WHITE_UV, u1);
                    }
                    emit_quad(x2, y2, x3, y3, WHITE_UV, WHITE_UV, u1, u1);
                    ffi::rlEnd();
                    ffi::rlSetTexture(0);
                }
                true
            })
            .unwrap_or(false);
            if drawn {
                return;
            }
        }
        unsafe {
            let roundness = (2.0 * round / w.min(h)).min(1.0);
            ffi::DrawRectangleRounded(r, roundness, segments(round * self.scale), color);
        }
    }

    /// A soft drop shadow from the ShapeAtlas blurred disc tile (8 hollow
    /// 9-slice quads = 32 verts, zero CPU rasterization, zero texture leaks).
    pub fn shadow(&self, x: f32, y: f32, w: f32, h: f32, round: f32, drop: f32, strength: f32) {
        if w <= 0.0 || h <= 0.0 || strength <= 0.0 {
            return;
        }
        let c = alpha(BLACK, (strength * 0.62).min(1.0));
        if c.a == 0 {
            return;
        }
        let spread = 18.0;
        let r = self.rect(x - spread, y - spread + drop * 0.7, w + 2.0 * spread, h + 2.0 * spread);
        let corner = ((round + spread) * self.scale).min(r.width * 0.5).min(r.height * 0.5);
        with_gfx(|g| {
            if g.atlas.id == 0 {
                return;
            }
            let xs = [r.x, r.x + corner, r.x + r.width - corner, r.x + r.width];
            let ys = [r.y, r.y + corner, r.y + r.height - corner, r.y + r.height];
            let us = [132.0 / ATLAS_F, 192.0 / ATLAS_F, 192.0 / ATLAS_F, 252.0 / ATLAS_F];
            let vs = [4.0 / ATLAS_F, 64.0 / ATLAS_F, 64.0 / ATLAS_F, 124.0 / ATLAS_F];
            unsafe {
                ffi::rlSetTexture(g.atlas.id);
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlColor4ub(c.r, c.g, c.b, c.a);
                for iy in 0..3 {
                    let (y0, y1) = (ys[iy], ys[iy + 1]);
                    if y1 <= y0 + 0.01 {
                        continue;
                    }
                    for ix in 0..3 {
                        if ix == 1 && iy == 1 {
                            continue;
                        }
                        let (x0, x1) = (xs[ix], xs[ix + 1]);
                        if x1 <= x0 + 0.01 {
                            continue;
                        }
                        emit_quad(x0, y0, x1, y1, us[ix], vs[iy], us[ix + 1], vs[iy + 1]);
                    }
                }
                ffi::rlEnd();
                ffi::rlSetTexture(0);
            }
        });
    }

    /// A crisp antialiased rounded-rectangle outline inside `(x, y, w, h)` of
    /// stroke thickness `thick` (4 verts via SDF shader, with ShapeAtlas quad
    /// fallback).
    pub fn outline(&self, x: f32, y: f32, w: f32, h: f32, round: f32, thick: f32, color: Color) {
        if color.a == 0 || w <= thick || h <= thick || thick <= 0.0 {
            return;
        }
        let r = self.rect(x, y, w, h);
        let px_scale = self.dpi;
        let hw = r.width * 0.5;
        let hh = r.height * 0.5;
        let rad = (round * self.scale).min(hw).min(hh);
        let tp = (thick * self.scale).max(1.0);
        let used_shader = with_gfx(|g| {
            let Some(sh) = &g.outline else { return false };
            let pad = 2.0 / px_scale;
            let ubox = [hw * px_scale, hh * px_scale, rad * px_scale, tp * px_scale];
            let (cx, cy) = (r.x + hw, r.y + hh);
            let (ux, uy) = ((hw + pad) * px_scale, (hh + pad) * px_scale);
            profile::note_flush();
            unsafe {
                ffi::BeginShaderMode(sh.shader);
                ffi::SetShaderValue(
                    sh.shader,
                    sh.loc_box,
                    ubox.as_ptr().cast(),
                    ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC4 as i32,
                );
                ffi::rlSetTexture(ffi::rlGetTextureIdDefault());
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                emit_quad(cx - hw - pad, cy - hh - pad, cx + hw + pad, cy + hh + pad, -ux, -uy, ux, uy);
                ffi::rlEnd();
                ffi::rlSetTexture(0);
                profile::note_flush();
                ffi::EndShaderMode();
            }
            true
        })
        .unwrap_or(false);
        if used_shader {
            return;
        }
        let roundness = (2.0 * round / w.min(h)).min(1.0);
        unsafe {
            ffi::DrawRectangleRoundedLinesEx(r, roundness, segments(round * self.scale), tp, color);
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, color: Color) {
        if color.a == 0 || r <= 0.0 {
            return;
        }
        let center = self.v(cx, cy);
        let rp = r * self.scale;
        if rp <= 128.0 {
            let drawn = with_gfx(|g| {
                if g.atlas.id == 0 {
                    return false;
                }
                let e = rp * (DISC_SPAN / DISC_R);
                let u0 = (DISC_C - DISC_SPAN) / ATLAS_F;
                let u1 = (DISC_C + DISC_SPAN) / ATLAS_F;
                unsafe {
                    ffi::rlSetTexture(g.atlas.id);
                    ffi::rlBegin(ffi::RL_QUADS as i32);
                    ffi::rlNormal3f(0.0, 0.0, 1.0);
                    ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                    emit_quad(center.x - e, center.y - e, center.x + e, center.y + e, u0, u0, u1, u1);
                    ffi::rlEnd();
                    ffi::rlSetTexture(0);
                }
                true
            })
            .unwrap_or(false);
            if drawn {
                return;
            }
        }
        let segs = (rp * 0.16).clamp(24.0, 48.0) as i32;
        unsafe { ffi::DrawCircleSector(center, rp, 0.0, 360.0, segs, color) };
    }

    /// An arc between angles in degrees, 0° pointing right and growing clockwise.
    pub fn ring(&self, cx: f32, cy: f32, inner: f32, outer: f32, start: f32, end: f32, color: Color) {
        self.ring_inner(cx, cy, inner, outer, start, end, color, false);
    }

    /// Like [`Canvas::ring`], with smooth antialiased rounded end caps.
    pub fn ring_capped(&self, cx: f32, cy: f32, inner: f32, outer: f32, start: f32, end: f32, color: Color) {
        self.ring_inner(cx, cy, inner, outer, start, end, color, true);
    }

    /// Draws many rings/arcs in a single `BeginShaderMode(arc)` pass, grouping
    /// identical `(uArc, uDir)` uniform configurations into one `RL_QUADS` draw
    /// call so downloading lists stay well inside the KMS render batch budget.
    pub fn draw_rings(&self, rings: &[RingSpec]) {
        if rings.is_empty() {
            return;
        }
        struct Prepared {
            key: ([u32; 4], [u32; 4]),
            u_arc: [f32; 4],
            u_dir: [f32; 4],
            cx: f32,
            cy: f32,
            extent: f32,
            u_ext: f32,
            color: Color,
        }
        let px_scale = self.dpi;
        let mut items: Vec<Prepared> = Vec::with_capacity(rings.len());
        for ring in rings {
            let sweep = (ring.end - ring.start).abs();
            if ring.color.a == 0 || sweep < 1e-4 || ring.outer <= ring.inner {
                continue;
            }
            let center = self.v(ring.cx, ring.cy);
            let ri = ring.inner.max(0.0) * self.scale;
            let ro = ring.outer.max(0.0) * self.scale;
            let mid_r = 0.5 * (ri + ro);
            let half_w = 0.5 * (ro - ri);
            let full = sweep >= 359.9;
            let a0 = ring.start.min(ring.end).to_radians();
            let a1 = ring.start.max(ring.end).to_radians();
            let mid_ang = if full { 0.0 } else { 0.5 * (a0 + a1) };
            let half_sw = if full { std::f32::consts::PI } else { (0.5 * (a1 - a0)).min(std::f32::consts::PI) };
            // Quantize angles/radii slightly so identical rows share one uniform group.
            let q = |v: f32| (v * 1000.0).round() * 0.001;
            let u_arc = [
                q(mid_r * px_scale),
                q(half_w * px_scale),
                if full { 1.0 } else { 0.0 },
                if ring.round_caps && !full { 1.0 } else { 0.0 },
            ];
            let u_dir = if full {
                [1.0, 0.0, -1.0, 0.0]
            } else {
                [q(mid_ang.cos()), q(mid_ang.sin()), q(half_sw.cos()), q(half_sw.sin())]
            };
            let extent = ro + 2.0 / px_scale;
            let u_ext = extent / mid_r.max(1e-4);
            items.push(Prepared {
                key: (u_arc.map(f32::to_bits), u_dir.map(f32::to_bits)),
                u_arc,
                u_dir,
                cx: center.x,
                cy: center.y,
                extent,
                u_ext,
                color: ring.color,
            });
        }
        if items.is_empty() {
            return;
        }
        // Group identical uniform configurations together while preserving full-ring
        // track order before progress arcs (full=1.0 sorts after or we sort by key).
        // Sort full rings first so tracks always draw beneath active progress arcs.
        items.sort_by_key(|it| (it.u_arc[2] < 0.5, it.key));

        let used_shader = with_gfx(|g| {
            let Some(sh) = &g.arc else { return false };
            profile::note_flush();
            unsafe {
                ffi::BeginShaderMode(sh.shader);
                let mut active_key: Option<([u32; 4], [u32; 4])> = None;
                let mut open = false;
                for it in &items {
                    if active_key != Some(it.key) {
                        if open {
                            ffi::rlEnd();
                            ffi::rlSetTexture(0);
                            profile::note_flush();
                            ffi::rlDrawRenderBatchActive();
                        }
                        ffi::SetShaderValue(
                            sh.shader,
                            sh.loc_arc,
                            it.u_arc.as_ptr().cast(),
                            ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC4 as i32,
                        );
                        ffi::SetShaderValue(
                            sh.shader,
                            sh.loc_dir,
                            it.u_dir.as_ptr().cast(),
                            ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC4 as i32,
                        );
                        ffi::rlSetTexture(ffi::rlGetTextureIdDefault());
                        ffi::rlBegin(ffi::RL_QUADS as i32);
                        ffi::rlNormal3f(0.0, 0.0, 1.0);
                        active_key = Some(it.key);
                        open = true;
                    }
                    ffi::rlCheckRenderBatchLimit(4);
                    ffi::rlColor4ub(it.color.r, it.color.g, it.color.b, it.color.a);
                    emit_quad(
                        it.cx - it.extent,
                        it.cy - it.extent,
                        it.cx + it.extent,
                        it.cy + it.extent,
                        -it.u_ext,
                        -it.u_ext,
                        it.u_ext,
                        it.u_ext,
                    );
                }
                if open {
                    ffi::rlEnd();
                    ffi::rlSetTexture(0);
                }
                profile::note_flush();
                ffi::EndShaderMode();
            }
            true
        })
        .unwrap_or(false);
        if used_shader {
            return;
        }
        for ring in rings {
            self.ring_inner(
                ring.cx,
                ring.cy,
                ring.inner,
                ring.outer,
                ring.start,
                ring.end,
                ring.color,
                ring.round_caps,
            );
        }
    }

    fn ring_inner(
        &self,
        cx: f32,
        cy: f32,
        inner: f32,
        outer: f32,
        start: f32,
        end: f32,
        color: Color,
        round_caps: bool,
    ) {
        let sweep = (end - start).abs();
        if color.a == 0 || sweep < 1e-4 || outer <= inner {
            return;
        }
        let center = self.v(cx, cy);
        let ri = inner.max(0.0) * self.scale;
        let ro = outer.max(0.0) * self.scale;
        let mid_r = 0.5 * (ri + ro);
        let half_w = 0.5 * (ro - ri);
        let px_scale = self.dpi;
        let used_shader = with_gfx(|g| {
            let Some(sh) = &g.arc else { return false };
            let full = sweep >= 359.9;
            let a0 = start.min(end).to_radians();
            let a1 = start.max(end).to_radians();
            let mid_ang = 0.5 * (a0 + a1);
            let half_sw = (0.5 * (a1 - a0)).min(std::f32::consts::PI);
            let u_arc =
                [mid_r * px_scale, half_w * px_scale, if full { 1.0 } else { 0.0 }, if round_caps { 1.0 } else { 0.0 }];
            let u_dir = [mid_ang.cos(), mid_ang.sin(), half_sw.cos(), half_sw.sin()];
            let extent = ro + 2.0 / px_scale;
            let u_ext = extent / mid_r.max(1e-4);
            profile::note_flush();
            unsafe {
                ffi::BeginShaderMode(sh.shader);
                ffi::SetShaderValue(
                    sh.shader,
                    sh.loc_arc,
                    u_arc.as_ptr().cast(),
                    ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC4 as i32,
                );
                ffi::SetShaderValue(
                    sh.shader,
                    sh.loc_dir,
                    u_dir.as_ptr().cast(),
                    ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC4 as i32,
                );
                ffi::rlSetTexture(ffi::rlGetTextureIdDefault());
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                emit_quad(
                    center.x - extent,
                    center.y - extent,
                    center.x + extent,
                    center.y + extent,
                    -u_ext,
                    -u_ext,
                    u_ext,
                    u_ext,
                );
                ffi::rlEnd();
                ffi::rlSetTexture(0);
                profile::note_flush();
                ffi::EndShaderMode();
            }
            true
        })
        .unwrap_or(false);
        if used_shader {
            return;
        }
        let segs = ((sweep / 15.0).ceil() as usize).clamp(8, 24);
        let drawn = with_gfx(|g| {
            if g.atlas.id == 0 {
                return false;
            }
            let (a_start, a_end) = if start <= end {
                (start.to_radians(), end.to_radians())
            } else {
                (end.to_radians(), start.to_radians())
            };
            let step = (a_end - a_start) / segs as f32;
            let mut c0 = a_start.cos();
            let mut s0 = a_start.sin();
            unsafe {
                ffi::rlSetTexture(g.atlas.id);
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlTexCoord2f(WHITE_UV, WHITE_UV);
                ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                for i in 1..=segs {
                    let a = a_start + step * i as f32;
                    let (c1, s1) = (a.cos(), a.sin());
                    ffi::rlVertex2f(center.x + c0 * ri, center.y + s0 * ri);
                    ffi::rlVertex2f(center.x + c1 * ri, center.y + s1 * ri);
                    ffi::rlVertex2f(center.x + c1 * ro, center.y + s1 * ro);
                    ffi::rlVertex2f(center.x + c0 * ro, center.y + s0 * ro);
                    c0 = c1;
                    s0 = s1;
                }
                ffi::rlEnd();
                ffi::rlSetTexture(0);
            }
            true
        })
        .unwrap_or(false);
        if !drawn {
            unsafe { ffi::DrawRing(center, ri, ro, start, end, segs as i32, color) };
        }
        if round_caps && sweep < 359.9 {
            let mid = (inner + outer) * 0.5;
            let cap_r = (outer - inner) * 0.5;
            for deg in [start, end] {
                let (s, k) = deg.to_radians().sin_cos();
                self.circle(cx + mid * k, cy + mid * s, cap_r, color);
            }
        }
    }

    /// A line with round caps (4–12 vertices in ShapeAtlas batch instead of 294).
    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, thick: f32, color: Color) {
        if color.a == 0 || thick <= 0.0 {
            return;
        }
        let a = self.v(x1, y1);
        let b = self.v(x2, y2);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = dx.hypot(dy);
        let tp = thick * self.scale;
        if len > 1e-4 {
            let drawn = with_gfx(|g| {
                if g.atlas.id == 0 {
                    return false;
                }
                let s = tp * 0.5 / len;
                let (nx, ny) = (-dy * s, dx * s);
                unsafe {
                    ffi::rlSetTexture(g.atlas.id);
                    ffi::rlBegin(ffi::RL_QUADS as i32);
                    ffi::rlNormal3f(0.0, 0.0, 1.0);
                    ffi::rlTexCoord2f(WHITE_UV, WHITE_UV);
                    ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                    ffi::rlVertex2f(a.x - nx, a.y - ny);
                    ffi::rlVertex2f(a.x + nx, a.y + ny);
                    ffi::rlVertex2f(b.x + nx, b.y + ny);
                    ffi::rlVertex2f(b.x - nx, b.y - ny);
                    ffi::rlEnd();
                    ffi::rlSetTexture(0);
                }
                true
            })
            .unwrap_or(false);
            if !drawn {
                unsafe { ffi::DrawLineEx(a, b, tp, color) };
            }
        }
        if thick >= 2.0 && tp >= 3.5 {
            self.circle(x1, y1, thick * 0.5, color);
            self.circle(x2, y2, thick * 0.5, color);
        }
    }

    /// A filled triangle; emitted as a degenerate RL_QUADS in the ShapeAtlas
    /// stream so it never breaks the 2D quad batch.
    pub fn triangle(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: Color) {
        if color.a == 0 {
            return;
        }
        let cross = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let (b, c) = if cross > 0.0 { (c, b) } else { (b, c) };
        let (pa, pb, pc) = (self.v(a.0, a.1), self.v(b.0, b.1), self.v(c.0, c.1));
        let drawn = with_gfx(|g| {
            if g.atlas.id == 0 {
                return false;
            }
            unsafe {
                ffi::rlSetTexture(g.atlas.id);
                ffi::rlBegin(ffi::RL_QUADS as i32);
                ffi::rlNormal3f(0.0, 0.0, 1.0);
                ffi::rlTexCoord2f(WHITE_UV, WHITE_UV);
                ffi::rlColor4ub(color.r, color.g, color.b, color.a);
                ffi::rlVertex2f(pa.x, pa.y);
                ffi::rlVertex2f(pb.x, pb.y);
                ffi::rlVertex2f(pc.x, pc.y);
                ffi::rlVertex2f(pc.x, pc.y);
                ffi::rlEnd();
                ffi::rlSetTexture(0);
            }
            true
        })
        .unwrap_or(false);
        if !drawn {
            unsafe { ffi::DrawTriangle(pa, pb, pc, color) };
        }
    }

    /// `s` with its top-left corner at (x, y).
    pub fn text(&self, t: &Text, face: Face, s: &str, x: f32, y: f32, size: f32, color: Color) {
        let p = self.v(x, y);
        let at = Vector2 { x: (p.x * self.dpi).round() / self.dpi, y: (p.y * self.dpi).round() / self.dpi };
        t.draw(face, s, at, size * self.scale, color);
    }

    /// `s` from `x`, centered vertically on `cy`. Returns its width.
    pub fn text_mid(&self, t: &Text, face: Face, s: &str, x: f32, cy: f32, size: f32, color: Color) -> f32 {
        self.text(t, face, s, x, cy - t.midline(face, size), size, color);
        t.measure(face, s, size)
    }

    /// `s` ending at `right`, centered vertically on `cy`. Returns its left edge.
    pub fn text_right(&self, t: &Text, face: Face, s: &str, right: f32, cy: f32, size: f32, color: Color) -> f32 {
        let x = right - t.measure(face, s, size);
        self.text(t, face, s, x, cy - t.midline(face, size), size, color);
        x
    }

    /// `s` centered on (cx, cy).
    pub fn text_center(&self, t: &Text, face: Face, s: &str, cx: f32, cy: f32, size: f32, color: Color) {
        let x = cx - t.measure(face, s, size) / 2.0;
        self.text(t, face, s, x, cy - t.midline(face, size), size, color);
    }

    /// A texture stretched over the logical rectangle.
    pub fn texture(&self, tex: &ffi::Texture2D, x: f32, y: f32, w: f32, h: f32, tint: Color) {
        if tex.id == 0 || tint.a == 0 || w <= 0.0 || h <= 0.0 {
            return;
        }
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
        let rect =
            (r.x.floor() as i32, r.y.floor() as i32, r.width.ceil().max(0.0) as i32, r.height.ceil().max(0.0) as i32);
        let same = with_gfx(|g| {
            if g.active_clip == Some(rect) {
                true
            } else {
                g.active_clip = Some(rect);
                false
            }
        })
        .unwrap_or(false);
        if same {
            return;
        }
        profile::note_flush();
        unsafe { ffi::BeginScissorMode(rect.0, rect.1, rect.2, rect.3) };
    }

    pub fn unclip(&self) {
        let had = with_gfx(|g| g.active_clip.take().is_some()).unwrap_or(true);
        if !had {
            return;
        }
        profile::note_flush();
        unsafe { ffi::EndScissorMode() };
    }

    /// A texture `w`×`h` centred on (cx, cy), turned `degrees` about its
    /// vertical axis and seen in perspective: the near edge grows and the far
    /// one shrinks. `flip` draws a render target the right way up.
    pub fn turned(
        &self,
        tex: &ffi::Texture2D,
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        degrees: f32,
        tint: Color,
        flip: bool,
    ) {
        if tint.a == 0 || w <= 0.0 || h <= 0.0 || tex.id == 0 {
            return;
        }
        const DISTANCE: f32 = 760.0;
        const STRIPS: usize = 10;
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
