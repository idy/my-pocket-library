//! Audio and video playback:
//! - On Gizlet OS / Linux, GStreamer loaded at run time (`playbin` +
//!   `scaletempo` + `appsink`), using Gizlet runtime 1's GStreamer plugins.
//! - On macOS, native AVFoundation (`src/media_macos.m`) with zero external
//!   dependencies, falling back to GStreamer (if installed) for containers
//!   AVFoundation does not decode (e.g. `.ogg`, `.opus`, `.mkv`, `.webm`).
//! - On Windows, native Media Foundation (`src/media_windows.cpp`,
//!   `IMFMediaEngine` + `IWICBitmap`) with zero external dependencies, falling
//!   back to GStreamer (if installed) for unsupported containers.

use libloading::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type GBool = c_int;
type Ptr = *mut c_void;

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

#[repr(C)]
struct MapInfo {
    memory: Ptr,
    flags: c_int,
    data: *mut u8,
    size: usize,
    maxsize: usize,
    user_data: [Ptr; 4],
    reserved: [Ptr; 4],
}

const STATE_NULL: c_int = 1;
const STATE_PAUSED: c_int = 3;
const STATE_PLAYING: c_int = 4;
const FORMAT_TIME: c_int = 3;
const SEEK_FLUSH: c_int = 1;
const SEEK_ACCURATE: c_int = 2;
const SEEK_SET: c_int = 1;
const SEEK_NONE: c_int = 0;
const MESSAGE_EOS: c_uint = 1;
const MESSAGE_ERROR: c_uint = 2;
const MAP_READ: c_int = 1;
const FLAG_VIDEO: c_uint = 0x1;
const FLAG_TEXT: c_uint = 0x4;
const SECOND: f64 = 1e9;

struct Api {
    _libs: Vec<Library>,
    init_check: unsafe extern "C" fn(*mut c_int, *mut c_void, *mut *mut GError) -> GBool,
    factory_make: unsafe extern "C" fn(*const c_char, *const c_char) -> Ptr,
    parse_bin: unsafe extern "C" fn(*const c_char, GBool, *mut *mut GError) -> Ptr,
    bin_get_by_name: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    object_set: unsafe extern "C" fn(Ptr, *const c_char, ...),
    object_get: unsafe extern "C" fn(Ptr, *const c_char, ...),
    set_state: unsafe extern "C" fn(Ptr, c_int) -> c_int,
    query_position: unsafe extern "C" fn(Ptr, c_int, *mut i64) -> GBool,
    query_duration: unsafe extern "C" fn(Ptr, c_int, *mut i64) -> GBool,
    seek: unsafe extern "C" fn(Ptr, f64, c_int, c_int, c_int, i64, c_int, i64) -> GBool,
    get_bus: unsafe extern "C" fn(Ptr) -> Ptr,
    bus_pop_filtered: unsafe extern "C" fn(Ptr, c_uint) -> Ptr,
    parse_error: unsafe extern "C" fn(Ptr, *mut *mut GError, *mut *mut c_char),
    mini_object_unref: unsafe extern "C" fn(Ptr),
    object_unref: unsafe extern "C" fn(Ptr),
    error_free: unsafe extern "C" fn(*mut GError),
    g_free: unsafe extern "C" fn(Ptr),
    filename_to_uri: unsafe extern "C" fn(*const c_char, *mut *mut GError) -> *mut c_char,
    try_pull_sample: unsafe extern "C" fn(Ptr, u64) -> Ptr,
    sample_get_buffer: unsafe extern "C" fn(Ptr) -> Ptr,
    sample_get_caps: unsafe extern "C" fn(Ptr) -> Ptr,
    caps_get_structure: unsafe extern "C" fn(Ptr, c_uint) -> Ptr,
    structure_get_int: unsafe extern "C" fn(Ptr, *const c_char, *mut c_int) -> GBool,
    buffer_map: unsafe extern "C" fn(Ptr, *mut MapInfo, c_int) -> GBool,
    buffer_unmap: unsafe extern "C" fn(Ptr, *mut MapInfo),
}

// The API's function pointers are only called from the thread that owns a
// Player; GStreamer itself is thread-safe.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

