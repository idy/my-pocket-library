//! The online catalogue and its downloads.
//!
//! The catalogue, `pocket-dir.json`, describes the whole online library as
//! a list of folders (see tools/publish-library.py). Syncing it only makes
//! the library folder grow: each folder is created if it is missing and
//! gets the catalogue's `.pocket-dir.json` and cover; nothing already there
//! is removed. The shelf only ever reads the library folder.
//!
//! An album's episodes download one at a time, each into a hidden folder
//! beside it that is renamed into place once every file matches its
//! SHA-256, or all together from the album's pack, unpacked as it arrives.
//! An episode whose files the pack did not deliver whole is then fetched
//! on its own, so a pack cut off halfway keeps what it brought.

use crate::library::{Dir, Episode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

pub const CATALOG_URL: &str = "https://my-pocket-library.idy.dev/pocket-dir.json";

/// The catalogue to sync: `SHELF_CATALOG`, else the configured one, else
/// the official one.
pub fn catalog_url(configured: Option<&str>) -> String {
    std::env::var("SHELF_CATALOG")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| configured.map(str::to_string))
        .unwrap_or_else(|| CATALOG_URL.to_string())
}
pub const DESCRIPTOR: &str = ".pocket-dir.json";
/// In the library folder: the catalogue last synced, and when.
pub const SYNCED: &str = ".pocket-sync.json";
/// Room kept free on the card beyond what a download needs.
const SPARE: u64 = 32 << 20;
const INSTALLED: &str = ".pocket-installed";
const CATALOG_LIMIT: u64 = 16 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The server could not be reached or broke off.
    Network(String),
    /// The card lacks this many bytes.
    NoSpace(u64),
    /// A file did not match the catalogue, or could not be written.
    Broken(String),
}

type Result<T> = std::result::Result<T, Failure>;

/// What a download reports as it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// These many more bytes have come.
    Bytes(u64),
    /// An episode is now in place.
    Settled,
}

fn broken(e: impl std::fmt::Display) -> Failure {
    Failure::Broken(e.to_string())
}

#[derive(Deserialize)]
struct Catalog {
    version: u32,
    #[serde(default)]
    catalog: String,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    path: String,
    #[serde(default)]
    cover: Option<Cover>,
    #[serde(flatten)]
    dir: Dir,
}

#[derive(Deserialize)]
struct Cover {
    url: String,
    sha256: String,
    size: u64,
}

#[derive(Serialize)]
struct Synced<'a> {
    url: &'a str,
    catalog: &'a str,
    synced: i64,
}

/// Whether the library folder has never been synced.
pub fn never_synced(root: &Path) -> bool {
    !root.join(SYNCED).is_file()
}

/// `url` relative to the catalogue at `base`.
fn resolve(base: &str, url: &str) -> String {
    if url.contains("://") {
        return url.to_string();
    }
    match base.rfind('/') {
        Some(i) => format!("{}{}", &base[..=i], url.trim_start_matches('/')),
        None => url.to_string(),
    }
}

/// A path inside the library, from the catalogue: plain names only.
fn inside(path: &str) -> Option<PathBuf> {
    path.split('/').all(|part| plain_name(part) && !part.starts_with('.')).then(|| PathBuf::from(path))
}

/// A file or folder name from the catalogue.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && matches!(Path::new(name).components().next(), Some(Component::Normal(_)))
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn valid_episode(episode: &Episode) -> bool {
    let mut names = HashSet::new();
    plain_name(&episode.dir)
        && !episode.dir.starts_with('.')
        && !episode.files.is_empty()
        && episode.files.iter().all(|file| {
            plain_name(&file.name)
                && (!file.name.starts_with('.') || matches!(file.name.as_str(), ".material.json" | ".subtitles.srt"))
                && names.insert(file.name.to_lowercase())
        })
}

fn managed_path(root: &Path, rel: &Path) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for part in rel {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(broken(format!("{} is not a library directory", path.display()))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(broken(error)),
        }
    }
    Ok(path)
}

