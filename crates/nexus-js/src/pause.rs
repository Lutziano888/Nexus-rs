//! Looks at something on the thread of the scripts though they run: a script of a page can take half a second, and
//! whoever turns the wheel meanwhile should not wait for its end.

use std::cell::RefCell;
use std::rc::Rc;

thread_local! {
    static LOOK: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Has `look` run on this thread, between two steps of the script that runs, whenever the returned function is called
/// from any thread. It must not run scripts itself. It runs once for any number of calls before it does; while no script
/// runs it waits for the next one. `None` if the scripts of this thread cannot be interrupted, or there were none yet.
/// A later call replaces `look` for the functions returned before, too.
pub fn look_while_scripts_run(look: impl Fn() + 'static) -> Option<impl Fn() + Send + Sync + 'static> {
    LOOK.with(|l| *l.borrow_mut() = Some(Rc::new(look)));
    #[cfg(feature = "v8")]
    {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let isolate = crate::vmhost::v8host::isolate_handle()?;
        let asked = Arc::new(AtomicBool::new(false));
        Some(move || {
            if !asked.swap(true, Ordering::SeqCst) {
                isolate.request_interrupt(paused, Arc::into_raw(asked.clone()).cast_mut().cast());
            }
        })
    }
    #[cfg(not(feature = "v8"))]
    None::<fn()>
}

#[cfg(feature = "v8")]
unsafe extern "C" fn paused(_: nexus_v8::v8::UnsafeRawIsolatePtr, asked: *mut std::ffi::c_void) {
    use std::sync::atomic::{AtomicBool, Ordering};
    // SAFETY: comes from `Arc::into_raw` in the one place that asks for this, once for each call.
    let asked = unsafe { std::sync::Arc::from_raw(asked.cast::<AtomicBool>()) };
    asked.store(false, Ordering::SeqCst);
    let look = LOOK.with(|l| l.try_borrow().ok().and_then(|l| l.clone()));
    if let Some(look) = look {
        // Must not unwind into V8.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| look()));
    }
}