fn library_names() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["libgstreamer-1.0.0.dylib", "libgstapp-1.0.0.dylib", "libgobject-2.0.0.dylib", "libglib-2.0.0.dylib"]
    } else if cfg!(windows) {
        &["gstreamer-1.0-0.dll", "gstapp-1.0-0.dll", "gobject-2.0-0.dll", "glib-2.0-0.dll"]
    } else {
        &["libgstreamer-1.0.so.0", "libgstapp-1.0.so.0", "libgobject-2.0.so.0", "libglib-2.0.so.0"]
    }
}

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("SHELF_GST_LIB").map(|d| vec![d.into()]).unwrap_or_default();
    if cfg!(target_os = "macos") {
        dirs.extend(
            ["/opt/homebrew/lib", "/usr/local/lib", "/Library/Frameworks/GStreamer.framework/Libraries"]
                .map(PathBuf::from),
        );
    }
    dirs
}

fn open_library(name: &str) -> Option<Library> {
    for dir in search_dirs() {
        let path = dir.join(name);
        if path.exists() {
            if let Ok(lib) = unsafe { Library::new(&path) } {
                return Some(lib);
            }
        }
    }
    unsafe { Library::new(name) }.ok()
}

impl Api {
    fn load() -> Result<Api, String> {
        let mut libs = Vec::new();
        for name in library_names() {
            libs.push(open_library(name).ok_or_else(|| format!("{name} not found"))?);
        }
        unsafe fn find<T: Copy>(libs: &[Library], name: &str) -> Result<T, String> {
            for lib in libs {
                if let Ok(sym) = lib.get::<T>(name.as_bytes()) {
                    return Ok(*sym);
                }
            }
            Err(format!("{name} missing"))
        }
        unsafe {
            Ok(Api {
                init_check: find(&libs, "gst_init_check")?,
                factory_make: find(&libs, "gst_element_factory_make")?,
                parse_bin: find(&libs, "gst_parse_bin_from_description")?,
                bin_get_by_name: find(&libs, "gst_bin_get_by_name")?,
                object_set: find(&libs, "g_object_set")?,
                object_get: find(&libs, "g_object_get")?,
                set_state: find(&libs, "gst_element_set_state")?,
                query_position: find(&libs, "gst_element_query_position")?,
                query_duration: find(&libs, "gst_element_query_duration")?,
                seek: find(&libs, "gst_element_seek")?,
                get_bus: find(&libs, "gst_element_get_bus")?,
                bus_pop_filtered: find(&libs, "gst_bus_pop_filtered")?,
                parse_error: find(&libs, "gst_message_parse_error")?,
                mini_object_unref: find(&libs, "gst_mini_object_unref")?,
                object_unref: find(&libs, "gst_object_unref")?,
                error_free: find(&libs, "g_error_free")?,
                g_free: find(&libs, "g_free")?,
                filename_to_uri: find(&libs, "gst_filename_to_uri")?,
                try_pull_sample: find(&libs, "gst_app_sink_try_pull_sample")?,
                sample_get_buffer: find(&libs, "gst_sample_get_buffer")?,
                sample_get_caps: find(&libs, "gst_sample_get_caps")?,
                caps_get_structure: find(&libs, "gst_caps_get_structure")?,
                structure_get_int: find(&libs, "gst_structure_get_int")?,
                buffer_map: find(&libs, "gst_buffer_map")?,
                buffer_unmap: find(&libs, "gst_buffer_unmap")?,
                _libs: libs,
            })
        }
    }

    unsafe fn take_error(&self, err: *mut GError) -> String {
        if err.is_null() {
            return "unknown error".into();
        }
        let message = if (*err).message.is_null() {
            "unknown error".into()
        } else {
            CStr::from_ptr((*err).message).to_string_lossy().into_owned()
        };
        (self.error_free)(err);
        message
    }
}

static API: OnceLock<Result<Api, String>> = OnceLock::new();

