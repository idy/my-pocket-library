//! The app: what every screen shares, the screen stack and the frame loop.

use super::canvas::{self as cv, alpha, Canvas};
use super::covers::Covers;
use super::gfx::Target;
use super::input::{Button, Controls};
use super::profile;
use super::text::Text;
use super::{browse, playback, reader, transcript, video, widgets};
use raylib_sys as ffi;
use shelf::anim::{ease_out_cubic, lerp};
use shelf::i18n::{size, t};
use shelf::index::{Index, Scan, ScanError};
use shelf::library::Kind;
use shelf::online::{self, Downloads, Failure, Status, Task};
use shelf::pdf::{Renderer, Reply};
use shelf::power::{Hold, Power, PowerEvent};
use shelf::progress::{Event, Progress};
use shelf::settings::{Folder, Settings};
use shelf::volume::Volume;
use std::path::PathBuf;
use std::sync::mpsc;

pub enum Nav {
    Stay,
    Push(Box<dyn Screen>),
    Pop,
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
    /// Whether a text field is open, so desktop keys type characters instead
    /// of triggering Gizlet buttons.
    fn text_mode(&self) -> bool {
        false
    }
    /// Paints the screen's own off-screen pictures before the frame is
    /// drawn, since drawing into a picture cannot happen while drawing
    /// into another. `px_scale` is physical pixels per logical unit.
    fn prepare(&mut self, _ctx: &mut Ctx, _c: &Canvas) {}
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
    /// A scan asked for while another ran, to start when it ends.
    rescan: bool,
    /// Counts library updates, so screens know to look again.
    pub index_generation: u64,
    pub downloads: Downloads,
    /// What the downloads were doing at the start of this frame.
    pub dl: Status,
    toast: Option<(String, f64)>,
    volume_until: f64,
    tf2_checked: f64,
    tf2_probe: Option<mpsc::Receiver<Option<PathBuf>>>,
}

impl Ctx {
    fn new(px_scale: f32) -> Ctx {
        let save = shelf::save_dir();
        let settings = Settings::load(&save);
        let progress = Progress::open(&save).unwrap_or_else(|e| {
            eprintln!("shelf: cannot open progress in {}: {e}", save.display());
            std::process::exit(1);
        });
        let tf2 = shelf::places::detect_tf2();
        // On desktop platforms (macOS / Windows) with no TF2 card and no custom
        // folder yet, create a ready-to-use library folder inside the save dir
        // so first launch syncs the online catalogue immediately.
        #[cfg(not(target_os = "linux"))]
        if settings.folder == Folder::Tf2 && tf2.is_none() {
            let _ = std::fs::create_dir_all(save.join("library"));
        }
        let mut ctx = Ctx {
            text: Text::new(px_scale, &all_texts()),
            input: Controls::new(),
            dt: 0.0,
            time: 0.0,
            index: Index::load(&save),
            covers: Covers::new(&save, px_scale),
            progress,
            settings,
            save,
            tf2,
            renderer: Renderer::start(),
            power: Power::new(),
            volume: Volume::detect(),
            player_volume: 1.0,
            replies: Vec::new(),
            power_events: Vec::new(),
            scan: None,
            scan_mode: None,
            rescan: false,
            index_generation: 0,
            downloads: Downloads::start(),
            dl: Status::default(),
            toast: None,
            volume_until: 0.0,
            tf2_checked: 0.0,
            tf2_probe: None,
        };
        if !ctx.volume.system() {
            ctx.player_volume = ctx.volume.level() as f64;
        }
        ctx.seed_index_titles();
        ctx.start_scan(Scan::Quick);
        let offline_run = std::env::var_os("SHELF_CAPTURE").is_some()
            || std::env::var_os("SHELF_PROFILE_FRAMES").is_some();
        if !offline_run {
            ctx.sync_first_time();
        }
        ctx
    }

    /// Whether desktop is using its built-in default library folder under the
    /// profile's save directory.
    pub fn using_local_default(&self) -> bool {
        #[cfg(not(target_os = "linux"))]
        {
            self.settings.folder == Folder::Tf2 && self.tf2.is_none()
        }
        #[cfg(target_os = "linux")]
        {
            false
        }
    }

