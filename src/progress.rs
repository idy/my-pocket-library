//! Reading progress, per profile. `progress.jsonl` is append-only: every
//! open, position update and finish is one line, so a power cut loses at most
//! the line being written, and a torn line is skipped when read. On start the
//! events are folded into one record per item and written to `state.json`.
//! When the log grows large it is rewritten as one `snap` line per record,
//! so no record is ever dropped, even for books whose files are gone.

use crate::library::Kind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const LOG: &str = "progress.jsonl";
pub const STATE: &str = "state.json";
/// The log is compacted at start once it is larger than this.
pub const COMPACT_BYTES: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Reading pages, with or without their audio.
    Read,
    /// Listening with the screen locked.
    Listen,
    /// Watching a video.
    Watch,
}

/// Where an item was left.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// The page, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The content ID of the track or video playing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    /// Seconds into that track or video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sec: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub t: i64,
    /// `open`, `pos`, `done` or `snap`.
    pub ev: String,
    /// The item's ID.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<Position>,
    /// The total: pages for a book, seconds for a track or video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    /// How far through the whole item, 0–1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pct: Option<f64>,
    /// Seconds spent since the last event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
}

/// Everything known about one item's reading.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    pub first: i64,
    pub last: i64,
    #[serde(default)]
    pub pos: Position,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    #[serde(default)]
    pub pct: f64,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub finish_count: u32,
    /// Seconds spent in all, and per mode.
    #[serde(default)]
    pub seconds: f64,
    #[serde(default)]
    pub modes: BTreeMap<Mode, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_mode: Option<Mode>,
}

impl Record {
    fn apply(&mut self, e: &Event) {
        if self.first == 0 || (e.t > 0 && e.t < self.first) {
            self.first = e.t;
        }
        self.last = self.last.max(e.t);
        if let Some(title) = &e.title {
            self.title = title.clone();
        }
        if let Some(path) = &e.path {
            self.path = path.clone();
        }
        if e.kind.is_some() {
            self.kind = e.kind;
        }
        if let Some(mode) = e.mode {
            self.last_mode = Some(mode);
        }
        if let Some(pos) = &e.pos {
            self.pos = pos.clone();
        }
        if e.total.is_some() {
            self.total = e.total;
        }
        if let Some(pct) = e.pct {
            self.pct = pct.clamp(0.0, 1.0);
        }
        if let Some(add) = e.add.filter(|a| a.is_finite() && *a > 0.0) {
            self.seconds += add;
            *self.modes.entry(e.mode.or(self.last_mode).unwrap_or(Mode::Read)).or_default() += add;
        }
        match e.ev.as_str() {
            "done" => {
                self.finished = true;
                self.finish_count += 1;
                self.pct = 1.0;
            }
            "open" if self.finished && self.pct >= 1.0 => self.pct = 0.0,
            _ => {}
        }
    }
}

pub struct Progress {
    dir: PathBuf,
    pub records: BTreeMap<String, Record>,
    log: Option<std::fs::File>,
}

/// The events in a log, skipping lines that do not parse.
pub fn read_log(text: &str) -> Vec<Event> {
    text.lines().filter_map(|l| serde_json::from_str::<Event>(l.trim()).ok()).collect()
}

pub fn fold(events: &[Event]) -> BTreeMap<String, Record> {
    let mut records: BTreeMap<String, Record> = BTreeMap::new();
    for e in events {
        if e.ev == "snap" {
            if let Some(r) = &e.record {
                records.insert(e.id.clone(), r.clone());
            }
            continue;
        }
        let r = records.entry(e.id.clone()).or_insert_with(|| Record { id: e.id.clone(), ..Record::default() });
        r.apply(e);
    }
    records
}

