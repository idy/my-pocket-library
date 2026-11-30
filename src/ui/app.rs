//! The app: what every screen shares, the screen stack and the frame loop.

use super::canvas::{self, Canvas};
use super::covers::Covers;
use super::input::{Button, Controls};
use super::text::Text;
use super::{home, playback, reader, video, widgets};
use raylib_sys as ffi;
use shelf::i18n::t;
use shelf::index::{Index, Scan, ScanError};
use shelf::library::Kind;
use shelf::pdf::{Renderer, Reply};
use shelf::power::{Hold, Power, PowerEvent};
use shelf::progress::{Event, Progress};
use shelf::settings::Settings;
use shelf::volume::Volume;
use std::path::PathBuf;
use std::sync::mpsc;

pub enum Nav {
    Stay,
    Push(Box<dyn Screen>),
    Pop,
    Quit,
}

pub trait Screen {
    fn update(&mut self, ctx: &mut Ctx) -> Nav;
    fn draw(&mut self, ctx: &mut Ctx, c: &Canvas);
    /// Called when the screen above it closes.
    fn resume(&mut self, _ctx: &mut Ctx) {}
    /// Called before the screen is dropped.
    fn close(&mut self, _ctx: &mut Ctx) {}
    /// What the screen needs of the power service this frame.
    fn hold(&self) -> Hold {
        Hold::None
    }
    /// Whether the screen is dark, so nothing else is drawn on it.
    fn dark(&self) -> bool {
        false
    }
}

pub struct Ctx {
    pub text: Text,
    pub input: Controls,
    pub dt: f32,
    pub time: f64,
    pub save: PathBuf,
    pub settings: Settings,
    pub tf2: Option<PathBuf>,
    pub index: Index,
    pub progress: Progress,
    pub renderer: Renderer,
    pub power: Power,
    pub volume: Volume,
    pub covers: Covers,
    /// The players' own volume, where the system volume cannot be set.
    pub player_volume: f64,
    pub replies: Vec<Reply>,
    pub power_events: Vec<PowerEvent>,
    scan: Option<mpsc::Receiver<Result<Index, ScanError>>>,
    pub scan_mode: Option<Scan>,
    toast: Option<(String, f64)>,
    volume_until: f64,
    tf2_checked: f64,
}

fn fonts_dir() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("GIZLET_APP_DIR") {
        candidates.push(PathBuf::from(dir).join("assets/fonts"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(bin) = exe.parent() {
            candidates.push(bin.join("../assets/fonts"));
        }
    }
    candidates.push("assets/fonts".into());
    candidates.into_iter().find(|d| d.join("Inter-Regular.ttf").is_file()).unwrap_or_else(|| "assets/fonts".into())
}

impl Ctx {
    fn new(scale: f32) -> Ctx {
        let save = shelf::save_dir();
        let settings = Settings::load(&save);
        let progress = Progress::open(&save).unwrap_or_else(|e| {
            eprintln!("shelf: cannot open progress in {}: {e}", save.display());
            std::process::exit(1);
        });
        let mut ctx = Ctx {
            text: Text::load(&fonts_dir(), scale, &all_texts()),
            input: Controls::new(),
            dt: 0.0,
            time: 0.0,
            index: Index::load(&save),
            covers: Covers::new(&save),
            progress,
            settings,
            save,
            tf2: shelf::places::detect_tf2(),
            renderer: Renderer::start(),
            power: Power::new(),
            volume: Volume::detect(),
            player_volume: 1.0,
            replies: Vec::new(),
            power_events: Vec::new(),
            scan: None,
            scan_mode: None,
            toast: None,
            volume_until: 0.0,
            tf2_checked: 0.0,
        };
        if !ctx.volume.system() {
            ctx.player_volume = ctx.volume.level() as f64;
        }
        ctx.start_scan(Scan::Quick);
        ctx
    }

    /// The library folder, when one is chosen and present.
    pub fn root(&self) -> Option<PathBuf> {
        self.settings.root(self.tf2.as_deref())
    }

    /// Whether the library folder is there to read.
    pub fn online(&self) -> bool {
        self.root().is_some_and(|r| r.is_dir())
    }

    pub fn start_scan(&mut self, mode: Scan) {
        if self.scan.is_some() {
            return;
        }
        let Some(root) = self.root() else { return };
        let (tx, rx) = mpsc::channel();
        let index = self.index.clone();
        std::thread::spawn(move || {
            let _ = tx.send(index.scan(&root, mode, shelf::now()));
        });
        self.scan = Some(rx);
        self.scan_mode = Some(mode);
    }

    fn poll_scan(&mut self) {
        let Some(rx) = &self.scan else { return };
        let Ok(result) = rx.try_recv() else { return };
        let mode = self.scan_mode.take();
        self.scan = None;
        if let Ok(index) = result {
            let found = index.present().count();
            if mode == Some(Scan::Full) {
                self.covers.clear();
                let _ = std::fs::remove_dir_all(self.save.join("cache"));
                self.toast(format!("{} {found} {}", t("added"), t("items")));
            }
            if let Err(e) = index.store(&self.save) {
                eprintln!("shelf: cannot write the library index: {e}");
            }
            self.index = index;
        }
    }

    pub fn record(&mut self, e: Event) {
        if let Err(err) = self.progress.record(e) {
            eprintln!("shelf: cannot write progress: {err}");
        }
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), self.time + 2.5));
    }

    pub fn entry_path(&self, entry: &shelf::index::Entry, file: &str) -> Option<PathBuf> {
        Some(entry.dir(&self.root()?).join(file))
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.store(&self.save) {
            self.toast(format!("{e}"));
        }
    }
}