    /// The library folder, when one is chosen and present.
    pub fn root(&self) -> Option<PathBuf> {
        if let Some(root) = self.settings.root(self.tf2.as_deref()) {
            return Some(root);
        }
        if self.using_local_default() {
            let local = self.save.join("library");
            if local.is_dir() {
                return Some(local);
            }
        }
        None
    }

    /// Whether the library folder is there to read.
    pub fn online(&self) -> bool {
        self.root().is_some_and(|r| r.is_dir())
    }

    /// Pre-seeds font atlases with folder and item titles from the library
    /// index so scrolling a CJK shelf never stalls mid-frame on atlas rebuilds.
    fn seed_index_titles(&self) {
        let mut seed = String::new();
        let lang = shelf::i18n::code();
        for (path, dir) in &self.index.dirs {
            if let Some(t) = dir.title(lang) {
                seed.push_str(t);
            }
            if let Some(d) = dir.description(lang) {
                seed.push_str(d);
            }
            seed.push_str(path.rsplit('/').next().unwrap_or(path));
            if seed.len() > 8192 {
                break;
            }
        }
        for e in self.index.present().take(120) {
            seed.push_str(&e.title);
            if seed.len() > 16384 {
                break;
            }
        }
        if !seed.is_empty() {
            self.text.need(&seed);
        }
    }

    pub fn start_scan(&mut self, mode: Scan) {
        if self.scan.is_some() {
            self.rescan = true;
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
            self.index_generation += 1;
            self.seed_index_titles();
        }
        if std::mem::take(&mut self.rescan) {
            self.start_scan(Scan::Quick);
        }
    }

    /// Checks for TF2 card insertion/removal off the main thread on Linux so
    /// `/proc/self/mountinfo` and `/sys` I/O never hitch frames.
    fn poll_tf2(&mut self) {
        if let Some(rx) = &self.tf2_probe {
            if let Ok(found) = rx.try_recv() {
                self.tf2_probe = None;
                let was_online = self.online();
                self.tf2 = found;
                if self.online() && !was_online {
                    self.start_scan(Scan::Quick);
                    self.sync_first_time();
                }
            }
        }
        if self.tf2_probe.is_none() && self.time - self.tf2_checked > 5.0 {
            self.tf2_checked = self.time;
            #[cfg(target_os = "linux")]
            {
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(shelf::places::detect_tf2());
                });
                self.tf2_probe = Some(rx);
            }
        }
    }

    /// Syncs the online catalogue into the library folder.
    pub fn sync_catalog(&mut self) {
        let Some(root) = self.root().filter(|r| r.is_dir()) else {
            self.toast(t("card_missing"));
            return;
        };
        let url = online::catalog_url(self.settings.catalog.as_deref());
        self.downloads.push(Task::Sync { url, root });
    }

    /// Syncs once on a library folder that never was.
    fn sync_first_time(&mut self) {
        if self.root().is_some_and(|r| r.is_dir() && online::never_synced(&r)) {
            self.sync_catalog();
        }
    }

    /// Notices what the downloads finished since the last frame.
    fn poll_downloads(&mut self) {
        let status = self.downloads.status();
        let changed = status.finished != self.dl.finished || status.settled != self.dl.settled;
        let synced = self.dl.syncing() && !status.syncing();
        for failure in &status.failures {
            let text = match failure {
                Failure::Network(_) => t("net_failed").to_string(),
                Failure::NoSpace(short) => format!("{} {}", t("no_space"), size(*short)),
                Failure::Broken(_) => t("bad_file").to_string(),
            };
            eprintln!("shelf: download: {failure:?}");
            self.toast(text);
        }
        if synced && status.failures.is_empty() {
            self.toast(t("synced"));
        }
        self.dl = status;
        if changed {
            self.start_scan(Scan::Quick);
        }
    }

    pub fn record(&mut self, e: Event) {
        if let Err(err) = self.progress.record(e) {
            eprintln!("shelf: cannot write progress: {err}");
        }
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), self.time + TOAST_SECONDS));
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

