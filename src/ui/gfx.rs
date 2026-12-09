//! Textures from pixels, and a worker thread that decodes and scales image
//! files and writes cached PNGs, so large pictures on a slow card do not
//! hold up the screen. Textures are made on the main thread.

use raylib_sys::{self as ffi, Image, Texture2D};
pub use shelf::images::Pixels;
use std::path::PathBuf;
use std::sync::mpsc;

const RGBA: i32 = ffi::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32;

pub fn texture_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Texture2D {
    let image =
        Image { data: rgba.as_ptr() as *mut _, width: width as i32, height: height as i32, mipmaps: 1, format: RGBA };
    unsafe {
        let tex = ffi::LoadTextureFromImage(image);
        ffi::SetTextureFilter(tex, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32);
        tex
    }
}

pub fn unload(tex: Texture2D) {
    if tex.id != 0 {
        unsafe { ffi::UnloadTexture(tex) };
    }
}

/// Replaces a texture's pixels, or makes a new one when the size changed.
pub fn update_rgba(tex: &mut Option<Texture2D>, width: u32, height: u32, rgba: &[u8]) {
    match tex {
        Some(t) if t.width == width as i32 && t.height == height as i32 => unsafe {
            ffi::UpdateTexture(*t, rgba.as_ptr().cast())
        },
        _ => {
            if let Some(old) = tex.take() {
                unload(old);
            }
            *tex = Some(texture_from_rgba(width, height, rgba));
        }
    }
}

pub enum Job {
    /// Loads `path`, scales it to fit within `max` (keeping its shape) and,
    /// with `save`, writes it there as a PNG.
    File { key: String, path: PathBuf, max: (u32, u32), save: Option<PathBuf> },
    /// Writes pixels as a PNG.
    Save { path: PathBuf, pixels: Pixels },
    /// Runs a drawing task, which returns pictures by key.
    Task(Box<dyn FnOnce() -> Vec<(String, Option<Pixels>)> + Send>),
}

pub struct Done {
    pub key: String,
    pub pixels: Option<Pixels>,
}

pub struct Loader {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
}

impl Loader {
    pub fn start() -> Loader {
        let (jobs, queue) = mpsc::channel::<Job>();
        let (tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            for job in queue {
                match job {
                    Job::File { key, path, max, save } => {
                        let pixels = match shelf::images::load(&path, max) {
                            Ok(p) => Some(p),
                            Err(e) => {
                                eprintln!("shelf: {}: {e}", path.display());
                                None
                            }
                        };
                        if let (Some(p), Some(save)) = (&pixels, &save) {
                            let _ = shelf::images::save_png(save, p);
                        }
                        if tx.send(Done { key, pixels }).is_err() {
                            break;
                        }
                    }
                    Job::Save { path, pixels } => {
                        let _ = shelf::images::save_png(&path, &pixels);
                    }
                    Job::Task(run) => {
                        for (key, pixels) in run() {
                            if tx.send(Done { key, pixels }).is_err() {
                                return;
                            }
                        }
                    }
                }
            }
        });
        Loader { jobs, done }
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    pub fn done(&self) -> Vec<Done> {
        self.done.try_iter().collect()
    }
}

/// An off-screen picture to draw into, such as a card with its title, which
/// is then drawn as one texture (turned in 3D, faded, scaled).
pub struct Target {
    pub rt: ffi::RenderTexture2D,
}

impl Target {
    pub fn new(width: u32, height: u32) -> Target {
        let rt = unsafe { ffi::LoadRenderTexture(width.max(1) as i32, height.max(1) as i32) };
        unsafe { ffi::SetTextureFilter(rt.texture, ffi::TextureFilter::TEXTURE_FILTER_BILINEAR as i32) };
        Target { rt }
    }

    pub fn width(&self) -> i32 {
        self.rt.texture.width
    }

    pub fn height(&self) -> i32 {
        self.rt.texture.height
    }

    /// Draws into the target with `draw`, from a clear transparent start.
    /// Alpha is kept as drawn, so a card's rounded corners stay clear.
    pub fn paint(&mut self, clear: ffi::Color, draw: impl FnOnce()) {
        super::profile::note_fbo_paint();
        super::profile::note_flush();
        unsafe {
            ffi::BeginTextureMode(self.rt);
            ffi::ClearBackground(clear);
            ffi::rlSetBlendFactorsSeparate(0x0302, 0x0303, 1, 0x0303, 0x8006, 0x8006);
            ffi::BeginBlendMode(ffi::BlendMode::BLEND_CUSTOM_SEPARATE as i32);
        }
        draw();
        super::profile::note_flush();
        unsafe {
            ffi::EndBlendMode();
            ffi::EndTextureMode();
        }
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        unsafe { ffi::UnloadRenderTexture(self.rt) };
    }
}
