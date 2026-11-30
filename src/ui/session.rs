//! The reading session of the open item: an `open` event when it starts, a
//! `pos` event every ten seconds while it is in use and when it ends, and a
//! `done` event the first time it is finished. Time counts while something
//! plays or a button was pressed in the last minute.

use super::app::Ctx;
use shelf::index::Entry;
use shelf::progress::{Event, Mode, Position};

const WRITE_EVERY: f64 = 10.0;
const IDLE: f64 = 60.0;

pub struct Session {
    pub id: String,
    pub mode: Mode,
    accrued: f64,
    since_write: f64,
    since_input: f64,
    finished: bool,
    pub pos: Position,
    pub total: Option<f64>,
    pub pct: f64,
}

impl Session {
    pub fn open(ctx: &mut Ctx, entry: &Entry, mode: Mode) -> Session {
        let restart = ctx.progress.get(&entry.id).is_some_and(|r| r.finished && r.pct >= 0.999);
        ctx.record(Event {
            t: shelf::now(),
            ev: "open".into(),
            id: entry.id.clone(),
            title: Some(entry.title.clone()),
            path: Some(entry.path.clone()),
            kind: Some(entry.kind),
            mode: Some(mode),
            ..Event::default()
        });
        let previous = ctx.progress.get(&entry.id);
        Session {
            id: entry.id.clone(),
            mode,
            accrued: 0.0,
            since_write: 0.0,
            since_input: 0.0,
            finished: false,
            pos: if restart { Position::default() } else { previous.map(|r| r.pos.clone()).unwrap_or_default() },
            total: previous.and_then(|r| r.total),
            pct: if restart { 0.0 } else { previous.map(|r| r.pct).unwrap_or(0.0) },
        }
    }

    /// Counts this frame and writes the position when it is time.
    pub fn tick(&mut self, ctx: &mut Ctx, playing: bool) {
        let dt = ctx.dt as f64;
        self.since_input = if ctx.input.any() { 0.0 } else { self.since_input + dt };
        if playing || self.since_input < IDLE {
            self.accrued += dt;
        }
        self.since_write += dt;
        if self.since_write >= WRITE_EVERY {
            self.write(ctx);
        }
    }

    fn event(&mut self, ev: &str) -> Event {
        let add = std::mem::take(&mut self.accrued);
        self.since_write = 0.0;
        Event {
            t: shelf::now(),
            ev: ev.into(),
            id: self.id.clone(),
            mode: Some(self.mode),
            pos: Some(self.pos.clone()),
            total: self.total,
            pct: Some(self.pct.clamp(0.0, 1.0)),
            add: (add > 0.0).then_some((add * 10.0).round() / 10.0),
            ..Event::default()
        }
    }

    pub fn write(&mut self, ctx: &mut Ctx) {
        let e = self.event("pos");
        ctx.record(e);
    }

    /// Marks the item finished, once a session.
    pub fn finish(&mut self, ctx: &mut Ctx) {
        if !self.finished {
            self.finished = true;
            self.pct = 1.0;
            let e = self.event("done");
            ctx.record(e);
        }
    }

    pub fn close(&mut self, ctx: &mut Ctx) {
        self.write(ctx);
    }
}