impl Progress {
    /// Reads the profile's log, compacting it when it is large, and writes
    /// `state.json`.
    pub fn open(dir: &Path) -> std::io::Result<Progress> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(LOG);
        let mut bytes = Vec::new();
        if let Ok(mut f) = std::fs::File::open(&path) {
            f.read_to_end(&mut bytes)?;
        }
        let records = fold(&read_log(&String::from_utf8_lossy(&bytes)));
        let mut progress = Progress { dir: dir.to_path_buf(), records, log: None };
        if bytes.len() as u64 > COMPACT_BYTES {
            progress.compact()?;
        }
        progress.write_state()?;
        Ok(progress)
    }

    /// Rewrites the log as one `snap` line per record.
    pub fn compact(&mut self) -> std::io::Result<()> {
        self.log = None;
        let tmp = self.dir.join(format!("{LOG}.new"));
        {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            for r in self.records.values() {
                let e = Event {
                    t: r.last,
                    ev: "snap".into(),
                    id: r.id.clone(),
                    record: Some(r.clone()),
                    ..Event::default()
                };
                writeln!(out, "{}", serde_json::to_string(&e)?)?;
            }
            out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        }
        crate::replace_file(&tmp, &self.dir.join(LOG))
    }

    pub fn write_state(&self) -> std::io::Result<()> {
        let tmp = self.dir.join(format!("{STATE}.new"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.records)?)?;
        crate::replace_file(&tmp, &self.dir.join(STATE))
    }

    fn log(&mut self) -> std::io::Result<&mut std::fs::File> {
        if self.log.is_none() {
            let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(self.dir.join(LOG))?;
            let len = f.metadata()?.len();
            if len > 0 {
                let mut last = [0u8];
                f.seek(SeekFrom::Start(len - 1))?;
                f.read_exact(&mut last)?;
                if last[0] != b'\n' {
                    f.write_all(b"\n")?;
                }
            }
            self.log = Some(f);
        }
        Ok(self.log.as_mut().unwrap())
    }

    /// Records an event and appends it to the log.
    pub fn record(&mut self, e: Event) -> std::io::Result<()> {
        let r = self.records.entry(e.id.clone()).or_insert_with(|| Record { id: e.id.clone(), ..Record::default() });
        r.apply(&e);
        let line = serde_json::to_string(&e)? + "\n";
        let log = self.log()?;
        log.write_all(line.as_bytes())?;
        log.sync_data()
    }

    pub fn get(&self, id: &str) -> Option<&Record> {
        self.records.get(id)
    }

    /// Records by most recent first.
    pub fn recent(&self) -> Vec<&Record> {
        let mut list: Vec<&Record> = self.records.values().collect();
        list.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.id.cmp(&b.id)));
        list
    }

    /// Seconds spent since `since`, from the log.
    pub fn seconds_since(&self, since: i64) -> f64 {
        let Ok(text) = std::fs::read_to_string(self.dir.join(LOG)) else { return 0.0 };
        read_log(&text)
            .iter()
            .filter(|e| e.t >= since)
            .filter_map(|e| e.add)
            .filter(|a| a.is_finite() && *a > 0.0)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shelf-progress-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn ev(t: i64, ev: &str, id: &str) -> Event {
        Event { t, ev: ev.into(), id: id.into(), ..Event::default() }
    }

    #[test]
    fn folds_events_into_records() {
        let dir = tmp("fold");
        let mut p = Progress::open(&dir).unwrap();
        p.record(Event {
            title: Some("Big and Small".into()),
            path: Some("RAZ/A/Big".into()),
            kind: Some(Kind::Book),
            mode: Some(Mode::Read),
            ..ev(100, "open", "book")
        })
        .unwrap();
        p.record(Event {
            pos: Some(Position { page: Some(3), track: Some("t3".into()), sec: Some(4.5) }),
            total: Some(10.0),
            pct: Some(0.3),
            add: Some(10.0),
            ..ev(110, "pos", "book")
        })
        .unwrap();
        p.record(Event { mode: Some(Mode::Listen), add: Some(20.0), ..ev(130, "pos", "book") }).unwrap();
        p.record(Event { add: Some(5.0), ..ev(135, "done", "book") }).unwrap();
        drop(p);

        let p = Progress::open(&dir).unwrap();
        let r = p.get("book").unwrap();
        assert_eq!((r.first, r.last), (100, 135));
        assert_eq!(r.title, "Big and Small");
        assert_eq!(r.pos.page, Some(3));
        assert_eq!(r.total, Some(10.0));
        assert_eq!((r.finished, r.finish_count, r.pct), (true, 1, 1.0));
        assert_eq!(r.seconds, 35.0);
        assert_eq!(r.modes[&Mode::Read], 10.0);
        assert_eq!(r.modes[&Mode::Listen], 25.0, "time counts toward the mode in use");
        let state: BTreeMap<String, Record> = serde_json::from_slice(&std::fs::read(dir.join(STATE)).unwrap()).unwrap();
        assert_eq!(state, p.records);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn skips_a_torn_line_and_keeps_appending() {
        let dir = tmp("torn");
        std::fs::create_dir_all(&dir).unwrap();
        let good = serde_json::to_string(&Event { pct: Some(0.5), ..ev(1, "pos", "a") }).unwrap();
        std::fs::write(dir.join(LOG), format!("{good}\n{{\"t\":2,\"ev\":\"po")).unwrap();
        let mut p = Progress::open(&dir).unwrap();
        assert_eq!(p.get("a").unwrap().pct, 0.5);
        p.record(Event { pct: Some(0.75), ..ev(3, "pos", "a") }).unwrap();
        drop(p);
        let text = std::fs::read_to_string(dir.join(LOG)).unwrap();
        assert_eq!(text.lines().count(), 3, "the new line starts after the torn one");
        assert_eq!(Progress::open(&dir).unwrap().get("a").unwrap().pct, 0.75);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn compaction_keeps_every_record() {
        let dir = tmp("compact");
        std::fs::create_dir_all(&dir).unwrap();
        let mut events: Vec<Event> = (0..10_000)
            .map(|i| Event {
                add: Some(1.0),
                pct: Some((i % 100) as f64 / 100.0),
                ..ev(i, "pos", &format!("item{}", i % 7))
            })
            .collect();
        events.push(ev(20_000, "done", "item3"));
        let log: String = events.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect();
        std::fs::write(dir.join(LOG), log).unwrap();
        let before = fold(&events);
        assert!(std::fs::metadata(dir.join(LOG)).unwrap().len() > COMPACT_BYTES);
        let mut p = Progress::open(&dir).unwrap();
        assert_eq!(p.records, before);
        assert_eq!(p.get("item3").unwrap().seconds, 1429.0);
        assert_eq!(std::fs::read_to_string(dir.join(LOG)).unwrap().lines().count(), 7);
        p.record(Event { add: Some(2.0), ..ev(30_000, "open", "item3") }).unwrap();
        drop(p);
        let p = Progress::open(&dir).unwrap();
        let r = p.get("item3").unwrap();
        assert_eq!((r.finish_count, r.last, r.pct), (1, 30_000, 0.0), "opening a finished item starts it over");
        assert_eq!(p.recent()[0].id, "item3");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