fn api() -> Result<&'static Api, String> {
    API.get_or_init(|| {
        let api = Api::load()?;
        let mut err: *mut GError = std::ptr::null_mut();
        if unsafe { (api.init_check)(std::ptr::null_mut(), std::ptr::null_mut(), &mut err) } == 0 {
            return Err(unsafe { api.take_error(err) });
        }
        Ok(api)
    })
    .as_ref()
    .map_err(Clone::clone)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::Frame;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::path::Path;

    extern "C" {
        fn shelf_mac_player_open(
            path: *const c_char,
            video: c_int,
            start: f64,
            play: c_int,
            err_buf: *mut c_char,
            err_len: usize,
        ) -> *mut c_void;
        fn shelf_mac_player_destroy(p: *mut c_void);
        fn shelf_mac_player_update(p: *mut c_void);
        fn shelf_mac_player_set_playing(p: *mut c_void, play: c_int);
        fn shelf_mac_player_set_rate(p: *mut c_void, rate: f64);
        fn shelf_mac_player_set_volume(p: *mut c_void, volume: f64);
        fn shelf_mac_player_seek(p: *mut c_void, sec: f64);
        fn shelf_mac_player_position(p: *mut c_void) -> f64;
        fn shelf_mac_player_duration(p: *mut c_void) -> f64;
        fn shelf_mac_player_ended(p: *mut c_void) -> c_int;
        fn shelf_mac_player_error(p: *mut c_void, buf: *mut c_char, len: usize) -> c_int;
        fn shelf_mac_player_copy_frame(
            p: *mut c_void,
            w_out: *mut c_int,
            h_out: *mut c_int,
            rgba_out: *mut *mut u8,
        ) -> c_int;
        fn shelf_mac_free_buf(buf: *mut u8);
    }

    pub fn prefers_native(path: &Path) -> bool {
        matches!(
            path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
            Some("mp3" | "m4a" | "aac" | "wav" | "aif" | "aiff" | "caf" | "flac" | "mp4" | "m4v" | "mov")
        )
    }

    pub struct MacPlayer {
        raw: *mut c_void,
        rate: f64,
        playing: bool,
        duration: Option<f64>,
        last_position: f64,
        eos: bool,
        error: Option<String>,
    }

    impl MacPlayer {
        pub fn open(path: &Path, video: bool, start: f64, play: bool) -> Result<MacPlayer, String> {
            let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
            let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            let mut err = [0 as c_char; 256];
            let raw = unsafe {
                shelf_mac_player_open(cpath.as_ptr(), c_int::from(video), start, c_int::from(play), err.as_mut_ptr(), err.len())
            };
            if raw.is_null() {
                let msg = unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
                return Err(if msg.is_empty() { "AVFoundation failed to open file".into() } else { msg });
            }
            let d = unsafe { shelf_mac_player_duration(raw) };
            Ok(MacPlayer {
                raw,
                rate: 1.0,
                playing: play,
                duration: (d > 0.0).then_some(d),
                last_position: start.max(0.0),
                eos: false,
                error: None,
            })
        }

        pub fn update(&mut self) {
            unsafe {
                shelf_mac_player_update(self.raw);
                if self.error.is_none() {
                    let mut buf = [0 as c_char; 256];
                    if shelf_mac_player_error(self.raw, buf.as_mut_ptr(), buf.len()) != 0 {
                        self.error = Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
                    }
                }
                if self.duration.is_none() {
                    let d = shelf_mac_player_duration(self.raw);
                    if d > 0.0 {
                        self.duration = Some(d);
                    }
                }
                self.last_position = shelf_mac_player_position(self.raw);
                self.eos = shelf_mac_player_ended(self.raw) != 0;
            }
        }

        pub fn frame(&mut self) -> Option<Frame> {
            let (mut w, mut h): (c_int, c_int) = (0, 0);
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let ok = unsafe { shelf_mac_player_copy_frame(self.raw, &mut w, &mut h, &mut ptr) };
            if ok == 0 || ptr.is_null() || w <= 0 || h <= 0 {
                return None;
            }
            let len = w as usize * h as usize * 4;
            let rgba = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
            unsafe { shelf_mac_free_buf(ptr) };
            Some(Frame { width: w, height: h, rgba })
        }

        pub fn playing(&self) -> bool {
            self.playing
        }

        pub fn set_playing(&mut self, play: bool) {
            if play == self.playing {
                return;
            }
            if play && self.eos {
                self.eos = false;
                self.last_position = 0.0;
            }
            self.playing = play;
            unsafe { shelf_mac_player_set_playing(self.raw, c_int::from(play)) };
        }

        pub fn position(&self) -> f64 {
            self.last_position
        }

        pub fn duration(&self) -> Option<f64> {
            self.duration
        }

        pub fn seek(&mut self, sec: f64) {
            let sec = match self.duration {
                Some(d) => sec.clamp(0.0, (d - 0.25).max(0.0)),
                None => sec.max(0.0),
            };
            self.eos = false;
            self.last_position = sec;
            unsafe { shelf_mac_player_seek(self.raw, sec) };
        }

        pub fn rate(&self) -> f64 {
            self.rate
        }

        pub fn set_rate(&mut self, rate: f64) {
            if (rate - self.rate).abs() < 1e-3 {
                return;
            }
            self.rate = rate;
            unsafe { shelf_mac_player_set_rate(self.raw, rate) };
        }

        pub fn set_volume(&mut self, volume: f64) {
            unsafe { shelf_mac_player_set_volume(self.raw, volume.clamp(0.0, 1.0)) };
        }

        pub fn ended(&self) -> bool {
            self.eos
        }

        pub fn error(&self) -> Option<&str> {
            self.error.as_deref()
        }
    }

    impl Drop for MacPlayer {
        fn drop(&mut self) {
            unsafe { shelf_mac_player_destroy(self.raw) };
        }
    }
}

