//! Cheap host-time counters for a few hardware renderer paths, read and reset by
//! a frontend that wants them. Each records a couple of clock reads per call, so
//! they stay on: the paths run a handful of times a frame.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const NAMES: [&str; 16] = ["vk submit", "retire batches", "shader pipelines", "waits for submits", "submits already done", "waits for GPU room", "transfers", "CPU transfer sync", "CPU transfer convert", "compiles on the draw", "draws", "draws on the generic shader", "draws on the interpreter", "program translations", "pipeline parts", "links on the draw"];
pub const SUBMIT: usize = 0;
pub const RETIRE: usize = 1;
pub const PIPELINES: usize = 2;
/// the emulation thread waiting for the submission thread
pub const WAITS: usize = 3;
/// submissions whose fence had signaled by the time vkQueueSubmit returned:
/// the driver waited for the GPU inside it
pub const ALREADY_DONE: usize = 4;
/// the renderer waiting for the GPU to finish a batch before it can record another
pub const ROOM: usize = 5;
/// display transfers on the GPU, from looking their surfaces up to submitting
pub const TRANSFERS: usize = 6;
/// display transfers the GPU turned down: writing back what it drew over their
/// input and output, then converting the pixels on the CPU
pub const CPU_SYNC: usize = 7;
pub const CPU_CONVERT: usize = 8;
/// pipelines compiled on the emulation thread, where a draw waits for them
pub const DRAW_COMPILES: usize = 9;
pub const DRAWS: usize = 10;
/// draws standing in on the generic fragment shader till their own pipeline is made
pub const GENERIC_DRAWS: usize = 11;
/// draws standing in on the interpreted vertex shader till their translated one is made
pub const INTERPRETED_DRAWS: usize = 12;
/// vertex programs translated for the GPU on the compiler threads
pub const TRANSLATIONS: usize = 13;
/// parts of pipelines (pipeline libraries) made on the compiler threads
pub const PARTS: usize = 14;
/// pipelines a draw links from parts that were made already
pub const LINKS: usize = 15;

static NANOS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
static CALLS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

pub(crate) fn record(slot: usize, start: std::time::Instant) {
    NANOS[slot].fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
    CALLS[slot].fetch_add(1, Relaxed);
}

/// counts one more event in a slot, with no time
pub(crate) fn count(slot: usize) {
    CALLS[slot].fetch_add(1, Relaxed);
}

/// (milliseconds, calls) per slot since the last call
pub fn take() -> [(f64, u64); 16] {
    std::array::from_fn(|slot| (NANOS[slot].swap(0, Relaxed) as f64 / 1e6, CALLS[slot].swap(0, Relaxed)))
}