/// Every fixed text, so the font atlas holds their characters from the start.
fn all_texts() -> String {
    let keys = [
        "app",
        "shelf",
        "scroll",
        "line",
        "search",
        "search_hint",
        "results",
        "not_found",
        "type",
        "done",
        "delete",
        "space",
        "jump",
        "k_picture",
        "k_story",
        "k_podcast",
        "k_song",
        "k_textbook",
        "screen_off",
        "prev_next",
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
        "local_library",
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
        "switch",
        "recent_sub",
        "recent_none",
        "settings_sub",
        "books",
        "kinds",
        "start_reading",
        "read_along",
        "update_catalog",
        "syncing",
        "synced",
        "download",
        "download_all",
        "not_downloaded",
        "n_not_downloaded",
        "waiting",
        "downloading",
        "download_started",
        "downloaded",
        "no_space",
        "net_failed",
        "bad_file",
        "parts",
        "parts_downloaded",
        "page_turn",
    ];
    let mut s: String = keys.iter().map(|k| t(k)).collect();
    s.push_str("0123456789:/%×·…小时分钟秒第页段个MGB.");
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
    if entry.transcript {
        return transcript::Transcript::open(ctx, &entry).map(|r| Box::new(r) as Box<dyn Screen>);
    }
    match entry.kind {
        Kind::Book => reader::Reader::open(ctx, &entry).map(|r| Box::new(r) as Box<dyn Screen>),
        Kind::Album => playback::Playback::open(ctx, &entry).map(|p| Box::new(p) as Box<dyn Screen>),
        Kind::Video => video::open(ctx, &entry),
    }
}

const TOAST_SECONDS: f64 = 2.5;
const VOLUME_SECONDS: f64 = 1.5;
/// How long a screen takes to come in or go away.
const MOVE_SECONDS: f64 = 0.36;

/// The background every lit screen is drawn on: a soft glow above the
/// middle, fading into the dark base, edge-to-edge on any screen aspect ratio.
pub fn background(c: &Canvas) {
    c.fill(0.0, 0.0, c.w(), c.h(), 0.0, cv::BG_BASE);
    let r = c.w().max(c.h()) * 0.72;
    c.circle_gradient(c.w() / 2.0, c.h() * 0.3, r, cv::BG_GLOW, cv::BG_BASE);
}

/// A screen coming in over the one below (`push`), or going away from it.
/// The front screen grows from a little smaller, turned slightly, and fades
/// in, while the one behind sinks back and darkens.
struct Move {
    push: bool,
    start: f64,
    /// The screen that went away, as it last looked.
    gone: Option<Target>,
}

pub struct App {
    ctx: Ctx,
    stack: Vec<Box<dyn Screen>>,
    moving: Option<Move>,
    front: Option<Target>,
}

impl App {
    pub fn new() -> App {
        let c = Canvas::now();
        let ctx = Ctx::new(c.px_scale());
        App { ctx, stack: vec![Box::new(browse::Browse::home())], moving: None, front: None }
    }

    /// A target the size of the screen, made again when the window changed.
    fn target(slot: &mut Option<Target>, c: &Canvas) -> Target {
        let s = c.px_scale();
        let (w, h) = ((c.w() * s).round().max(1.0) as i32, (c.h() * s).round().max(1.0) as i32);
        match slot.take() {
            Some(t) if t.width() == w && t.height() == h => t,
            _ => Target::new(w as u32, h as u32),
        }
    }

    /// Draws `screen` on its background into `target`.
    fn paint(ctx: &mut Ctx, screen: &mut dyn Screen, target: &mut Target, c: &Canvas) {
        let tc = Canvas::for_target(c.w(), c.h(), c.px_scale());
        target.paint(cv::BLACK, || {
            background(&tc);
            screen.draw(ctx, &tc);
        });
    }

