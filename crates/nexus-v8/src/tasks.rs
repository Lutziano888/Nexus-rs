//! What V8 wants done on the thread of an isolate when no script runs: collect garbage before the young space is full,
//! answer `WebAssembly.instantiate`, run the callbacks of a `FinalizationRegistry`. V8 hands such tasks over from any of
//! its threads; they wait here until the isolate's thread has a moment ([`run_tasks`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use v8::{PlatformImpl, Task};

struct Waiting {
    due: Instant,
    task: Task,
}

/// By the address of the isolate.
static QUEUES: Mutex<Option<HashMap<usize, Vec<Waiting>>>> = Mutex::new(None);

static WAKER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

thread_local! {
    /// The isolate of this thread.
    static OWN: Cell<usize> = const { Cell::new(0) };
}

fn queues() -> MutexGuard<'static, Option<HashMap<usize, Vec<Waiting>>>> {
    QUEUES.lock().unwrap_or_else(|e| e.into_inner())
}

/// `wake` is called when another thread left a task for an isolate whose thread may be asleep.
pub fn set_waker(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(wake));
}

/// This thread runs the tasks of `isolate` from now on.
pub fn own_isolate(isolate: &v8::Isolate) {
    // SAFETY: the type is a transparent wrapper of the pointer, and only the address is taken.
    OWN.set(unsafe { std::mem::transmute::<v8::UnsafeRawIsolatePtr, usize>(isolate.as_raw_isolate_ptr()) });
}

/// When the next task of this thread's isolate is due.
pub fn next_task() -> Option<Instant> {
    queues().as_ref()?.get(&OWN.get())?.iter().map(|w| w.due).min()
}

/// Runs the tasks of this thread's isolate that are due, oldest first; what they leave behind waits for the next call.
/// No script may be running. True when there was one.
pub fn run_tasks() -> bool {
    let now = Instant::now();
    let mut due: Vec<Waiting> = match queues().as_mut().and_then(|q| q.get_mut(&OWN.get())) {
        Some(all) => all.extract_if(.., |w| w.due <= now).collect(),
        None => return false,
    };
    due.sort_by_key(|w| w.due);
    let any = !due.is_empty();
    for waiting in due {
        waiting.task.run();
    }
    any
}

/// The platform of V8: its own threads for work in the background, [`QUEUES`] for the rest.
pub(crate) struct Tasks;

fn post(isolate: *mut c_void, task: Task, delay: f64) {
    let own = isolate.addr() == OWN.get();
    let due = Instant::now() + Duration::try_from_secs_f64(delay).unwrap_or_default();
    queues().get_or_insert_default().entry(isolate.addr()).or_default().push(Waiting { due, task });
    // The thread of the isolate looks before it sleeps.
    if !own
        && let Some(wake) = WAKER.get()
    {
        wake();
    }
}

impl PlatformImpl for Tasks {
    fn post_task(&self, isolate: *mut c_void, task: Task) {
        post(isolate, task, 0.0);
    }

    fn post_non_nestable_task(&self, isolate: *mut c_void, task: Task) {
        post(isolate, task, 0.0);
    }

    fn post_delayed_task(&self, isolate: *mut c_void, task: Task, delay: f64) {
        post(isolate, task, delay);
    }

    fn post_non_nestable_delayed_task(&self, isolate: *mut c_void, task: Task, delay: f64) {
        post(isolate, task, delay);
    }
}