#[cfg(windows)]
mod windows_mf {
    use super::Frame;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::path::Path;

    extern "C" {
        fn shelf_win_media_available() -> c_int;
        fn shelf_win_player_open(
            path: *const c_char,
            video: c_int,
            start: f64,
            play: c_int,
            err_buf: *mut c_char,
            err_len: usize,
        ) -> *mut c_void;
        fn shelf_win_player_destroy(p: *mut c_void);
        fn shelf_win_player_update(p: *mut c_void);
        fn shelf_win_player_set_playing(p: *mut c_void, play: c_int);
        fn shelf_win_player_set_rate(p: *mut c_void, rate: f64);
        fn shelf_win_player_set_volume(p: *mut c_void, volume: f64);
        fn shelf_win_player_seek(p: *mut c_void, sec: f64);
        fn shelf_win_player_position(p: *mut c_void) -> f64;
        fn shelf_win_player_duration(p: *mut c_void) -> f64;
        fn shelf_win_player_ended(p: *mut c_void) -> c_int;
        fn shelf_win_player_error(p: *mut c_void, buf: *mut c_char, len: usize) -> c_int;
        fn shelf_win_player_copy_frame(
            p: *mut c_void,
            w_out: *mut c_int,
            h_out: *mut c_int,
            rgba_out: *mut *mut u8,
        ) -> c_int;
        fn shelf_win_free_buf(buf: *mut u8);
    }

    pub fn available() -> bool {
        unsafe { shelf_win_media_available() != 0 }
    }

    pub fn prefers_native(path: &Path) -> bool {
        matches!(
            path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
            Some("mp3" | "m4a" | "aac" | "wav" | "flac" | "wma" | "mp4" | "m4v" | "mov" | "wmv" | "avi")
        )
    }

    pub struct WinPlayer {
        raw: *mut c_void,
        rate: f64,
        playing: bool,
        duration: Option<f64>,
        last_position: f64,
        eos: bool,
        error: Option<String>,
    }

    impl WinPlayer {
        pub fn open(path: &Path, video: bool, start: f64, play: bool) -> Result<WinPlayer, String> {
            let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
            let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            let mut err = [0 as c_char; 256];
            let raw = unsafe {
                shelf_win_player_open(cpath.as_ptr(), c_int::from(video), start, c_int::from(play), err.as_mut_ptr(), err.len())
            };
            if raw.is_null() {
                let msg = unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
                return Err(if msg.is_empty() { "Media Foundation failed to open file".into() } else { msg });
            }
            let d = unsafe { shelf_win_player_duration(raw) };
            Ok(WinPlayer {
                raw,
                rate: 1.0,
                playing: play,
                duration: (d > 0.0).then_some(d),
                last_position: start.max(0.0),
                eos: false,
                error: None,
            })
        }

        pub fn update(&mut self) {
            unsafe {
                shelf_win_player_update(self.raw);
                if self.error.is_none() {
                    let mut buf = [0 as c_char; 256];
                    if shelf_win_player_error(self.raw, buf.as_mut_ptr(), buf.len()) != 0 {
                        self.error = Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
                    }
                }
                if self.duration.is_none() {
                    let d = shelf_win_player_duration(self.raw);
                    if d > 0.0 {
                        self.duration = Some(d);
                    }
                }
                self.last_position = shelf_win_player_position(self.raw);
                self.eos = shelf_win_player_ended(self.raw) != 0;
            }
        }

