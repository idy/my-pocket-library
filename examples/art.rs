//! Draws the Store art: `store/icon.png` (1024×1024), `store/cover.png`
//! (1920×1080), and the seamless cartridge shell tile `store/pattern.png`
//! (512×512) in My Pocket Library's colours.
//!
//!     cargo run --example art

use raylib_sys::{self as ffi, Color, Rectangle, Vector2};
use std::ffi::CString;

const fn rgb(hex: u32) -> Color {
    Color { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a: 255 }
}

const fn rgba(hex: u32, a: u8) -> Color {
    Color { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a }
}

const SKY_TOP: Color = rgb(0x3a8ee6);
const SKY_BOTTOM: Color = rgb(0x1f5aa8);
const WOOD: Color = rgb(0xe9a45c);
const WOOD_HI: Color = rgb(0xf4bc7a);
const WOOD_DARK: Color = rgb(0xb8743a);
const PLAY: Color = rgb(0xffd15c);
const PLAY_SHADOW: Color = rgba(0x122645, 70);
const INK: Color = rgb(0x1b2a44);

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
    Rectangle { x, y, width: w, height: h }
}

/// Draws a book resting on `base`, optionally leaning by `tilt` degrees about
/// its bottom-centre pivot, with decorative bands properly aligned along its
/// tilted spine.
unsafe fn book(x: f32, base: f32, w: f32, h: f32, color: Color, band: Color, tilt: f32) {
    let pivot_x = x + w / 2.0;
    let r = rect(pivot_x, base, w, h);
    ffi::DrawRectanglePro(r, Vector2 { x: w / 2.0, y: h }, tilt, color);
    // Subtle light sheen along the left edge of each spine.
    let sheen = Color { r: 255, g: 255, b: 255, a: 26 };
    let (sin_t, cos_t) = tilt.to_radians().sin_cos();
    let sheen_w = w * 0.14;
    let dx_left = -w * 0.5 + sheen_w * 0.5;
    let sr = rect(pivot_x + dx_left * cos_t, base + dx_left * sin_t, sheen_w, h);
    ffi::DrawRectanglePro(sr, Vector2 { x: sheen_w / 2.0, y: h }, tilt, sheen);

    // Decorative bands positioned along the rotated spine axis.
    let band_h = h * 0.065;
    for frac in [0.18, 0.74] {
        let dist_up = h * frac;
        let bx = pivot_x + dist_up * sin_t;
        let by = base - dist_up * cos_t;
        let br = rect(bx, by, w * 0.88, band_h);
        ffi::DrawRectanglePro(br, Vector2 { x: w * 0.44, y: band_h * 0.5 }, tilt, band);
    }
}

/// The shelf scene in a `size`×`size` square at (ox, oy).
unsafe fn scene(ox: f32, oy: f32, size: f32) {
    let s = size / 1024.0;
    let base = oy + 720.0 * s;
    // Soft ambient shadow behind the shelf.
    ffi::DrawRectangleRounded(rect(ox + 100.0 * s, base + 74.0 * s, 824.0 * s, 32.0 * s), 0.5, 8, rgba(0x0c2448, 70));
    let books = [
        (150.0, 150.0, 430.0, rgb(0xff7a59), rgb(0xffb199), 0.0),
        (318.0, 120.0, 360.0, rgb(0x4fc08d), rgb(0x9fe0c0), 0.0),
        (456.0, 170.0, 470.0, rgb(0xf4f1ea), rgb(0xffd15c), 0.0),
        (650.0, 130.0, 390.0, rgb(0xc77ddb), rgb(0xe6bdf0), 9.0),
    ];
    for (x, w, h, color, band, tilt) in books {
        book(ox + x * s, base, w * s, h * s, color, band, tilt);
    }
    ffi::DrawRectangleRounded(rect(ox + 90.0 * s, base, 844.0 * s, 56.0 * s), 0.4, 8, WOOD);
    ffi::DrawRectangleRounded(rect(ox + 102.0 * s, base + 4.0 * s, 820.0 * s, 12.0 * s), 0.5, 8, WOOD_HI);
    ffi::DrawRectangleRec(rect(ox + 120.0 * s, base + 56.0 * s, 784.0 * s, 26.0 * s), WOOD_DARK);
    let c = Vector2 { x: ox + 742.0 * s, y: oy + 290.0 * s };
    ffi::DrawCircleV(Vector2 { x: c.x, y: c.y + 12.0 * s }, 152.0 * s, PLAY_SHADOW);
    ffi::DrawCircleV(c, 150.0 * s, PLAY);
    ffi::DrawTriangle(
        Vector2 { x: c.x - 44.0 * s, y: c.y - 68.0 * s },
        Vector2 { x: c.x - 44.0 * s, y: c.y + 68.0 * s },
        Vector2 { x: c.x + 74.0 * s, y: c.y },
        INK,
    );
}

