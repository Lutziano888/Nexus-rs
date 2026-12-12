//! Form submission (M13.2): the successful controls of a form as a query (`GET`) or a body (`POST`), encoded as
//! `application/x-www-form-urlencoded`.

use nexus_dom::{Document, NodeId};

use crate::load::Target;
use crate::{control_value, Page};

/// The value of `option`: its `value` attribute, else its text with white space collapsed.
fn option_value(doc: &Document, option: NodeId) -> String {
    match doc.attr(option, "value") {
        Some(value) => value.to_owned(),
        None => doc.text_content(option).split_ascii_whitespace().collect::<Vec<_>>().join(" "),
    }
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
            Some("select") => {
                let options: Vec<NodeId> =
                    doc.descendants(n).filter(|&o| doc.local_name(o) == Some("option")).collect();
                let chosen = options.iter().copied().find(|&o| doc.attr(o, "selected").is_some());
                let value = chosen.or_else(|| options.first().copied()).map_or(String::new(), |o| option_value(doc, o));
                out.push((name.to_owned(), value));
            }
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

/// What a submit of `control` (a field, or the pressed button) sends: `GET` puts the successful controls into the
/// query of the form's action, `POST` into the body. `None` outside a form or without a document URL to resolve the
/// action against. The action's own query is replaced, as HTML says.
pub fn submission(page: &Page, control: NodeId, pressed: Option<NodeId>) -> Option<Target> {
    let doc = &page.doc;
    let form = std::iter::successors(Some(control), |&n| doc.parent_element(n))
        .find(|&n| doc.local_name(n) == Some("form"))?;
    let action = doc.attr(form, "action").unwrap_or("").trim();
    let base = page.base.as_ref()?;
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