        pub fn frame(&mut self) -> Option<Frame> {
            let (mut w, mut h): (c_int, c_int) = (0, 0);
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let ok = unsafe { shelf_win_player_copy_frame(self.raw, &mut w, &mut h, &mut ptr) };
            if ok == 0 || ptr.is_null() || w <= 0 || h <= 0 {
                return None;
            }
            let len = w as usize * h as usize * 4;
            let rgba = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
            unsafe { shelf_win_free_buf(ptr) };
            Some(Frame { width: w, height: h, rgba })
        }

        pub fn playing(&self) -> bool {
            self.playing
        }

        pub fn set_playing(&mut self, play: bool) {
            if play == self.playing {
                return;
            }
            if play && self.eos {
                self.eos = false;
                self.last_position = 0.0;
            }
            self.playing = play;
            unsafe { shelf_win_player_set_playing(self.raw, c_int::from(play)) };
        }

        pub fn position(&self) -> f64 {
            self.last_position
        }

        pub fn duration(&self) -> Option<f64> {
            self.duration
        }

        pub fn seek(&mut self, sec: f64) {
            let sec = match self.duration {
                Some(d) => sec.clamp(0.0, (d - 0.25).max(0.0)),
                None => sec.max(0.0),
            };
            self.eos = false;
            self.last_position = sec;
            unsafe { shelf_win_player_seek(self.raw, sec) };
        }

        pub fn rate(&self) -> f64 {
            self.rate
        }

        pub fn set_rate(&mut self, rate: f64) {
            if (rate - self.rate).abs() < 1e-3 {
                return;
            }
            self.rate = rate;
            unsafe { shelf_win_player_set_rate(self.raw, rate) };
        }

        pub fn set_volume(&mut self, volume: f64) {
            unsafe { shelf_win_player_set_volume(self.raw, volume.clamp(0.0, 1.0)) };
        }

        pub fn ended(&self) -> bool {
            self.eos
        }

        pub fn error(&self) -> Option<&str> {
            self.error.as_deref()
        }
    }

    impl Drop for WinPlayer {
        fn drop(&mut self) {
            unsafe { shelf_win_player_destroy(self.raw) };
        }
    }
}

/// Whether media playback is available on this system, and why not.
pub fn available() -> Result<(), String> {
    if std::env::var("SHELF_MEDIA_BACKEND").ok().as_deref() == Some("gst") {
        return api().map(|_| ());
    }
    #[cfg(target_os = "macos")]
    {
        Ok(())
    }
    #[cfg(windows)]
    {
        if windows_mf::available() {
            return Ok(());
        }
        api().map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        api().map(|_| ())
    }
}

/// One video frame, RGBA without row padding.
pub struct Frame {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

struct GstPlayer {
    api: &'static Api,
    pipeline: Ptr,
    bus: Ptr,
    sink: Ptr,
    rate: f64,
    /// A start position to seek to once the stream allows it.
    pending: Option<f64>,
    playing: bool,
    duration: Option<f64>,
    last_position: f64,
    eos: bool,
    error: Option<String>,
}

impl GstPlayer {
    fn open(path: &Path, video: bool, start: f64, play: bool) -> Result<GstPlayer, String> {
        let api = api()?;
        let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
        let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        unsafe {
            let mut err: *mut GError = std::ptr::null_mut();
            let uri = (api.filename_to_uri)(cpath.as_ptr(), &mut err);
            if uri.is_null() {
                return Err(api.take_error(err));
            }
            let pipeline = (api.factory_make)(c"playbin".as_ptr(), c"shelf".as_ptr());
            if pipeline.is_null() {
                (api.g_free)(uri.cast());
                return Err("GStreamer has no playbin".into());
            }
            (api.object_set)(pipeline, c"uri".as_ptr(), uri, std::ptr::null::<c_char>());
            (api.g_free)(uri.cast());
            let mut flags: c_uint = 0;
            (api.object_get)(pipeline, c"flags".as_ptr(), &mut flags as *mut c_uint, std::ptr::null::<c_char>());
            flags &= !FLAG_TEXT;
            if !video {
                flags &= !FLAG_VIDEO;
            }
            (api.object_set)(pipeline, c"flags".as_ptr(), flags, std::ptr::null::<c_char>());
            let mut sink = std::ptr::null_mut();
            if video {
                let description = c"videoconvert ! videoscale ! video/x-raw,format=RGBA,pixel-aspect-ratio=1/1,width=[2,640],height=[2,480] ! appsink name=frames max-buffers=2 drop=true";
                let mut err: *mut GError = std::ptr::null_mut();
                let bin = (api.parse_bin)(description.as_ptr(), 1, &mut err);
                if bin.is_null() {
                    (api.set_state)(pipeline, STATE_NULL);
                    (api.object_unref)(pipeline);
                    return Err(api.take_error(err));
                }
                (api.object_set)(pipeline, c"video-sink".as_ptr(), bin, std::ptr::null::<c_char>());
                sink = (api.bin_get_by_name)(bin, c"frames".as_ptr());
            }
            let tempo = (api.factory_make)(c"scaletempo".as_ptr(), std::ptr::null());
            if !tempo.is_null() {
                (api.object_set)(pipeline, c"audio-filter".as_ptr(), tempo, std::ptr::null::<c_char>());
            }
            let bus = (api.get_bus)(pipeline);
            (api.set_state)(pipeline, if play { STATE_PLAYING } else { STATE_PAUSED });
            Ok(GstPlayer {
                api,
                pipeline,
                bus,
                sink,
                rate: 1.0,
                pending: (start > 0.5).then_some(start),
                playing: play,
                duration: None,
                last_position: start.max(0.0),
                eos: false,
                error: None,
            })
        }
    }