/// Draws a minimal open-book motif centred at (cx, cy), wrapping seamlessly if
/// near tile edges.
unsafe fn motif_book(cx: f32, cy: f32, s: f32, color: Color) {
    let thick = (4.5 * s).max(2.0);
    // Left and right open pages as clean rounded outlines.
    let pw = 34.0 * s;
    let ph = 42.0 * s;
    ffi::DrawRectangleRoundedLinesEx(rect(cx - pw - 2.0 * s, cy - ph * 0.5, pw, ph), 0.22, 6, thick, color);
    ffi::DrawRectangleRoundedLinesEx(rect(cx + 2.0 * s, cy - ph * 0.5, pw, ph), 0.22, 6, thick, color);
    // Two subtle text lines on each page.
    for row in [-0.16, 0.14] {
        let y = cy + ph * row;
        ffi::DrawLineEx(
            Vector2 { x: cx - pw + 6.0 * s, y },
            Vector2 { x: cx - 8.0 * s, y },
            thick * 0.75,
            color,
        );
        ffi::DrawLineEx(
            Vector2 { x: cx + 8.0 * s, y },
            Vector2 { x: cx + pw - 6.0 * s, y },
            thick * 0.75,
            color,
        );
    }
}

/// Draws a minimal sound-wave / audio-read-along motif centred at (cx, cy).
unsafe fn motif_note(cx: f32, cy: f32, s: f32, color: Color) {
    let r = 10.0 * s;
    let t = (4.5 * s).max(2.0);
    let p1 = Vector2 { x: cx - 14.0 * s, y: cy + 16.0 * s };
    let p2 = Vector2 { x: cx + 14.0 * s, y: cy + 10.0 * s };
    ffi::DrawCircleV(p1, r, color);
    ffi::DrawCircleV(p2, r, color);
    let top1 = Vector2 { x: p1.x + r - t * 0.5, y: cy - 22.0 * s };
    let top2 = Vector2 { x: p2.x + r - t * 0.5, y: cy - 28.0 * s };
    ffi::DrawLineEx(Vector2 { x: top1.x, y: p1.y }, top1, t, color);
    ffi::DrawLineEx(Vector2 { x: top2.x, y: p2.y }, top2, t, color);
    ffi::DrawLineEx(top1, top2, t * 1.4, color);
}

/// Draws a small four-point reading sparkle at (cx, cy).
unsafe fn motif_spark(cx: f32, cy: f32, s: f32, color: Color) {
    let len = 13.0 * s;
    let t = (4.0 * s).max(2.0);
    ffi::DrawLineEx(Vector2 { x: cx - len, y: cy }, Vector2 { x: cx + len, y: cy }, t, color);
    ffi::DrawLineEx(Vector2 { x: cx, y: cy - len }, Vector2 { x: cx, y: cy + len }, t, color);
}

/// Generates a seamless 512×512 transparent pattern tile for the Store
/// cartridge shell and listing header (repeats at 128px / 256px CSS).
unsafe fn draw_pattern(target: ffi::RenderTexture2D) {
    ffi::BeginTextureMode(target);
    ffi::ClearBackground(Color { r: 0, g: 0, b: 0, a: 0 });
    ffi::rlSetBlendFactorsSeparate(0x0302, 0x0303, 1, 0x0303, 0x8006, 0x8006);
    ffi::BeginBlendMode(ffi::BlendMode::BLEND_CUSTOM_SEPARATE as i32);
    // Faint white linework (~10% alpha) that reads cleanly over #2F7DD1
    // without competing with the title or icon.
    let soft = rgba(0xffffff, 26);
    let accent = rgba(0xffd15c, 34);
    motif_book(128.0, 128.0, 1.35, soft);
    motif_note(384.0, 384.0, 1.35, soft);
    motif_spark(384.0, 128.0, 1.15, accent);
    motif_spark(128.0, 384.0, 1.15, accent);
    ffi::EndBlendMode();
    ffi::EndTextureMode();
}