fn open(url: &str) -> Result<Box<dyn Read + Send>> {
    #[cfg(test)]
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::File::open(path).map(|f| Box::new(f) as Box<dyn Read + Send>).map_err(|e| Failure::Network(e.to_string()));
    }
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30)))
        .build();
    let agent: ureq::Agent = config.into();
    match agent.get(url).call() {
        Ok(response) => Ok(Box::new(response.into_body().into_reader())),
        Err(e) => Err(Failure::Network(e.to_string())),
    }
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn file_sha(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).ok()?;
    Some(hex(&hasher.finalize()))
}

/// Copies `from` into `to`, reporting each block, and checks its SHA-256.
fn copy_checked(from: &mut dyn Read, to: &Path, size: u64, sha256: &str, progress: &dyn Fn(Step)) -> Result<()> {
    let mut out = fs::File::create_new(to).map_err(broken)?;
    let mut hasher = Sha256::new();
    let mut remaining = size;
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Failure::Network(e.to_string())),
        };
        remaining = remaining.checked_sub(n as u64).ok_or_else(|| broken("download exceeds its declared size"))?;
        out.write_all(&buf[..n]).map_err(broken)?;
        hasher.update(&buf[..n]);
        progress(Step::Bytes(n as u64));
    }
    out.flush().map_err(broken)?;
    let got = hex(&hasher.finalize());
    if remaining != 0 || !got.eq_ignore_ascii_case(sha256) {
        return Err(Failure::Broken(format!("{} does not match the catalogue", to.display())));
    }
    Ok(())
}

/// Downloads `url` to `dest` through a hidden file beside it.
fn download(url: &str, size: u64, sha256: &str, dest: &Path, progress: &dyn Fn(Step)) -> Result<()> {
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dest.with_file_name(format!(".{name}.part"));
    let mut from = open(url)?;
    let _ = fs::remove_file(&tmp);
    let result =
        copy_checked(&mut from, &tmp, size, sha256, progress).and_then(|()| crate::replace_file(&tmp, dest).map_err(broken));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_if_changed(path: &Path, text: &str) -> Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    let tmp = path.with_extension("json.part");
    let _ = fs::remove_file(&tmp);
    fs::File::create_new(&tmp).and_then(|mut file| file.write_all(text.as_bytes())).map_err(broken)?;
    crate::replace_file(&tmp, path).map_err(broken)
}

/// Syncs the catalogue at `url` into the library folder `root`, creating
/// what is missing and updating descriptions and covers. Returns how many
/// folders the catalogue holds.
pub fn sync(url: &str, root: &Path, now: i64) -> Result<usize> {
    let mut text = String::new();
    open(url)?.take(CATALOG_LIMIT + 1).read_to_string(&mut text).map_err(|e| Failure::Network(e.to_string()))?;
    if text.len() as u64 > CATALOG_LIMIT {
        return Err(broken("catalogue exceeds its size limit"));
    }
    let catalog: Catalog = serde_json::from_str(&text).map_err(broken)?;
    if catalog.version != 1 {
        return Err(broken("unsupported catalogue version"));
    }
    let mut count = 0;
    for node in catalog.nodes {
        let Some(rel) = inside(&node.path) else { continue };
        let dir = managed_path(root, &rel)?;
        std::fs::create_dir_all(&dir).map_err(broken)?;
        let mut info = node.dir;
        let mut names = HashSet::new();
        info.episodes.retain(|episode| valid_episode(episode) && names.insert(episode.dir.to_lowercase()));
        for file in info.episodes.iter_mut().flat_map(|e| e.files.iter_mut()) {
            file.url = resolve(url, &file.url);
        }
        if let Some(pack) = &mut info.pack {
            pack.url = resolve(url, &pack.url);
        }
        let text = serde_json::to_string_pretty(&info).map_err(broken)? + "\n";
        write_if_changed(&dir.join(DESCRIPTOR), &text)?;
        if let Some(cover) = node.cover {
            let ext = if cover.url.to_ascii_lowercase().ends_with(".png") { "png" } else { "jpg" };
            let dest = dir.join(format!("cover.{ext}"));
            if file_sha(&dest).is_none_or(|sha| !sha.eq_ignore_ascii_case(&cover.sha256)) {
                download(&resolve(url, &cover.url), cover.size, &cover.sha256, &dest, &|_| {})?;
            }
        }
        count += 1;
    }
    let synced = Synced { url, catalog: &catalog.catalog, synced: now };
    write_if_changed(&root.join(SYNCED), &(serde_json::to_string(&synced).map_err(broken)? + "\n"))?;
    Ok(count)
}

