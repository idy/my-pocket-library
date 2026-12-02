//! My Pocket Library: picture books, textbooks, audio and video from a local folder,
//! for children on Gizlet handhelds.

mod ui;

use raylib_sys as ffi;

fn main() {
    let title = std::ffi::CString::new("My Pocket Library").unwrap();
    let window = std::env::var("SHELF_WINDOW").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let (w, h): (i32, i32) = window.unwrap_or((640, 480));
    unsafe {
        ffi::SetTraceLogLevel(ffi::TraceLogLevel::LOG_WARNING as i32);
        ffi::SetConfigFlags(ffi::ConfigFlags::FLAG_WINDOW_RESIZABLE as u32 | ffi::ConfigFlags::FLAG_VSYNC_HINT as u32);
        ffi::InitWindow(w, h, title.as_ptr());
        ffi::SetExitKey(0);
        ffi::SetTargetFPS(60);
    }
    let mut app = ui::app::App::new();
    while !unsafe { ffi::WindowShouldClose() } && app.frame() {}
    app.close();
    drop(app);
    unsafe { ffi::CloseWindow() };
}
