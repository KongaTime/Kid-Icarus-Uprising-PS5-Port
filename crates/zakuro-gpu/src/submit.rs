//! An optional thread for queue submissions and presents.
//!
//! On a driver whose `vkQueueSubmit` takes as long as the GPU work it hands over
//! (the PS5's), submitting from the emulation thread adds the GPU's time to the
//! guest's. With the thread enabled, the renderer and presenter hand it their
//! submissions as jobs, run in the order given, and carry on. Each job gets a
//! ticket; anything that waits on a fence a job signals waits for that job's
//! ticket first, so the fence has been submitted. Without `enable`, jobs run at
//! once on the caller's thread and tickets are 0, as before.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

type Job = Box<dyn FnOnce() + Send>;

struct State {
    jobs: VecDeque<Job>,
    /// tickets handed out, and the last one whose job has finished
    issued: u64,
    finished: u64,
}

struct Shared {
    state: Mutex<State>,
    /// a job came in
    wake: Condvar,
    /// a job finished
    done: Condvar,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static SHARED: OnceLock<&'static Shared> = OnceLock::new();

/// Makes later submissions and presents go through the thread.
pub fn enable() {
    ENABLED.store(true, Ordering::Release);
}

/// Do submissions go through the thread?
pub(crate) fn threaded() -> bool {
    ENABLED.load(Ordering::Acquire)
}

fn shared() -> &'static Shared {
    SHARED.get_or_init(|| {
        let shared: &'static Shared = Box::leak(Box::new(Shared {
            state: Mutex::new(State { jobs: VecDeque::new(), issued: 0, finished: 0 }),
            wake: Condvar::new(),
            done: Condvar::new(),
        }));
        std::thread::Builder::new()
            .name("gpu submit".into())
            .spawn(move || work(shared))
            .expect("start the GPU submission thread");
        shared
    })
}

fn work(shared: &'static Shared) {
    let mut state = shared.state.lock().unwrap();
    loop {
        let Some(job) = state.jobs.pop_front() else {
            state = shared.wake.wait(state).unwrap();
            continue;
        };
        drop(state);
        job();
        state = shared.state.lock().unwrap();
        state.finished += 1;
        shared.done.notify_all();
    }
}

/// Runs a job that submits or presents, in order after the ones before it, and
/// returns its ticket for `wait`. Without the thread it runs now and returns 0.
pub(crate) fn run(job: impl FnOnce() + Send + 'static) -> u64 {
    if !ENABLED.load(Ordering::Acquire) {
        job();
        return 0;
    }
    let shared = shared();
    let mut state = shared.state.lock().unwrap();
    state.jobs.push_back(Box::new(job));
    state.issued += 1;
    let ticket = state.issued;
    shared.wake.notify_one();
    ticket
}

/// Waits until the job with this ticket, and every one before it, has run.
pub(crate) fn wait(ticket: u64) {
    if ticket == 0 {
        return;
    }
    let Some(shared) = SHARED.get() else { return };
    let mut state = shared.state.lock().unwrap();
    if state.finished >= ticket {
        return;
    }
    let start = std::time::Instant::now();
    while state.finished < ticket {
        state = shared.done.wait(state).unwrap();
    }
    crate::probe::record(crate::probe::WAITS, start);
}

/// Has the job with this ticket run? Never waits.
pub(crate) fn has_run(ticket: u64) -> bool {
    if ticket == 0 {
        return true;
    }
    let Some(shared) = SHARED.get() else { return true };
    shared.state.lock().unwrap().finished >= ticket
}

/// Waits for every job handed over so far, before waiting for the device to idle.
pub(crate) fn drain() {
    let Some(shared) = SHARED.get() else { return };
    let issued = shared.state.lock().unwrap().issued;
    wait(issued);
}
