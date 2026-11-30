//! Checks the media path on a computer or a handheld without the UI.
//!
//!     probe FILE.pdf [PAGE]        renders a page and prints its size
//!     probe FILE [--video] [SEC]   plays for SEC seconds (3 by default)

use shelf::{gst, pdf};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = args.first().map(PathBuf::from) else {
        eprintln!("usage: probe FILE.pdf [PAGE] | probe FILE [--video] [SECONDS]");
        std::process::exit(2);
    };
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        let renderer = pdf::Renderer::start();
        if let Some(e) = &renderer.error {
            eprintln!("pdfium: {e}");
            std::process::exit(1);
        }
        let page = args.get(1).and_then(|p| p.parse().ok()).unwrap_or(1);
        let started = Instant::now();
        renderer.request(pdf::Request {
            path: file.clone(),
            page: 0,
            width: 0,
            height: 0,
            fit: pdf::Fit::Page,
            tag: 0,
        });
        renderer.request(pdf::Request { path: file, page, width: 640, height: 480, fit: pdf::Fit::Width, tag: 1 });
        let mut got = 0;
        while got < 2 && started.elapsed() < Duration::from_secs(30) {
            for reply in renderer.replies() {
                got += 1;
                match reply {
                    pdf::Reply::Pages { count, .. } => println!("pages {count}"),
                    pdf::Reply::Page { image, .. } => {
                        let ink = image.rgba.chunks_exact(4).filter(|p| p[0] < 200).count();
                        println!(
                            "page {page} {}x{} in {:?}, {ink} dark pixels",
                            image.width,
                            image.height,
                            started.elapsed()
                        )
                    }
                    pdf::Reply::Failed { error, .. } => {
                        eprintln!("failed: {error}");
                        std::process::exit(1);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        return;
    }
    let video = args.iter().any(|a| a == "--video");
    let seconds: f64 = args.iter().skip(1).find_map(|a| a.parse().ok()).unwrap_or(3.0);
    let mut player = match gst::Player::open(&file, video, 0.0, true) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("gstreamer: {e}");
            std::process::exit(1);
        }
    };
    let started = Instant::now();
    let mut frames = 0;
    let mut size = (0, 0);
    let mut slowed = false;
    while started.elapsed().as_secs_f64() < seconds && !player.ended() {
        player.update();
        if let Some(e) = player.error() {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        if let Some(f) = player.frame() {
            frames += 1;
            size = (f.width, f.height);
        }
        if !slowed && started.elapsed().as_secs_f64() > seconds / 2.0 {
            player.set_rate(0.75);
            slowed = true;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    println!(
        "position {:.2}s of {:?}, rate {}, {frames} frames {}x{}, ended {}",
        player.position(),
        player.duration(),
        player.rate(),
        size.0,
        size.1,
        player.ended()
    );
}