fn episode_stamp(episode: &Episode) -> String {
    let mut hash = Sha256::new();
    for file in &episode.files {
        hash.update(file.sha256.as_bytes());
    }
    hex(&hash.finalize())
}

/// Whether this edition of the episode is complete.
pub fn installed(album: &Path, episode: &Episode) -> bool {
    if !valid_episode(episode) {
        return false;
    }
    let dir = album.join(&episode.dir);
    if !fs::symlink_metadata(&dir).is_ok_and(|metadata| metadata.is_dir()) {
        return false;
    }
    let verified = fs::read_to_string(dir.join(INSTALLED)).is_ok_and(|stamp| stamp == episode_stamp(episode));
    episode.files.iter().all(|file| {
        let path = dir.join(&file.name);
        fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file() && metadata.len() == file.size)
            && (verified || file_sha(&path).is_some_and(|digest| digest.eq_ignore_ascii_case(&file.sha256)))
    })
}

/// Puts a complete episode folder from `from` in its place in the album.
fn settle(from: &Path, album: &Path, episode: &Episode) -> Result<()> {
    let dest = album.join(&episode.dir);
    fs::write(from.join(INSTALLED), episode_stamp(episode)).map_err(broken)?;
    let previous = album.join(format!(".{}.pocket-previous", episode.dir));
    let mut backed_up = false;
    if fs::symlink_metadata(&dest).is_ok() {
        if !fs::symlink_metadata(&dest).is_ok_and(|metadata| metadata.is_dir())
            || !fs::symlink_metadata(dest.join(INSTALLED)).is_ok_and(|metadata| metadata.is_file())
            || fs::symlink_metadata(&previous).is_ok()
        {
            return Err(broken(format!("{} already contains local files", dest.display())));
        }
        fs::rename(&dest, &previous).map_err(broken)?;
        backed_up = true;
    }
    if let Err(error) = fs::rename(from, &dest) {
        if backed_up {
            let _ = fs::rename(&previous, &dest);
        }
        return Err(broken(error));
    }
    if backed_up {
        let _ = fs::remove_dir_all(previous);
    }
    Ok(())
}

/// Downloads one episode of the album at `album`, file by file.
pub fn install_episode(album: &Path, episode: &Episode, progress: &dyn Fn(Step)) -> Result<()> {
    if !valid_episode(episode) {
        return Err(broken("invalid episode files"));
    }
    if installed(album, episode) {
        return Ok(());
    }
    let tmp = album.join(format!(".{}.part", episode.dir));
    let _ = std::fs::remove_dir_all(&tmp);
    fs::create_dir(&tmp).map_err(broken)?;
    let result = (|| {
        for file in &episode.files {
            download(&file.url, file.size, &file.sha256, &tmp.join(&file.name), progress)?;
        }
        settle(&tmp, album, episode)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(tmp);
    }
    result?;
    progress(Step::Settled);
    Ok(())
}

/// Counts what passes through, for the progress of a pack.
struct Counting<'a> {
    inner: Box<dyn Read + Send>,
    progress: &'a dyn Fn(Step),
}

impl Read for Counting<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            (self.progress)(Step::Bytes(n as u64));
        }
        Ok(n)
    }
}

