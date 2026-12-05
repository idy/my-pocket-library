//! My Pocket Library: picture books, textbooks, audio and video from a local folder,
//! for children on Gizlet handhelds.

mod ui;

use raylib_sys as ffi;

/// On Gizlet OS raylib draws straight to the display through KMS/DRM.
const KMS: bool = cfg!(feature = "gizlet-os");

fn main() {
    let title = std::ffi::CString::new("My Pocket Library").unwrap();
    // On the handheld, 0×0 takes the panel's own mode: 640×480 on the R36S,
    // 1024×768 on the R36MAX2. Asking for 640×480 there would draw into one
    // corner. The UI scales its 640×480 layout to whatever it gets.
    let (w, h): (i32, i32) = if KMS {
        (0, 0)
    } else {
        std::env::var("SHELF_WINDOW")
            .ok()
            .and_then(|s| {
                let (w, h) = s.split_once('x')?;
                Some((w.parse().ok()?, h.parse().ok()?))
            })
            .unwrap_or((640, 480))
    };
    let mut flags = ffi::ConfigFlags::FLAG_VSYNC_HINT as u32;
    if !KMS {
        flags |= ffi::ConfigFlags::FLAG_WINDOW_RESIZABLE as u32;
    }
    unsafe {
        ffi::SetTraceLogLevel(ffi::TraceLogLevel::LOG_WARNING as i32);
        ffi::SetConfigFlags(flags);
        ffi::InitWindow(w, h, title.as_ptr());
        if !ffi::IsWindowReady() {
            eprintln!("shelf: the display could not be opened");
            std::process::exit(1);
        }
        ffi::SetExitKey(0);
        ffi::SetTargetFPS(60);
    }
    let mut app = ui::app::App::new();
    while !unsafe { ffi::WindowShouldClose() } && app.frame() {}
    app.close();
    drop(app);
    unsafe { ffi::CloseWindow() };
}