    fn update(&mut self) {
        unsafe {
            loop {
                let msg = (self.api.bus_pop_filtered)(self.bus, MESSAGE_EOS);
                if msg.is_null() {
                    break;
                }
                self.eos = true;
                (self.api.mini_object_unref)(msg);
            }
            loop {
                let msg = (self.api.bus_pop_filtered)(self.bus, MESSAGE_ERROR);
                if msg.is_null() {
                    break;
                }
                let mut err: *mut GError = std::ptr::null_mut();
                let mut debug: *mut c_char = std::ptr::null_mut();
                (self.api.parse_error)(msg, &mut err, &mut debug);
                if !debug.is_null() {
                    (self.api.g_free)(debug.cast());
                }
                self.error = Some(self.api.take_error(err));
                (self.api.mini_object_unref)(msg);
            }
            if self.duration.is_none() {
                let mut d: i64 = 0;
                if (self.api.query_duration)(self.pipeline, FORMAT_TIME, &mut d) != 0 && d > 0 {
                    self.duration = Some(d as f64 / SECOND);
                }
            }
            if let Some(start) = self.pending {
                if self.duration.is_some() && self.do_seek(start) {
                    self.pending = None;
                }
            }
            let mut p: i64 = 0;
            if self.pending.is_none() && (self.api.query_position)(self.pipeline, FORMAT_TIME, &mut p) != 0 && p >= 0 {
                self.last_position = p as f64 / SECOND;
            }
        }
    }

    unsafe fn do_seek(&mut self, sec: f64) -> bool {
        let target = (sec.max(0.0) * SECOND) as i64;
        (self.api.seek)(
            self.pipeline,
            self.rate,
            FORMAT_TIME,
            SEEK_FLUSH | SEEK_ACCURATE,
            SEEK_SET,
            target,
            SEEK_NONE,
            -1,
        ) != 0
    }

    fn frame(&mut self) -> Option<Frame> {
        if self.sink.is_null() {
            return None;
        }
        unsafe {
            let mut newest: Ptr = std::ptr::null_mut();
            loop {
                let sample = (self.api.try_pull_sample)(self.sink, 0);
                if sample.is_null() {
                    break;
                }
                if !newest.is_null() {
                    (self.api.mini_object_unref)(newest);
                }
                newest = sample;
            }
            if newest.is_null() {
                return None;
            }
            let frame = self.read_sample(newest);
            (self.api.mini_object_unref)(newest);
            frame
        }
    }