/// Every fixed text, so the fallback font holds their characters from the start.
fn all_texts() -> String {
    let keys = [
        "app",
        "shelf",
        "recent",
        "settings",
        "book",
        "album",
        "video",
        "folder",
        "items",
        "pages",
        "tracks",
        "episodes",
        "empty",
        "empty_hint",
        "offline",
        "offline_hint",
        "no_folder",
        "scanning",
        "missing",
        "finished",
        "never",
        "continue",
        "read",
        "listen",
        "watch",
        "play",
        "pause",
        "back",
        "open",
        "choose",
        "menu",
        "page",
        "page_suffix",
        "fit_page",
        "fit_width",
        "speed",
        "repeat",
        "on",
        "off",
        "auto_turn",
        "no_audio",
        "unlock_hint",
        "locked",
        "bedtime",
        "minutes",
        "seconds",
        "lock_after",
        "library_folder",
        "tf2_card",
        "home_folder",
        "quick_scan",
        "full_scan",
        "today",
        "this_week",
        "study_time",
        "use_folder",
        "up",
        "card_missing",
        "cannot_open",
        "no_player",
        "no_pdf",
        "volume",
        "no_power",
        "battery_low",
        "goodnight",
        "added",
        "prev",
        "next",
        "fit",
    ];
    let mut s: String = keys.iter().map(|k| t(k)).collect();
    s.push_str("0123456789:/%×·…小时分钟秒第页段");
    s
}

/// The screen for an item, at its saved place. `listen` starts listening
/// with the screen locking.
pub fn open_entry(ctx: &mut Ctx, id: &str, listen: bool) -> Option<Box<dyn Screen>> {
    let entry = ctx.index.by_id(id)?.clone();
    if entry.missing || !ctx.online() {
        ctx.toast(if entry.missing { t("missing") } else { t("card_missing") });
        return None;
    }
    if listen {
        return playback::Playback::open(ctx, &entry).map(|p| Box::new(p) as Box<dyn Screen>);
    }
    match entry.kind {
        Kind::Book => reader::Reader::open(ctx, &entry).map(|r| Box::new(r) as Box<dyn Screen>),
        Kind::Album => playback::Playback::open(ctx, &entry).map(|p| Box::new(p) as Box<dyn Screen>),
        Kind::Video => video::open(ctx, &entry),
    }
}

