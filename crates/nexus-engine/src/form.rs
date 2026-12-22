//! Form submission (M13.2): the successful controls of a form as a query (`GET`) or a body (`POST`), encoded as
//! `application/x-www-form-urlencoded`.

use nexus_dom::{Document, NodeId};

use crate::load::Target;
use crate::{control_value, Page, Url};

/// The form `control` is in.
fn form_of(doc: &Document, control: NodeId) -> Option<NodeId> {
    std::iter::successors(Some(control), |&n| doc.parent_element(n)).find(|&n| doc.local_name(n) == Some("form"))
}

/// The `submit` event of the form of `control`, to send before the form is: the page's listeners may fill in fields
/// or keep the form with `preventDefault` (`false` then).
pub fn announce_submit(page: &mut Page, js: &mut nexus_js::Js, control: NodeId) -> bool {
    let Some(form) = form_of(&page.doc, control) else { return true };
    js.dispatch(&mut page.doc, Some(form), "submit", true, "Event", &[])
}

/// The value of `option`: its `value` attribute, else its text with white space collapsed.
fn option_value(doc: &Document, option: NodeId) -> String {
    match doc.attr(option, "value") {
        Some(value) => value.to_owned(),
        None => doc.text_content(option).split_ascii_whitespace().collect::<Vec<_>>().join(" "),
    }
}

/// The value a `select` sends: its chosen option's, else its first option's (empty without options).
fn select_value(doc: &Document, select: NodeId) -> String {
    let options: Vec<NodeId> = doc.descendants(select).filter(|&o| doc.local_name(o) == Some("option")).collect();
    let chosen = options.iter().copied().find(|&o| doc.attr(o, "selected").is_some());
    chosen.or_else(|| options.first().copied()).map_or(String::new(), |o| option_value(doc, o))
}

/// The `input`, `button` or element inside one that submits a form, if `node` is one: an `input` of type submit or
/// image, or a `button` of type submit (the default). Disabled ones do not submit.
pub fn submitter(doc: &Document, node: NodeId) -> Option<NodeId> {
    std::iter::successors(Some(node), |&n| doc.parent_element(n)).find(|&n| {
        if doc.attr(n, "disabled").is_some() {
            return false;
        }
        match doc.local_name(n) {
            Some("input") => doc.attr(n, "type").is_some_and(|t| {
                t.eq_ignore_ascii_case("submit") || t.eq_ignore_ascii_case("image")
            }),
            Some("button") => doc.attr(n, "type").is_none_or(|t| t.eq_ignore_ascii_case("submit")),
            _ => false,
        }
    })
}