    unsafe fn read_sample(&self, sample: Ptr) -> Option<Frame> {
        let caps = (self.api.sample_get_caps)(sample);
        let buffer = (self.api.sample_get_buffer)(sample);
        if caps.is_null() || buffer.is_null() {
            return None;
        }
        let s = (self.api.caps_get_structure)(caps, 0);
        let (mut w, mut h): (c_int, c_int) = (0, 0);
        if (self.api.structure_get_int)(s, c"width".as_ptr(), &mut w) == 0
            || (self.api.structure_get_int)(s, c"height".as_ptr(), &mut h) == 0
            || w <= 0
            || h <= 0
        {
            return None;
        }
        let mut map: MapInfo = std::mem::zeroed();
        if (self.api.buffer_map)(buffer, &mut map, MAP_READ) == 0 {
            return None;
        }
        let len = w as usize * h as usize * 4;
        let frame = (map.size >= len && !map.data.is_null()).then(|| Frame {
            width: w,
            height: h,
            rgba: std::slice::from_raw_parts(map.data, len).to_vec(),
        });
        (self.api.buffer_unmap)(buffer, &mut map);
        frame
    }

    fn playing(&self) -> bool {
        self.playing
    }

    fn set_playing(&mut self, play: bool) {
        if play == self.playing {
            return;
        }
        if play && self.eos {
            self.seek(0.0);
        }
        self.playing = play;
        unsafe { (self.api.set_state)(self.pipeline, if play { STATE_PLAYING } else { STATE_PAUSED }) };
    }

    fn position(&self) -> f64 {
        self.pending.unwrap_or(self.last_position)
    }

    fn duration(&self) -> Option<f64> {
        self.duration
    }

    fn seek(&mut self, sec: f64) {
        let sec = match self.duration {
            Some(d) => sec.clamp(0.0, (d - 0.25).max(0.0)),
            None => sec.max(0.0),
        };
        self.eos = false;
        self.last_position = sec;
        if self.duration.is_none() || !unsafe { self.do_seek(sec) } {
            self.pending = Some(sec);
        }
    }

    fn rate(&self) -> f64 {
        self.rate
    }

    fn set_rate(&mut self, rate: f64) {
        if (rate - self.rate).abs() < 1e-3 {
            return;
        }
        self.rate = rate;
        let at = self.position();
        self.seek(at);
    }

    fn set_volume(&mut self, volume: f64) {
        unsafe {
            (self.api.object_set)(self.pipeline, c"volume".as_ptr(), volume.clamp(0.0, 1.0), std::ptr::null::<c_char>())
        };
    }

