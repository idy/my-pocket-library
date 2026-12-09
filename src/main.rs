//! My Pocket Library: picture books, textbooks, audio and video from a local folder,
//! for children on Gizlet handhelds and desktops.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ui;

use raylib_sys as ffi;
use std::sync::atomic::{AtomicBool, Ordering};

/// On Gizlet OS raylib draws straight to the display through KMS/DRM.
const KMS: bool = cfg!(feature = "gizlet-os");

/// Set when Gizlet OS asks the app to end via SIGTERM (e.g. pressing Fn).
static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
fn stop_on_sigterm() {
    extern "C" fn stop(_: libc::c_int) {
        STOP.store(true, Ordering::Relaxed);
    }
    unsafe { libc::signal(libc::SIGTERM, stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
}

#[cfg(not(unix))]
fn stop_on_sigterm() {}

fn env_window_size() -> Option<(i32, i32)> {
    let s = std::env::var("SHELF_WINDOW").ok()?;
    let (w, h) = s.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        let version = option_env!("GIZLET_APP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
        println!("shelf {version}");
        return;
    }

    let capture = std::env::var_os("SHELF_CAPTURE").is_some();
    let profile_frames = std::env::var("SHELF_PROFILE_FRAMES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| (1..=10_000).contains(n));
    let hidden = capture || profile_frames.is_some() || std::env::var("SHELF_HIDDEN").is_ok_and(|v| v == "1");
    let profile_label = std::env::var("SHELF_PROFILE_LABEL").unwrap_or_else(|_| "scene".into());

    let title = std::ffi::CString::new("My Pocket Library").unwrap();
    // On the handheld, 0×0 takes the panel's own mode: 640×480 on the R36S,
    // 1024×768 on the R36MAX2. Desktop opens resizable at 1024×768 (or
    // SHELF_WINDOW) and adapts its layout to whatever size it gets.
    let (w, h): (i32, i32) = if KMS {
        (0, 0)
    } else {
        env_window_size().unwrap_or(if capture { (1024, 768) } else { (1024, 768) })
    };
    let mut flags = ffi::ConfigFlags::FLAG_VSYNC_HINT as u32;
    if !KMS {
        flags |= ffi::ConfigFlags::FLAG_MSAA_4X_HINT as u32;
        if !hidden {
            flags |= ffi::ConfigFlags::FLAG_WINDOW_RESIZABLE as u32 | ffi::ConfigFlags::FLAG_WINDOW_HIGHDPI as u32;
        }
    }
    if hidden && !KMS {
        flags |= ffi::ConfigFlags::FLAG_WINDOW_HIDDEN as u32;
    }
    unsafe {
        ffi::SetTraceLogLevel(ffi::TraceLogLevel::LOG_WARNING as i32);
        ffi::SetConfigFlags(flags);
        // Keep scripted captures and profiling runs in the background on macOS:
        // no Dock icon, no menu bar, no stolen keyboard focus.
        #[cfg(target_os = "macos")]
        if hidden {
            unsafe extern "C" {
                fn glfwInitHint(hint: i32, value: i32);
            }
            const GLFW_COCOA_MENUBAR: i32 = 0x0005_1002;
            glfwInitHint(GLFW_COCOA_MENUBAR, 0);
        }
        ffi::InitWindow(w, h, title.as_ptr());
        if !ffi::IsWindowReady() || ffi::rlGetShaderIdDefault() == 0 {
            eprintln!("shelf: the display could not be opened");
            std::process::exit(1);
        }
        ffi::SetExitKey(0);
        ffi::SetTargetFPS(60);
        if !KMS && !hidden {
            ffi::SetWindowMinSize(320, 240);
        }
    }

    // Multi-buffered render batch on KMS prevents Panfrost mid-frame VBO sync
    // stalls whenever scissor or texture switches flush a batch mid-frame.
    let mut device_batch = (KMS || profile_frames.is_some()).then(|| {
        let (buffers, elements) = if KMS { (24, 4096) } else { (1, 16384) };
        Box::new(unsafe { ffi::rlLoadRenderBatch(buffers, elements) })
    });
    if let Some(batch) = &mut device_batch {
        unsafe { ffi::rlSetRenderBatchActive(batch.as_mut()) };
        if profile_frames.is_some() {
            ui::profile::enable(batch.as_ref());
        }
    }

    stop_on_sigterm();
    let mut app = ui::app::App::new();
    let mut samples: Vec<(f64, usize, usize, usize)> = Vec::with_capacity(profile_frames.unwrap_or(0));
    while !unsafe { ffi::WindowShouldClose() } && !STOP.load(Ordering::Relaxed) {
        ui::profile::begin_frame();
        let t0 = profile_frames.map(|_| std::time::Instant::now());
        if !app.frame() {
            break;
        }
        if let (Some(limit), Some(t0)) = (profile_frames, t0) {
            if app.script_done() {
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                let (draws, verts, fbos) = ui::profile::take_frame();
                samples.push((ms, draws, verts, fbos));
                if samples.len() >= limit {
                    let n = samples.len() as f64;
                    let avg_ms = samples.iter().map(|s| s.0).sum::<f64>() / n;
                    let max_draws = samples.iter().map(|s| s.1).max().unwrap_or(0);
                    let avg_verts = samples.iter().map(|s| s.2).sum::<usize>() as f64 / n;
                    let max_verts = samples.iter().map(|s| s.2).max().unwrap_or(0);
                    let avg_fbos = samples.iter().map(|s| s.3).sum::<usize>() as f64 / n;
                    let max_fbos = samples.iter().map(|s| s.3).max().unwrap_or(0);
                    println!(
                        "{profile_label}: {limit} frames, frame avg {avg_ms:.2} ms, draws max {max_draws}, verts avg {avg_verts:.0} max {max_verts}, fbo_paints avg {avg_fbos:.1} max {max_fbos}, fixed_tex {}",
                        app.fixed_textures(),
                    );
                    break;
                }
            }
        }
    }
    ui::profile::disable();
    app.close();
    drop(app);
    ui::canvas::shutdown();
    unsafe {
        if let Some(batch) = device_batch {
            ffi::rlSetRenderBatchActive(std::ptr::null_mut());
            ffi::rlUnloadRenderBatch(*batch);
        }
        ffi::CloseWindow();
    }
}
