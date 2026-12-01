//! Draws the Store art: `store/icon.png` (1024×1024) and `store/cover.png`
//! (1920×1080), a shelf of books with a play button, in My Pocket Library's colours.
//!
//!     cargo run --example art

use raylib_sys::{self as ffi, Color, Rectangle, Vector2};
use std::ffi::CString;

const fn rgb(hex: u32) -> Color {
    Color { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a: 255 }
}

const SKY_TOP: Color = rgb(0x3a8ee6);
const SKY_BOTTOM: Color = rgb(0x1f5aa8);
const WOOD: Color = rgb(0xe9a45c);
const WOOD_DARK: Color = rgb(0xb8743a);
const PLAY: Color = rgb(0xffd15c);
const INK: Color = rgb(0x1b2a44);

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
    Rectangle { x, y, width: w, height: h }
}

unsafe fn book(x: f32, base: f32, w: f32, h: f32, color: Color, band: Color, tilt: f32) {
    let r = rect(x + w / 2.0, base, w, h);
    ffi::DrawRectanglePro(r, Vector2 { x: w / 2.0, y: h }, tilt, color);
    let bands = [0.18, 0.74];
    for b in bands {
        let br = rect(x + w / 2.0, base - h * b, w * 0.9, h * 0.06);
        ffi::DrawRectanglePro(br, Vector2 { x: w * 0.45, y: 0.0 }, tilt, band);
    }
}

/// The shelf scene in a `size`×`size` square at (ox, oy).
unsafe fn scene(ox: f32, oy: f32, size: f32) {
    let s = size / 1024.0;
    let base = oy + 720.0 * s;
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
    ffi::DrawRectangleRec(rect(ox + 120.0 * s, base + 56.0 * s, 784.0 * s, 26.0 * s), WOOD_DARK);
    let c = Vector2 { x: ox + 742.0 * s, y: oy + 290.0 * s };
    ffi::DrawCircleV(c, 150.0 * s, PLAY);
    ffi::DrawTriangle(
        Vector2 { x: c.x - 48.0 * s, y: c.y - 70.0 * s },
        Vector2 { x: c.x - 48.0 * s, y: c.y + 70.0 * s },
        Vector2 { x: c.x + 72.0 * s, y: c.y },
        INK,
    );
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
        let title = CString::new("art").unwrap();
        ffi::InitWindow(320, 240, title.as_ptr());

        let icon = ffi::LoadRenderTexture(1024, 1024);
        ffi::BeginTextureMode(icon);
        ffi::DrawRectangleGradientV(0, 0, 1024, 1024, SKY_TOP, SKY_BOTTOM);
        scene(0.0, 60.0, 1024.0);
        ffi::EndTextureMode();
        export(icon, "store/icon.png");

        let cover = ffi::LoadRenderTexture(1920, 1080);
        ffi::BeginTextureMode(cover);
        ffi::DrawRectangleGradientV(0, 0, 1920, 1080, SKY_TOP, SKY_BOTTOM);
        for i in 0..14 {
            let x = (i * 151 % 1920) as f32;
            let y = (60 + i * 97 % 420) as f32;
            ffi::DrawCircleV(Vector2 { x, y }, 4.0 + (i % 3) as f32 * 3.0, Color { a: 70, ..rgb(0xffffff) });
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
        ffi::CloseWindow();
    }
}