pub struct App {
    ctx: Ctx,
    stack: Vec<Box<dyn Screen>>,
}

impl App {
    pub fn new() -> App {
        let scale = Canvas::now().scale();
        let ctx = Ctx::new(scale);
        App { ctx, stack: vec![Box::new(home::Home::new())] }
    }

    /// One frame. False to quit.
    pub fn frame(&mut self) -> bool {
        let ctx = &mut self.ctx;
        ctx.dt = unsafe { ffi::GetFrameTime() }.min(0.1);
        ctx.time = unsafe { ffi::GetTime() };
        ctx.input.poll(ctx.dt, ctx.time);
        ctx.poll_scan();
        if ctx.time - ctx.tf2_checked > 5.0 {
            ctx.tf2_checked = ctx.time;
            let was_online = ctx.online();
            ctx.tf2 = shelf::places::detect_tf2();
            if ctx.online() && !was_online {
                ctx.start_scan(Scan::Quick);
            }
        }
        ctx.replies = ctx.renderer.replies();
        let mut replies = std::mem::take(&mut ctx.replies);
        ctx.covers.update(&mut replies);
        ctx.replies = replies;
        ctx.power_events = ctx.power.events();
        if ctx.power_events.contains(&PowerEvent::BatteryLow) {
            ctx.toast(t("battery_low"));
        }
        for (button, step) in [(Button::VolUp, 0.05), (Button::VolDown, -0.05)] {
            if ctx.input.pressed(button) {
                let level = ctx.volume.nudge(step);
                if !ctx.volume.system() {
                    ctx.player_volume = level as f64;
                }
                ctx.volume_until = ctx.time + 1.5;
            }
        }

        let Some(top) = self.stack.last_mut() else { return false };
        let nav = top.update(ctx);
        let hold = top.hold();
        ctx.power.set(hold);
        match nav {
            Nav::Stay => {}
            Nav::Push(screen) => self.stack.push(screen),
            Nav::Pop => {
                if let Some(mut old) = self.stack.pop() {
                    old.close(ctx);
                }
                match self.stack.last_mut() {
                    Some(below) => below.resume(ctx),
                    None => return false,
                }
            }
            Nav::Quit => {
                while let Some(mut old) = self.stack.pop() {
                    old.close(ctx);
                }
                return false;
            }
        }
        self.draw();
        if let (Some(end), Some(path)) = (self.ctx.input.script_end(), std::env::var_os("SHELF_CAPTURE")) {
            if self.ctx.time > end + 1.5 {
                let c = std::ffi::CString::new(path.to_string_lossy().as_bytes()).unwrap_or_default();
                unsafe {
                    let image = ffi::LoadImageFromScreen();
                    ffi::ExportImage(image, c.as_ptr());
                    ffi::UnloadImage(image);
                }
                return false;
            }
        }
        true
    }

    fn draw(&mut self) {
        let ctx = &mut self.ctx;
        let c = Canvas::now();
        let dark = self.stack.last().is_some_and(|s| s.dark());
        unsafe {
            ffi::BeginDrawing();
            ffi::ClearBackground(canvas::BLACK);
        }
        if let Some(top) = self.stack.last_mut() {
            if !dark {
                c.gradient_v(0.0, 0.0, canvas::W, canvas::H, canvas::BG_TOP, canvas::BG_BOTTOM);
            }
            top.draw(ctx, &c);
        }
        if !dark {
            if ctx.time < ctx.volume_until {
                widgets::volume(ctx, &c, ctx.volume.level());
            }
            if let Some((s, until)) = &ctx.toast {
                if ctx.time < *until {
                    let s = s.clone();
                    widgets::toast(ctx, &c, &s);
                }
            }
        }
        unsafe { ffi::EndDrawing() };
        unsafe { ffi::SetTargetFPS(if dark { 15 } else { 60 }) };
    }

    pub fn close(&mut self) {
        while let Some(mut old) = self.stack.pop() {
            old.close(&mut self.ctx);
        }
        self.ctx.power.set(Hold::None);
        let _ = self.ctx.progress.write_state();
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