/// Unpacks the album's pack as it downloads, settling each episode once all
/// its files have come and match. Returns the error that cut it short.
fn unpack(album: &Path, info: &Dir, progress: &dyn Fn(Step)) -> Result<()> {
    let pack = info.pack.as_ref().ok_or_else(|| broken("the album has no pack"))?;
    let wanted: HashMap<&str, &Episode> =
        info.episodes.iter().filter(|e| valid_episode(e) && !installed(album, e)).map(|e| (e.dir.as_str(), e)).collect();
    let staging = album.join(".pack.part");
    let _ = std::fs::remove_dir_all(&staging);
    let mut done = HashMap::<String, HashSet<String>>::new();
    fs::create_dir(&staging).map_err(broken)?;
    let result = (|| -> Result<()> {
        let reader = Counting { inner: open(&pack.url)?, progress };
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(reader));
        let network = |e: std::io::Error| Failure::Network(e.to_string());
        for entry in archive.entries().map_err(network)? {
            let mut entry = entry.map_err(network)?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry.path().map_err(broken)?.into_owned();
            let parts: Vec<String> = path.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let [dir, name] = parts.as_slice() else { continue };
            let Some(episode) = wanted.get(dir.as_str()) else { continue };
            let Some(file) = episode.files.iter().find(|f| &f.name == name) else { continue };
            let files = done.entry(dir.clone()).or_default();
            if files.contains(name) || entry.size() != file.size {
                continue;
            }
            let into = staging.join(dir);
            std::fs::create_dir_all(&into).map_err(broken)?;
            copy_checked(&mut entry, &into.join(name), file.size, &file.sha256, &|_| {})?;
            files.insert(name.clone());
            if files.len() == episode.files.len() {
                settle(&into, album, episode)?;
                progress(Step::Settled);
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// Installs every episode of the album at `album` not there yet: from its
/// pack, then one by one for any the pack did not bring.
pub fn install_album(album: &Path, info: &Dir, progress: &dyn Fn(Step)) -> Result<()> {
    let missing: Vec<&Episode> = info.episodes.iter().filter(|e| !installed(album, e)).collect();
    if missing.is_empty() {
        return Ok(());
    }
    let need = missing.iter().fold(0u64, |total, episode| total.saturating_add(episode.size())).saturating_add(SPARE);
    if let Some(free) = free_space(album) {
        if free < need {
            return Err(Failure::NoSpace(need - free));
        }
    }
    let whole = missing.len() > 1 && info.pack.is_some();
    let packed = if whole { unpack(album, info, progress) } else { Ok(()) };
    let mut first = packed.err();
    for episode in info.episodes.iter().filter(|e| !installed(album, e)) {
        if let Err(e) = install_episode(album, episode, progress) {
            first.get_or_insert(e);
        }
    }
    match first {
        Some(e) if info.episodes.iter().any(|e| !installed(album, e)) => Err(e),
        _ => Ok(()),
    }
}

/// Bytes free on the disk holding `path`.
#[cfg(unix)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(windows)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            free_avail: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut avail = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(avail)
}

#[cfg(all(not(unix), not(windows)))]
pub fn free_space(_path: &Path) -> Option<u64> {
    None
}

/// What the download thread is asked to do. Albums and episodes are named
/// by their folder's path in the library.
#[derive(Clone, Debug, PartialEq)]
pub enum Task {
    Sync { url: String, root: PathBuf },
    Album { root: PathBuf, album: String },
    Episode { root: PathBuf, album: String, dir: String },
}

impl Task {
    /// Whether this task brings the episode `dir` of `album`.
    pub fn brings(&self, album_path: &str, episode: &str) -> bool {
        match self {
            Task::Album { album, .. } => album == album_path,
            Task::Episode { album, dir, .. } => album == album_path && dir == episode,
            Task::Sync { .. } => false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    /// The task under way, with the bytes it has moved and expects.
    pub current: Option<(Task, u64, u64)>,
    pub queued: Vec<Task>,
    /// How many tasks have finished, to notice that the library changed.
    pub finished: u64,
    /// How many episodes have been put in place.
    pub settled: u64,
    /// Failures not yet shown.
    pub failures: Vec<Failure>,
}

impl Status {
    pub fn syncing(&self) -> bool {
        self.current.as_ref().is_some_and(|(t, _, _)| matches!(t, Task::Sync { .. }))
            || self.queued.iter().any(|t| matches!(t, Task::Sync { .. }))
    }

    /// Whether the episode is waiting or downloading, and how far it is when
    /// it is the one under way.
    pub fn wanted(&self, album: &str, episode: &str) -> Option<Option<f32>> {
        if let Some((task, done, total)) = &self.current {
            if task.brings(album, episode) {
                return Some((*total > 0).then(|| (*done as f32 / *total as f32).min(1.0)));
            }
        }
        self.queued.iter().any(|t| t.brings(album, episode)).then_some(None)
    }

    /// How far the album's own download is, when one is waiting or under way.
    pub fn album(&self, album_path: &str) -> Option<Option<f32>> {
        let mine = |t: &Task| matches!(t, Task::Album { album, .. } | Task::Episode { album, .. } if album == album_path);
        if let Some((task, done, total)) = &self.current {
            if mine(task) {
                return Some((*total > 0).then(|| (*done as f32 / *total as f32).min(1.0)));
            }
        }
        self.queued.iter().any(mine).then_some(None)
    }
}

impl Status {
    /// How far the download of the whole album is, when one is waiting or
    /// under way; single episodes do not count.
    pub fn whole(&self, album_path: &str) -> Option<Option<f32>> {
        let mine = |t: &Task| matches!(t, Task::Album { album, .. } if album == album_path);
        if let Some((task, done, total)) = &self.current {
            if mine(task) {
                return Some((*total > 0).then(|| (*done as f32 / *total as f32).min(1.0)));
            }
        }
        self.queued.iter().any(mine).then_some(None)
    }
}

/// The download thread and what it is doing.
pub struct Downloads {
    tx: mpsc::Sender<Task>,
    status: Arc<Mutex<Status>>,
}

impl Downloads {
    pub fn start() -> Downloads {
        let (tx, rx) = mpsc::channel::<Task>();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        std::thread::spawn(move || {
            for task in rx {
                {
                    let mut s = shared.lock().unwrap();
                    s.queued.retain(|t| t != &task);
                    s.current = Some((task.clone(), 0, expected(&task)));
                }
                let progress = |step: Step| {
                    let mut s = shared.lock().unwrap();
                    match step {
                        Step::Bytes(n) => {
                            if let Some((_, done, _)) = &mut s.current {
                                *done += n;
                            }
                        }
                        Step::Settled => s.settled += 1,
                    }
                };
                let result = run(&task, &progress);
                let mut s = shared.lock().unwrap();
                s.current = None;
                s.finished += 1;
                if let Err(e) = result {
                    s.failures.push(e);
                }
            }
        });
        Downloads { tx, status }
    }

    /// Adds a task, unless the same one is already waiting or under way.
    pub fn push(&self, task: Task) {
        let mut s = self.status.lock().unwrap();
        if s.queued.contains(&task) || s.current.as_ref().is_some_and(|(t, _, _)| t == &task) {
            return;
        }
        s.queued.push(task.clone());
        let _ = self.tx.send(task);
    }

    pub fn status(&self) -> Status {
        let mut s = self.status.lock().unwrap();
        let copy = s.clone();
        s.failures.clear();
        copy
    }
}

fn album_info(root: &Path, album: &str) -> Result<(PathBuf, Dir)> {
    let dir = managed_path(root, &inside(album).ok_or_else(|| broken("not an album"))?)?;
    let text = std::fs::read_to_string(dir.join(DESCRIPTOR)).map_err(broken)?;
    let info: Dir = serde_json::from_str(&text).map_err(broken)?;
    if info.kind != "album" || !info.episodes.iter().all(valid_episode) {
        return Err(broken("invalid album"));
    }
    Ok((dir, info))
}

/// The bytes a task will move, as far as is known before it starts.
fn expected(task: &Task) -> u64 {
    match task {
        Task::Sync { .. } => 0,
        Task::Album { root, album } => album_info(root, album)
            .map(|(dir, info)| {
                let missing = info.episodes.iter().filter(|e| !installed(&dir, e)).count();
                match &info.pack {
                    Some(p) if missing > 1 => p.size,
                    _ => info.episodes.iter().filter(|e| !installed(&dir, e)).map(Episode::size).sum(),
                }
            })
            .unwrap_or(0),
        Task::Episode { root, album, dir } => album_info(root, album)
            .ok()
            .and_then(|(_, info)| info.episodes.iter().find(|e| &e.dir == dir).map(Episode::size))
            .unwrap_or(0),
    }
}

fn run(task: &Task, progress: &dyn Fn(Step)) -> Result<()> {
    match task {
        Task::Sync { url, root } => sync(url, root, crate::now()).map(|_| ()),
        Task::Album { root, album } => {
            let (dir, info) = album_info(root, album)?;
            install_album(&dir, &info, progress)
        }
        Task::Episode { root, album, dir } => {
            let (path, info) = album_info(root, album)?;
            let episode = info.episodes.iter().find(|e| &e.dir == dir).ok_or_else(|| broken("no such episode"))?;
            if let Some(free) = free_space(&path) {
                let need = episode.size().saturating_add(SPARE);
                if free < need {
                    return Err(Failure::NoSpace(need - free));
                }
            }
            install_episode(&path, episode, progress)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Pack, RemoteFile};

    fn sha(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shelf-online-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A site holding two episodes of one album and its pack, and its catalogue.
    fn site(dir: &Path, pack_episodes: &[&str]) -> String {
        std::fs::create_dir_all(dir.join("files")).unwrap();
        let mut episodes = Vec::new();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (k, name) in ["001 One", "002 Two"].iter().enumerate() {
            let audio = format!("audio {k}").repeat(1000).into_bytes();
            let srt = format!("1\n00:00:00,000 --> 00:00:01,000\nLine {k}\n").into_bytes();
            let mut files = Vec::new();
            for (file, bytes) in [(format!("{name}.mp3"), &audio), (".subtitles.srt".to_string(), &srt)] {
                let digest = sha(bytes);
                std::fs::write(dir.join("files").join(&digest), bytes).unwrap();
                files.push(RemoteFile { name: file.clone(), url: format!("files/{digest}"), sha256: digest, size: bytes.len() as u64 });
                if pack_episodes.contains(name) {
                    let mut header = tar::Header::new_gnu();
                    header.set_size(bytes.len() as u64);
                    header.set_mode(0o644);
                    header.set_cksum();
                    tar.append_data(&mut header, format!("{name}/{file}"), bytes.as_slice()).unwrap();
                }
            }
            episodes.push(Episode { dir: name.to_string(), title: name.to_string(), files });
        }
        let packed = tar.into_inner().unwrap().finish().unwrap();
        std::fs::write(dir.join("pack.tar.gz"), &packed).unwrap();
        let pack = Pack { url: "pack.tar.gz".into(), sha256: sha(&packed), size: packed.len() as u64, installed_size: 0 };
        let cover = b"not really a jpeg";
        std::fs::write(dir.join("files/cover.jpg"), cover).unwrap();
        let catalog = serde_json::json!({
            "version": 1,
            "catalog": "c1",
            "nodes": [
                {"path": "en", "kind": "section", "order": 2, "title": {"en": "English"},
                 "cover": {"url": "files/cover.jpg", "sha256": sha(cover), "size": cover.len()}},
                {"path": "en/../escape", "kind": "section"},
                {"path": "en/book", "kind": "album", "title": {"en": "Book"}, "episodes": episodes, "pack": pack},
            ]
        });
        std::fs::write(dir.join("pocket-dir.json"), catalog.to_string()).unwrap();
        format!("file://{}", dir.join("pocket-dir.json").to_string_lossy().replace('\\', "/"))
    }

    #[test]
    fn syncs_folders_without_removing_anything() {
        let base = temp("sync");
        let url = site(&base.join("site"), &["001 One", "002 Two"]);
        let root = base.join("library");
        std::fs::create_dir_all(root.join("en/mine")).unwrap();
        std::fs::write(root.join("en/mine/song.mp3"), b"x").unwrap();
        assert!(never_synced(&root));
        assert_eq!(sync(&url, &root, 7), Ok(2));
        assert!(!never_synced(&root));
        assert!(root.join("en/cover.jpg").is_file());
        assert!(root.join("en/mine/song.mp3").is_file(), "what was there stays");
        assert!(!base.join("escape").exists() && !root.join("escape").exists());
        let info: Dir = serde_json::from_str(&std::fs::read_to_string(root.join("en/book/.pocket-dir.json")).unwrap()).unwrap();
        assert_eq!(info.episodes.len(), 2);
        assert!(info.episodes[0].files[0].url.starts_with("file://"), "URLs are made whole");
        assert!(info.pack.unwrap().url.ends_with("/pack.tar.gz"));
        assert_eq!(sync(&url, &root, 8), Ok(2), "a second sync changes nothing that matters");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn installs_from_a_pack_and_fills_in_what_it_lacks() {
        let base = temp("pack");
        // The pack holds only the first episode, as if it were cut short.
        let url = site(&base.join("site"), &["001 One"]);
        let root = base.join("library");
        sync(&url, &root, 1).unwrap();
        let album = root.join("en/book");
        let info: Dir = serde_json::from_str(&std::fs::read_to_string(album.join(".pocket-dir.json")).unwrap()).unwrap();
        let (moved, settled) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let step = |s: Step| match s {
            Step::Bytes(n) => moved.set(moved.get() + n),
            Step::Settled => settled.set(settled.get() + 1),
        };
        install_album(&album, &info, &step).unwrap();
        assert!(info.episodes.iter().all(|e| installed(&album, e)));
        assert!(moved.get() > 0);
        assert_eq!(settled.get(), 2, "one from the pack, one on its own");
        assert!(!album.join(".pack.part").exists());
        let names: Vec<String> = std::fs::read_dir(&album).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".part")), "{names:?}");
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn refuses_an_episode_that_does_not_match() {
        let base = temp("bad");
        let url = site(&base.join("site"), &[]);
        let root = base.join("library");
        sync(&url, &root, 1).unwrap();
        let album = root.join("en/book");
        let info: Dir = serde_json::from_str(&std::fs::read_to_string(album.join(".pocket-dir.json")).unwrap()).unwrap();
        let mut episode = info.episodes[0].clone();
        episode.files[0].sha256 = "0".repeat(64);
        assert!(matches!(install_episode(&album, &episode, &|_| {}), Err(Failure::Broken(_))));
        assert!(!album.join(&episode.dir).exists(), "nothing half-made is left in place");
        install_episode(&album, &info.episodes[1], &|_| {}).unwrap();
        assert!(installed(&album, &info.episodes[1]));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn keeps_existing_local_media_when_an_episode_has_the_same_name() {
        let base = temp("local-episode");
        let url = site(&base.join("site"), &[]);
        let root = base.join("library");
        sync(&url, &root, 1).unwrap();
        let (album, info) = album_info(&root, "en/book").unwrap();
        let episode = &info.episodes[0];
        let local = album.join(&episode.dir);
        fs::create_dir(&local).unwrap();
        let audio = local.join(&episode.files[0].name);
        fs::write(&audio, b"local media").unwrap();
        assert!(matches!(install_episode(&album, episode, &|_| {}), Err(Failure::Broken(_))));
        assert_eq!(fs::read(&audio).unwrap(), b"local media");
        assert!(!local.join(INSTALLED).exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn resolves_urls_against_the_catalogue() {
        assert_eq!(resolve("https://x.dev/lib/pocket-dir.json", "files/a.mp3"), "https://x.dev/lib/files/a.mp3");
        assert_eq!(resolve("https://x.dev/pocket-dir.json", "https://cdn/x"), "https://cdn/x");
        assert_eq!(inside("zh/haivivi"), Some(PathBuf::from("zh/haivivi")));
        for bad in ["", "/etc", "a/../b", "a/.hidden", "./a"] {
            assert_eq!(inside(bad), None, "{bad}");
        }
    }
}