unsafe fn export(target: ffi::RenderTexture2D, path: &str) {
    let mut image = ffi::LoadImageFromTexture(target.texture);
    ffi::ImageFlipVertical(&mut image);
    let c = CString::new(path).unwrap();
    ffi::ExportImage(image, c.as_ptr());
    ffi::UnloadImage(image);
    println!("{path}");
}

fn main() {
    unsafe {
        ffi::SetTraceLogLevel(ffi::TraceLogLevel::LOG_WARNING as i32);
        ffi::SetConfigFlags(ffi::ConfigFlags::FLAG_WINDOW_HIDDEN as u32 | ffi::ConfigFlags::FLAG_MSAA_4X_HINT as u32);
        #[cfg(target_os = "macos")]
        {
            unsafe extern "C" {
                fn glfwInitHint(hint: i32, value: i32);
            }
            glfwInitHint(0x0005_1002, 0);
        }
        let title = CString::new("art").unwrap();
        ffi::InitWindow(320, 240, title.as_ptr());

        let icon = ffi::LoadRenderTexture(1024, 1024);
        ffi::BeginTextureMode(icon);
        ffi::DrawRectangleGradientV(0, 0, 1024, 1024, SKY_TOP, SKY_BOTTOM);
        scene(0.0, 60.0, 1024.0);
        ffi::EndTextureMode();
        export(icon, "store/icon.png");

        let pattern = ffi::LoadRenderTexture(512, 512);
        draw_pattern(pattern);
        export(pattern, "store/pattern.png");

        let cover = ffi::LoadRenderTexture(1920, 1080);
        ffi::BeginTextureMode(cover);
        ffi::DrawRectangleGradientV(0, 0, 1920, 1080, SKY_TOP, SKY_BOTTOM);
        // Subtle tiled motif across the cover sky for cohesive brand identity.
        for ty in 0..3 {
            for tx in 0..5 {
                let src = rect(0.0, 0.0, 512.0, -512.0);
                let dst = rect(tx as f32 * 420.0 - 40.0, ty as f32 * 420.0 - 40.0, 420.0, 420.0);
                ffi::DrawTexturePro(pattern.texture, src, dst, Vector2 { x: 0.0, y: 0.0 }, 0.0, rgba(0xffffff, 140));
            }
        }
        scene(860.0, 40.0, 1000.0);
        let bold = CString::new("assets/fonts/SpaceGrotesk-Bold.ttf").unwrap();
        let cjk = CString::new("assets/fonts/DroidSansFallbackFull.ttf").unwrap();
        let mut latin: Vec<i32> = (32..127).collect();
        let title_font = ffi::LoadFontEx(bold.as_ptr(), 220, latin.as_mut_ptr(), latin.len() as i32);
        let mut han: Vec<i32> = "我的口袋图书馆看读听".chars().map(|c| c as i32).collect();
        let cjk_font = ffi::LoadFontEx(cjk.as_ptr(), 150, han.as_mut_ptr(), han.len() as i32);
        ffi::SetTextureFilter(title_font.texture, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32);
        ffi::SetTextureFilter(cjk_font.texture, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32);
        let white = rgb(0xffffff);
        let room = 790.0;
        let fit = |font: ffi::Font, text: &CString, size: f32, spacing: f32| {
            let width = ffi::MeasureTextEx(font, text.as_ptr(), size, spacing).x;
            size.min(size * room / width)
        };
        let lines = [CString::new("My Pocket").unwrap(), CString::new("Library").unwrap()];
        let title_size = fit(title_font, &lines[0], 200.0, 2.0);
        let zh = CString::new("我的口袋图书馆").unwrap();
        let zh_size = fit(cjk_font, &zh, 120.0, 8.0);
        let line = title_size * 0.95;
        let gap = 36.0;
        let mut y = 540.0 - (line * 2.0 + gap + zh_size) / 2.0;
        for text in &lines {
            ffi::DrawTextEx(title_font, text.as_ptr(), Vector2 { x: 140.0, y }, title_size, 2.0, white);
            y += line;
        }
        ffi::DrawTextEx(cjk_font, zh.as_ptr(), Vector2 { x: 146.0, y: y + gap }, zh_size, 8.0, PLAY);
        ffi::EndTextureMode();
        export(cover, "store/cover.png");

        ffi::UnloadFont(title_font);
        ffi::UnloadFont(cjk_font);
        ffi::UnloadRenderTexture(icon);
        ffi::UnloadRenderTexture(pattern);
        ffi::UnloadRenderTexture(cover);
        ffi::CloseWindow();
    }
}
