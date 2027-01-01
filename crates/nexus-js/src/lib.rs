//! Nexus JS: JavaScript through Boa with a narrow bridge to the DOM arena.
//!
//! A JS element is a plain object holding the arena index of its node; every access goes through the
//! [`Document`] that is lent to the engine while a script runs (and only then).

mod bridge;
#[cfg(feature = "v8")]
mod cors;
mod dom2;
mod events;
mod frame_host;
mod js;
mod media_host;
mod modules;
mod net;
mod pause;
mod storage;
mod vmhost;

pub use events::timer_profile;
pub use pause::look_while_scripts_run;

/// Whether the user prefers dark pages. That is a wish of the person at the computer: the same for every page.
static PREFERS_DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tells scripts (`matchMedia('(prefers-color-scheme: dark)')`) whether the user prefers dark pages.
pub fn set_prefers_dark(dark: bool) {
    PREFERS_DARK.store(dark, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn prefers_dark() -> bool {
    PREFERS_DARK.load(std::sync::atomic::Ordering::Relaxed)
}

pub use nexus_vm::{CodeCacheStats, code_cache_stats, jit_totals, lazy_stats, set_code_cache_dir};
pub use modules::{fetches_modules, static_imports, set_form_encoder, set_http_fetch, set_module_fetch, FormData, HttpFetch};
pub use bridge::{set_cookie_hooks, set_storage_dir, Scripting};
pub use modules::{import_specifiers, ImportMap, ModuleSet};
pub use frame_host::{About, fire, set_frame_host, switches, with_lent, with_page, FrameHost};
pub use js::{Js, MouseKind};
pub use media_host::{set_media_host, MediaHost};
pub use vmhost::{install_layouter, same_places, install_styler, Answer, Ask, CanvasAnswer, CanvasAsk, Pseudo, StyleAsk, StylerGuard, LayoutOut, LayouterGuard, VmScripting};
pub use net::{NetReply, NetRequest};

/// `wake` is called, on any thread, when the engine left work for [`VmScripting::run_engine_tasks`].
#[allow(unused_variables)]
pub fn wake_for_engine_tasks(wake: impl Fn() + Send + Sync + 'static) {
    #[cfg(feature = "v8")]
    nexus_v8::set_waker(wake);
}

/// Asks a script that runs for too long, from another thread, to print where it is (V8 only; diagnostics).
pub fn report_stuck_script() {
    #[cfg(feature = "v8")]
    vmhost::v8host::report_stuck_script();
}
