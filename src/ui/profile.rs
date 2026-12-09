//! Lightweight per-frame render profiling, active only when
//! `SHELF_PROFILE_FRAMES=N` is set. Counts draw calls, vertices (across
//! mid-frame scissor/FBO/shader flushes), FBO paints, and cached textures so
//! optimizations can be measured against Mali-G31's ~3,500-vertex budget.

use raylib_sys as ffi;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct State {
    batch: *const ffi::rlRenderBatch,
    draws: usize,
    verts: usize,
    fbo_paints: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn enable(batch: *const ffi::rlRenderBatch) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.batch = batch;
        s.draws = 0;
        s.verts = 0;
        s.fbo_paints = 0;
    });
    ENABLED.store(true, Ordering::Relaxed);
}

pub fn disable() {
    ENABLED.store(false, Ordering::Relaxed);
    STATE.with(|s| {
        s.borrow_mut().batch = std::ptr::null();
    });
}

#[inline]
pub fn active() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn begin_frame() {
    if !active() {
        return;
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.draws = 0;
        s.verts = 0;
        s.fbo_paints = 0;
    });
}

/// Call right before a raylib call that unconditionally flushes the active
/// render batch (`BeginScissorMode`, `EndScissorMode`, `BeginTextureMode`,
/// `EndTextureMode`, `BeginShaderMode`, `EndShaderMode`, `EndDrawing`,
/// `rlDrawRenderBatchActive`).
#[inline]
pub fn note_flush() {
    if !active() {
        return;
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.batch.is_null() {
            return;
        }
        unsafe {
            let b = &*s.batch;
            let count = b.drawCounter.max(0) as usize;
            if count > 0 && !b.draws.is_null() {
                let draws = std::slice::from_raw_parts(b.draws, count);
                for d in draws {
                    if d.vertexCount > 0 {
                        s.draws += 1;
                        s.verts += d.vertexCount as usize;
                    }
                }
            }
        }
    });
}

#[inline]
pub fn note_fbo_paint() {
    if !active() {
        return;
    }
    STATE.with(|s| {
        s.borrow_mut().fbo_paints += 1;
    });
}

pub fn take_frame() -> (usize, usize, usize) {
    STATE.with(|s| {
        let s = s.borrow();
        (s.draws, s.verts, s.fbo_paints)
    })
}
