//! One script realm for the window app: Boa or the Nexus VM behind the same calls.

use std::time::{Duration, Instant};

use nexus_dom::{Document, NodeId};

use crate::{NetReply, NetRequest, Scripting, VmScripting};

pub enum Js {
    Boa(Box<Scripting>),
    Vm(Box<VmScripting>),
}

impl From<Scripting> for Js {
    fn from(s: Scripting) -> Js {
        Js::Boa(Box::new(s))
    }
}

impl From<VmScripting> for Js {
    fn from(s: VmScripting) -> Js {
        Js::Vm(Box::new(s))
    }
}

/// Whether a property of an event given as a number is true or false for scripts (`ctrlKey`, `repeat`).
pub(crate) fn is_flag(name: &str) -> bool {
    matches!(name, "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "repeat")
}

impl Js {
    pub fn run(&mut self, doc: &mut Document, source: &str) -> Result<(), String> {
        match self {
            Js::Boa(j) => j.run(doc, source),
            Js::Vm(j) => j.run(doc, source),
        }
    }

    /// Runs `body` with a layouter at the scripts' disposal (Nexus VM): a measurement after a change lays the page
    /// out again. The other engine ignores it.
    pub fn with_layouter<R>(&mut self, layouter: &mut (dyn FnMut(&mut Document) -> crate::LayoutOut + '_), body: impl FnOnce(&mut Js) -> R) -> R {
        let _guard = matches!(self, Js::Vm(_)).then(|| crate::install_layouter(layouter));
        body(self)
    }

    pub fn take_console(&mut self) -> Vec<String> {
        match self {
            Js::Boa(j) => j.take_console(),
            Js::Vm(j) => j.take_console(),
        }
    }

    /// The address a script asked to navigate to (`location.reload()`, `location.href = …`), if any.
    pub fn take_navigation(&mut self) -> Option<String> {
        match self {
            Js::Boa(_) => None,
            Js::Vm(j) => j.take_navigation(),
        }
    }

    /// The address a script asked to navigate to before [`Js::finish_loading`], if any: a page that only passes on to
    /// another one does so while it loads.
    pub fn take_early_navigation(&mut self) -> Option<String> {
        match self {
            Js::Boa(_) => None,
            Js::Vm(j) => j.take_early_navigation(),
        }
    }

    /// The address the page gave itself without leaving it (`history.pushState`), if any.
    pub fn take_address(&mut self) -> Option<String> {
        match self {
            Js::Boa(_) => None,
            Js::Vm(j) => j.take_address(),
        }
    }

    /// See [`crate::VmScripting::fragment`].
    pub fn fragment(&mut self, doc: &mut Document, href: &str) {
        if let Js::Vm(j) = self {
            j.fragment(doc, href);
        }
    }

    /// Where the page scrolled itself to (`scrollTo`, `scrollIntoView`), if anywhere.
    pub fn take_scroll(&mut self) -> Option<f32> {
        match self {
            Js::Boa(_) => None,
            Js::Vm(j) => j.take_scroll(),
        }
    }

    /// The form a script sent (`form.submit()`, a `click()` on its button), if any.
    pub fn take_form(&mut self) -> Option<crate::modules::FormData> {
        match self {
            Js::Boa(_) => None,
            Js::Vm(j) => j.take_form(),
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        match self {
            Js::Boa(j) => j.take_dirty(),
            Js::Vm(j) => j.take_dirty(),
        }
    }

    /// See [`crate::VmScripting::measured_layout_is_current`]; never for the other engine, which does not measure.
    pub fn measured_layout_is_current(&self) -> bool {
        matches!(self, Js::Vm(j) if j.measured_layout_is_current())
    }

    pub fn set_layout(&mut self, rects: Vec<(usize, [f32; 4])>, viewport: (f32, f32)) {
        match self {
            Js::Boa(j) => j.set_layout(rects, viewport),
            Js::Vm(j) => j.set_layout(rects, viewport),
        }
    }

    pub fn set_scroll(&mut self, y: f32) {
        match self {
            Js::Boa(j) => j.set_scroll(y),
            Js::Vm(j) => j.set_scroll(y),
        }
    }

    pub fn wants_styles(&self) -> bool {
        match self {
            Js::Boa(j) => j.wants_styles(),
            Js::Vm(j) => j.wants_styles(),
        }
    }

    pub fn has_styles(&self) -> bool {
        match self {
            Js::Boa(j) => j.has_styles(),
            Js::Vm(j) => j.has_styles(),
        }
    }

    pub fn set_styles(&mut self, styles: Vec<(usize, std::sync::Arc<Vec<(&'static str, String)>>)>) {
        match self {
            Js::Boa(j) => j.set_styles(styles),
            Js::Vm(j) => j.set_styles(styles),
        }
    }

    pub fn dispatch(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)]) -> bool {
        self.dispatch_ex(doc, target, ty, bubbles, class, props, &[])
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_ex(&mut self, doc: &mut Document, target: Option<NodeId>, ty: &str, bubbles: bool, class: &str, props: &[(&str, f64)], texts: &[(&str, &str)]) -> bool {
        match self {
            Js::Boa(j) => j.dispatch_ex(doc, target, ty, bubbles, class, props, texts),
            Js::Vm(j) => j.dispatch_ex(doc, target, ty, bubbles, class, props, texts),
        }
    }

    pub fn focus_change(&mut self, doc: &mut Document, old: Option<NodeId>, new: Option<NodeId>) {
        match self {
            Js::Boa(j) => j.focus_change(doc, old, new),
            Js::Vm(_) => {
                for (node, ty, bubbles) in [(old, "blur", false), (old, "focusout", true), (new, "focusin", true), (new, "focus", false)] {
                    if let Some(n) = node {
                        self.dispatch(doc, Some(n), ty, bubbles, "FocusEvent", &[]);
                    }
                }
            }
        }
    }

    pub fn has_listener(&mut self, node: usize, ty: &str) -> bool {
        match self {
            Js::Boa(j) => j.has_listener(node, ty),
            Js::Vm(j) => j.has_listener(node, ty),
        }
    }

    /// Diagnostics: the listeners on `node` and its ancestors (the VM only).
    pub fn listener_report(&mut self, doc: &mut Document, node: usize) -> String {
        match self {
            Js::Boa(_) => String::new(),
            Js::Vm(j) => j.listener_report(doc, node),
        }
    }

    pub fn set_selection(&mut self, node: Option<NodeId>, anchor: usize, head: usize) {
        if let Js::Boa(j) = self {
            j.set_selection(node, anchor, head);
        }
    }

    pub fn take_selection(&mut self) -> Option<(NodeId, usize, usize)> {
        match self {
            Js::Boa(j) => j.take_selection(),
            Js::Vm(_) => None,
        }
    }

    pub fn take_requests(&mut self) -> Vec<NetRequest> {
        match self {
            Js::Boa(j) => j.take_requests(),
            Js::Vm(_) => Vec::new(),
        }
    }

    pub fn net_done(&mut self, doc: &mut Document, id: u32, reply: Result<NetReply, ()>) {
        if let Js::Boa(j) = self {
            j.net_done(doc, id, reply);
        }
    }

    pub fn run_due_timers_within(&mut self, doc: &mut Document, now: Instant, budget: Option<Duration>) -> usize {
        match self {
            Js::Boa(j) => j.run_due_timers_within(doc, now, budget),
            Js::Vm(j) => j.run_due_timers_within(doc, budget),
        }
    }

    /// Runs every timer that is due, without a limit.
    pub fn run_due_timers(&mut self, doc: &mut Document, now: Instant) -> usize {
        self.run_due_timers_within(doc, now, None)
    }

    pub fn next_timer_due(&self) -> Option<Instant> {
        match self {
            Js::Boa(j) => j.next_timer_due(),
            Js::Vm(j) => j.next_timer_due(),
        }
    }

    /// When the window has to run tasks next: intervals count too (loading waits for one-shot timers only).
    pub fn next_wakeup(&self) -> Option<Instant> {
        match self {
            Js::Boa(j) => j.next_timer_due(),
            Js::Vm(j) => j.next_wakeup(),
        }
    }
}