    fn ended(&self) -> bool {
        self.eos
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl Drop for GstPlayer {
    fn drop(&mut self) {
        unsafe {
            (self.api.set_state)(self.pipeline, STATE_NULL);
            if !self.sink.is_null() {
                (self.api.object_unref)(self.sink);
            }
            if !self.bus.is_null() {
                (self.api.object_unref)(self.bus);
            }
            (self.api.object_unref)(self.pipeline);
        }
    }
}

enum Backend {
    Gst(GstPlayer),
    #[cfg(target_os = "macos")]
    Mac(macos::MacPlayer),
    #[cfg(windows)]
    Win(windows_mf::WinPlayer),
}

pub struct Player {
    inner: Backend,
}

impl Player {
    /// Opens `path` at `start` seconds. Without `video`, only the sound is
    /// decoded.
    pub fn open(path: &Path, video: bool, start: f64, play: bool) -> Result<Player, String> {
        let forced = std::env::var("SHELF_MEDIA_BACKEND").ok();
        if forced.as_deref() == Some("gst") {
            return GstPlayer::open(path, video, start, play).map(|p| Player { inner: Backend::Gst(p) });
        }
        #[cfg(target_os = "macos")]
        {
            if forced.as_deref() == Some("native") || macos::prefers_native(path) {
                return macos::MacPlayer::open(path, video, start, play).map(|p| Player { inner: Backend::Mac(p) });
            }
            if let Ok(p) = GstPlayer::open(path, video, start, play) {
                return Ok(Player { inner: Backend::Gst(p) });
            }
            return macos::MacPlayer::open(path, video, start, play).map(|p| Player { inner: Backend::Mac(p) });
        }
        #[cfg(windows)]
        {
            if forced.as_deref() == Some("native") || windows_mf::prefers_native(path) {
                if let Ok(p) = windows_mf::WinPlayer::open(path, video, start, play) {
                    return Ok(Player { inner: Backend::Win(p) });
                }
            }
            if let Ok(p) = GstPlayer::open(path, video, start, play) {
                return Ok(Player { inner: Backend::Gst(p) });
            }
            return windows_mf::WinPlayer::open(path, video, start, play).map(|p| Player { inner: Backend::Win(p) });
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            GstPlayer::open(path, video, start, play).map(|p| Player { inner: Backend::Gst(p) })
        }
    }

    /// Reads the stream's messages and performs a waiting seek. Call once a frame.
    pub fn update(&mut self) {
        match &mut self.inner {
            Backend::Gst(p) => p.update(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.update(),
            #[cfg(windows)]
            Backend::Win(p) => p.update(),
        }
    }

    /// The newest decoded video frame since the last call.
    pub fn frame(&mut self) -> Option<Frame> {
        match &mut self.inner {
            Backend::Gst(p) => p.frame(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.frame(),
            #[cfg(windows)]
            Backend::Win(p) => p.frame(),
        }
    }

    pub fn playing(&self) -> bool {
        match &self.inner {
            Backend::Gst(p) => p.playing(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.playing(),
            #[cfg(windows)]
            Backend::Win(p) => p.playing(),
        }
    }

    pub fn set_playing(&mut self, play: bool) {
        match &mut self.inner {
            Backend::Gst(p) => p.set_playing(play),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.set_playing(play),
            #[cfg(windows)]
            Backend::Win(p) => p.set_playing(play),
        }
    }

    /// Seconds into the stream.
    pub fn position(&self) -> f64 {
        match &self.inner {
            Backend::Gst(p) => p.position(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.position(),
            #[cfg(windows)]
            Backend::Win(p) => p.position(),
        }
    }

    pub fn duration(&self) -> Option<f64> {
        match &self.inner {
            Backend::Gst(p) => p.duration(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.duration(),
            #[cfg(windows)]
            Backend::Win(p) => p.duration(),
        }
    }

    pub fn seek(&mut self, sec: f64) {
        match &mut self.inner {
            Backend::Gst(p) => p.seek(sec),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.seek(sec),
            #[cfg(windows)]
            Backend::Win(p) => p.seek(sec),
        }
    }

    pub fn rate(&self) -> f64 {
        match &self.inner {
            Backend::Gst(p) => p.rate(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.rate(),
            #[cfg(windows)]
            Backend::Win(p) => p.rate(),
        }
    }

    /// Plays at `rate` times the speed, keeping the pitch.
    pub fn set_rate(&mut self, rate: f64) {
        match &mut self.inner {
            Backend::Gst(p) => p.set_rate(rate),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.set_rate(rate),
            #[cfg(windows)]
            Backend::Win(p) => p.set_rate(rate),
        }
    }

    /// The player's own volume, 0–1, used where the system volume is not set.
    pub fn set_volume(&mut self, volume: f64) {
        match &mut self.inner {
            Backend::Gst(p) => p.set_volume(volume),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.set_volume(volume),
            #[cfg(windows)]
            Backend::Win(p) => p.set_volume(volume),
        }
    }

    /// Whether the stream played to its end.
    pub fn ended(&self) -> bool {
        match &self.inner {
            Backend::Gst(p) => p.ended(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.ended(),
            #[cfg(windows)]
            Backend::Win(p) => p.ended(),
        }
    }

    pub fn error(&self) -> Option<&str> {
        match &self.inner {
            Backend::Gst(p) => p.error(),
            #[cfg(target_os = "macos")]
            Backend::Mac(p) => p.error(),
            #[cfg(windows)]
            Backend::Win(p) => p.error(),
        }
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests {
    use super::*;

    fn write_silence_wav(path: &Path, sample_rate: u32, samples: u32) {
        let data_bytes = samples * 2;
        let riff_size = 36 + data_bytes;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_size.to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes()); // block align
        buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        buf.resize(44 + data_bytes as usize, 0);
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn native_desktop_player_opens_wav() {
        assert!(available().is_ok());
        let path = std::env::temp_dir().join(format!("shelf-native-test-{}.wav", std::process::id()));
        write_silence_wav(&path, 22050, 22050 / 2); // 0.5 s
        let mut p = Player::open(&path, false, 0.0, false).expect("native open");
        for _ in 0..40 {
            p.update();
            if p.duration().is_some() || p.error().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert_eq!(p.error(), None);
        if let Some(d) = p.duration() {
            assert!((d - 0.5).abs() < 0.15, "unexpected duration {d}");
        }
        p.set_rate(0.75);
        assert!((p.rate() - 0.75).abs() < 1e-3);
        p.set_volume(0.5);
        p.seek(0.1);
        drop(p);
        let _ = std::fs::remove_file(&path);
    }
}