/// The name/value pairs a form sends: controls with a `name` that are not disabled, checkboxes and radio buttons
/// only when checked, the pressed submit button (only it among the buttons), the chosen option of a `select` and the
/// text of a `textarea`, in document order. File fields, image buttons and reset buttons send nothing.
fn successful(doc: &Document, form: NodeId, pressed: Option<NodeId>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for n in doc.descendants(form) {
        if n == form || doc.attr(n, "disabled").is_some() {
            continue;
        }
        let Some(name) = doc.attr(n, "name").filter(|s| !s.is_empty()) else { continue };
        match doc.local_name(n) {
            Some("input") => {
                let kind = doc.attr(n, "type").unwrap_or("text").to_ascii_lowercase();
                if matches!(kind.as_str(), "reset" | "button" | "image" | "file") {
                    continue;
                }
                if matches!(kind.as_str(), "checkbox" | "radio") && doc.attr(n, "checked").is_none() {
                    continue;
                }
                if kind == "submit" && Some(n) != pressed {
                    continue;
                }
                let default = matches!(kind.as_str(), "checkbox" | "radio" | "submit").then_some("on");
                let value = doc.attr(n, "value").or(default).unwrap_or("");
                out.push((name.to_owned(), value.to_owned()));
            }
            Some("select") => out.push((name.to_owned(), select_value(doc, n))),
            Some("textarea") => out.push((name.to_owned(), control_value(doc, n).unwrap_or_default())),
            Some("button") => {
                let kind = doc.attr(n, "type").unwrap_or("submit").to_ascii_lowercase();
                if kind == "submit" && Some(n) == pressed {
                    out.push((name.to_owned(), doc.attr(n, "value").unwrap_or("").to_owned()));
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether a radio button of the same group as `node` is checked.
fn radio_checked(doc: &Document, form: NodeId, node: NodeId) -> bool {
    let name = doc.attr(node, "name").unwrap_or("");
    doc.descendants(form).any(|n| {
        n != node
            && doc.local_name(n) == Some("input")
            && doc.attr(n, "type").is_some_and(|t| t.eq_ignore_ascii_case("radio"))
            && doc.attr(n, "name") == Some(name)
            && doc.attr(n, "checked").is_some()
    })
}

/// Whether `node` is `required` and has no value: an empty text control, an unchecked checkbox or radio group, a
/// `select` whose chosen option is empty. Disabled and read-only controls cannot be invalid.
fn missing_required(doc: &Document, form: NodeId, node: NodeId) -> bool {
    if doc.attr(node, "required").is_none() || doc.attr(node, "disabled").is_some() {
        return false;
    }
    match doc.local_name(node) {
        Some("input") => {
            let kind = doc.attr(node, "type").unwrap_or("text").to_ascii_lowercase();
            match kind.as_str() {
                "hidden" | "submit" | "image" | "reset" | "button" | "range" | "color" | "file" => false,
                "checkbox" => doc.attr(node, "checked").is_none(),
                "radio" => doc.attr(node, "checked").is_none() && !radio_checked(doc, form, node),
                _ => doc.attr(node, "readonly").is_none() && control_value(doc, node).is_some_and(|v| v.is_empty()),
            }
        }
        Some("textarea") => {
            doc.attr(node, "readonly").is_none() && control_value(doc, node).is_some_and(|v| v.is_empty())
        }
        Some("select") => select_value(doc, node).is_empty(),
        _ => false,
    }
}

/// The first control in the form of `control` that is `required` and empty, in document order: a submit waits until
/// it has a value. `None` when the form is complete or `control` lies outside a form.
pub fn invalid_control(page: &Page, control: NodeId) -> Option<NodeId> {
    let doc = &page.doc;
    let form = form_of(doc, control)?;
    doc.descendants(form).filter(|&n| n != form).find(|&n| missing_required(doc, form, n))
}

/// What a submit of `control` (a field, or the pressed button) sends: `GET` puts the successful controls into the
/// query of the form's action, `POST` into the body. `None` outside a form or without a document URL to resolve the
/// action against. The action's own query is replaced, as HTML says.
pub fn submission(page: &Page, control: NodeId, pressed: Option<NodeId>) -> Option<Target> {
    encode(&page.doc, page.base.as_ref()?, form_of(&page.doc, control)?, pressed)
}

/// [`submission`] for a form a script sends (see [`nexus_js::set_form_encoder`]).
pub(crate) fn encode_for_script(doc: &Document, location: &str, form: NodeId, pressed: Option<NodeId>) -> Option<nexus_js::FormData> {
    let base = crate::document_base(doc, Url::parse(location).ok().as_ref())?;
    match encode(doc, &base, form, pressed)? {
        Target::Url(url) => Some(nexus_js::FormData { url: url.into(), body: None }),
        Target::Post { url, body } => Some(nexus_js::FormData { url: url.into(), body: Some(body) }),
        Target::File(_) => None,
    }
}

fn encode(doc: &Document, base: &Url, form: NodeId, pressed: Option<NodeId>) -> Option<Target> {
    let action = doc.attr(form, "action").unwrap_or("").trim();
    let mut url = if action.is_empty() { base.clone() } else { base.join(action).ok()? };
    url.set_fragment(None);
    let pairs = successful(doc, form, pressed);
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .finish();
    let method = doc.attr(form, "method").unwrap_or("get").to_ascii_lowercase();
    if method == "post" {
        return Some(Target::Post { url, body: query.into_bytes() });
    }
    url.set_query((!query.is_empty()).then_some(query.as_str()));
    Some(Target::Url(url))
}