    /// One frame. False to quit.
    pub fn frame(&mut self) -> bool {
        let c = Canvas::now();
        let text_mode = self.stack.last().is_some_and(|s| s.text_mode());
        let ctx = &mut self.ctx;
        ctx.text.resize(c.px_scale());
        ctx.covers.resize(c.px_scale());
        ctx.dt = unsafe { ffi::GetFrameTime() }.min(0.1);
        ctx.time = unsafe { ffi::GetTime() };
        ctx.input.poll(ctx.dt, ctx.time, text_mode);
        ctx.poll_scan();
        ctx.poll_downloads();
        ctx.poll_tf2();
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
                ctx.volume_until = ctx.time + VOLUME_SECONDS;
            }
        }

        let Some(top) = self.stack.last_mut() else { return false };
        let nav = top.update(ctx);
        let hold = top.hold();
        ctx.power.set(hold);
        match nav {
            Nav::Stay => {}
            Nav::Push(screen) => {
                self.stack.push(screen);
                self.moving = Some(Move { push: true, start: self.ctx.time, gone: None });
            }
            Nav::Pop => {
                let Some(mut old) = self.stack.pop() else { return false };
                let gone = if old.dark() || self.stack.is_empty() {
                    None
                } else {
                    let c = Canvas::now();
                    let mut target = Self::target(&mut None, &c);
                    old.prepare(&mut self.ctx, &c);
                    Self::paint(&mut self.ctx, old.as_mut(), &mut target, &c);
                    Some(target)
                };
                old.close(&mut self.ctx);
                match self.stack.last_mut() {
                    Some(below) => below.resume(&mut self.ctx),
                    None => return false,
                }
                self.moving = gone.is_some().then(|| Move { push: false, start: self.ctx.time, gone });
            }
        }
        self.draw();
        if let (Some(end), Some(path)) = (self.ctx.input.script_end(), std::env::var_os("SHELF_CAPTURE")) {
            let delay = std::env::var("SHELF_CAPTURE_DELAY").ok().and_then(|s| s.parse().ok()).unwrap_or(1.5);
            if self.ctx.time > end + delay {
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
        let c = Canvas::now();
        let dark = self.stack.last().is_some_and(|s| s.dark());
        let n = self.stack.len();
        let shown = if self.moving.is_some() && n >= 2 { n - 2 } else { n.saturating_sub(1) };
        for screen in &mut self.stack[shown..] {
            screen.prepare(&mut self.ctx, &c);
        }
        let t = self.moving.as_ref().map_or(1.0, |m| ((self.ctx.time - m.start) / MOVE_SECONDS) as f32);
        if t >= 1.0 || dark {
            self.moving = None;
        }
        let pushing = self.moving.as_ref().is_some_and(|m| m.push) && self.stack.len() >= 2;
        if pushing {
            let mut front = Self::target(&mut self.front, &c);
            if let Some(top) = self.stack.last_mut() {
                Self::paint(&mut self.ctx, top.as_mut(), &mut front, &c);
            }
            self.front = Some(front);
        }
        let ctx = &mut self.ctx;
        unsafe {
            ffi::BeginDrawing();
            ffi::ClearBackground(if dark { cv::BLACK } else { cv::BG_BASE });
        }
        match &self.moving {
            _ if dark => {
                if let Some(top) = self.stack.last_mut() {
                    top.draw(ctx, &c);
                }
            }
            Some(m) => {
                let e = ease_out_cubic(t);
                let (behind, shown, k, turn, front) = if pushing {
                    (n - 2, e, lerp(0.9, 1.0, e), lerp(9.0, 0.0, e), self.front.as_ref())
                } else {
                    (n - 1, 1.0 - e, lerp(1.0, 0.9, e), lerp(0.0, -9.0, e), m.gone.as_ref())
                };
                background(&c);
                let back = c.zoomed(lerp(1.0, 1.06, shown), c.w() / 2.0, c.h() / 2.0, 0.0);
                self.stack[behind].draw(ctx, &back);
                c.fill(0.0, 0.0, c.w(), c.h(), 0.0, alpha(cv::BLACK, 0.5 * shown));
                if let Some(front) = front {
                    let tint = alpha(cv::WHITE, shown);
                    c.turned(&front.rt.texture, c.w() / 2.0, c.h() / 2.0, c.w() * k, c.h() * k, turn, tint, true);
                }
            }
            None => {
                background(&c);
                if let Some(top) = self.stack.last_mut() {
                    top.draw(ctx, &c);
                }
            }
        }
        if !dark {
            if ctx.time < ctx.volume_until {
                let a = widgets::fade(ctx.time, ctx.volume_until, VOLUME_SECONDS);
                widgets::volume(ctx, &c, ctx.volume.level(), a);
            }
            if let Some((s, until)) = &ctx.toast {
                if ctx.time < *until {
                    let a = widgets::fade(ctx.time, *until, TOAST_SECONDS);
                    widgets::toast(ctx, &c, s, a);
                }
            }
        }
        profile::note_flush();
        unsafe { ffi::EndDrawing() };
        unsafe { ffi::SetTargetFPS(if dark { 15 } else { 60 }) };
    }

    pub fn fixed_textures(&self) -> usize {
        self.ctx.covers.fixed_count()
    }

    pub fn script_done(&self) -> bool {
        self.ctx.input.script_end().is_none_or(|end| self.ctx.time > end + 0.5)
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
