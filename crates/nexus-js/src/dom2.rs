//! More DOM methods: innerHTML/outerHTML, insertAdjacentHTML, cloneNode, replaceChild, matches, closest, contains.

use boa_engine::{Context, JsNativeError, JsResult, JsString, JsValue};
use nexus_dom::{parse_fragment, quick_fragment, Document, NodeData, NodeId};

use crate::bridge::{arg_str, dirty, node_of, selectors, with_doc, wrap};

fn s(v: String) -> JsValue {
    JsString::from(v.as_str()).into()
}

fn context_name(doc: &Document, id: NodeId) -> String {
    doc.local_name(id).unwrap_or("body").to_string()
}

/// Parses `html` in the context of `ctx` and returns the new (detached) nodes copied into `doc`.
pub(crate) fn fragment_nodes(doc: &mut Document, ctx: NodeId, html: &str) -> Vec<NodeId> {
    let context = context_name(doc, ctx);
    // Nothing to parse: text alone, where text alone is just that.
    if !html.contains(['<', '&', '\r', '\0']) && matches!(&*context, "div" | "span" | "p" | "li" | "a" | "b" | "i" | "em" | "strong" | "label" | "button" | "td" | "th" | "h1" | "h2" | "h3") {
        return if html.is_empty() { Vec::new() } else { vec![doc.create(NodeData::Text(html.to_owned()))] };
    }
    if let Some(nodes) = quick_fragment(doc, html, &context) {
        return nodes;
    }
    let frag = parse_fragment(html, &context);
    let holder = doc.create_element("template");
    if let Some(root) = frag.element_children(frag.root()).next() {
        doc.import_children(&frag, root, holder);
    }
    let kids: Vec<NodeId> = doc.children(holder).collect();
    for k in &kids {
        doc.detach(*k);
    }
    kids
}

pub(crate) fn get_inner_html(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(s(with_doc(|d| d.inner_html(id))?))
}

pub(crate) fn set_inner_html(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let html = arg_str(args, 0, cx)?;
    with_doc(|d| {
        while let Some(c) = d.node(id).first_child {
            d.detach(c);
        }
        for n in fragment_nodes(d, id, &html) {
            d.append(id, n);
        }
    })?;
    dirty(cx);
    Ok(JsValue::undefined())
}

pub(crate) fn get_outer_html(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(s(with_doc(|d| d.outer_html(id))?))
}

pub(crate) fn set_outer_html(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let html = arg_str(args, 0, cx)?;
    with_doc(|d| {
        let Some(parent) = d.node(id).parent else { return };
        for n in fragment_nodes(d, parent, &html) {
            d.insert_before(id, n);
        }
        d.detach(id);
    })?;
    dirty(cx);
    Ok(JsValue::undefined())
}

pub(crate) fn insert_adjacent_html(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let pos = arg_str(args, 0, cx)?.to_ascii_lowercase();
    let html = arg_str(args, 1, cx)?;
    let ok = with_doc(|d| {
        let parent = d.node(id).parent;
        match pos.as_str() {
            "beforebegin" | "afterend" if parent.is_none() => return false,
            "beforebegin" | "afterbegin" | "beforeend" | "afterend" => {}
            _ => return false,
        }
        let ctx = if pos.starts_with("before") && pos != "beforeend" || pos == "afterend" { parent.unwrap_or(id) } else { id };
        let nodes = fragment_nodes(d, ctx, &html);
        let first = d.node(id).first_child;
        let next = d.node(id).next_sibling;
        for n in nodes {
            match pos.as_str() {
                "beforebegin" => d.insert_before(id, n),
                "afterbegin" => match first {
                    Some(f) => d.insert_before(f, n),
                    None => d.append(id, n),
                },
                "beforeend" => d.append(id, n),
                _ => match next {
                    Some(x) => d.insert_before(x, n),
                    None => d.append(parent.unwrap_or(id), n),
                },
            }
        }
        true
    })?;
    if !ok {
        return Err(JsNativeError::syntax().with_message("invalid insertAdjacentHTML position").into());
    }
    dirty(cx);
    Ok(JsValue::undefined())
}

pub(crate) fn clone_node(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let deep = args.first().is_some_and(|v| v.to_boolean());
    let c = with_doc(|d| d.clone_node(id, deep))?;
    wrap(c, cx)
}

pub(crate) fn replace_child(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let parent = node_of(this, cx)?;
    let new = node_of(args.first().unwrap_or(&JsValue::undefined()), cx)?;
    let old = node_of(args.get(1).unwrap_or(&JsValue::undefined()), cx)?;
    let ok = with_doc(|d| {
        if d.node(old).parent != Some(parent) || d.descendants(new).any(|n| n == parent) {
            return false;
        }
        if new != old {
            d.insert_before(old, new);
            d.detach(old);
        }
        true
    })?;
    if !ok {
        return Err(JsNativeError::typ().with_message("cannot replace child").into());
    }
    dirty(cx);
    Ok(args[1].clone())
}

pub(crate) fn matches_sel(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let list = selectors(&arg_str(args, 0, cx)?)?;
    Ok(with_doc(|d| d.element(id).is_some() && list.0.iter().any(|s| nexus_css::matches(s, d, id)))?.into())
}

pub(crate) fn closest(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let list = selectors(&arg_str(args, 0, cx)?)?;
    let found = with_doc(|d| {
        let mut cur = Some(id);
        while let Some(n) = cur {
            if d.element(n).is_some() && list.0.iter().any(|s| nexus_css::matches(s, d, n)) {
                return Some(n);
            }
            cur = d.node(n).parent;
        }
        None
    })?;
    match found {
        Some(n) => wrap(n, cx),
        None => Ok(JsValue::null()),
    }
}

pub(crate) fn contains(this: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let Some(other) = args.first().filter(|v| !v.is_null_or_undefined()) else { return Ok(false.into()) };
    let other = node_of(other, cx)?;
    Ok(with_doc(|d| d.descendants(id).any(|n| n == other))?.into())
}

pub(crate) fn has_child_nodes(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(with_doc(|d| d.node(id).first_child.is_some())?.into())
}

pub(crate) fn node_type(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(with_doc(|d| match d.node(id).data {
        NodeData::Element(_) => 1,
        NodeData::Text(_) => 3,
        NodeData::Comment(_) => 8,
        NodeData::Document if d.node(id).parent.is_none() && id.index() != 0 => 11,
        NodeData::Document => 9,
        NodeData::Doctype { .. } => 10,
    })?
    .into())
}

fn rect_of(id: NodeId, cx: &Context) -> [f32; 4] {
    crate::bridge::st(cx).borrow().rects.get(&id.index()).copied().unwrap_or([0.0; 4])
}

pub(crate) fn rect_part(this: &JsValue, cx: &mut Context, i: usize) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    Ok(f64::from(rect_of(id, cx)[i].round()).into())
}

pub(crate) fn bounding_rect(this: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(this, cx)?;
    let [x, y, w, h] = rect_of(id, cx).map(f64::from);
    // Viewport coordinates: the document scrolled up by `scrollY`.
    let scroll = cx.global_object().get(JsString::from("scrollY"), cx).ok().and_then(|v| v.as_number()).unwrap_or(0.0);
    // An element without a box (no layout yet) stays at 0.
    let y = if (x, y, w, h) == (0.0, 0.0, 0.0, 0.0) { y } else { y - scroll };
    let mut o = boa_engine::object::ObjectInitializer::new(cx);
    for (k, v) in [("x", x), ("y", y), ("left", x), ("top", y), ("width", w), ("height", h), ("right", x + w), ("bottom", y + h)] {
        o.property(JsString::from(k), v, boa_engine::property::Attribute::all());
    }
    Ok(o.build().into())
}

/// The nodes to insert for `child`: its children (detached) when it is a document fragment, else itself.
pub(crate) fn expand(d: &mut Document, child: NodeId) -> Vec<NodeId> {
    if !matches!(d.node(child).data, NodeData::Document) {
        return vec![child];
    }
    let kids: Vec<NodeId> = d.children(child).collect();
    for k in &kids {
        d.detach(*k);
    }
    kids
}

pub(crate) fn create_fragment(_: &JsValue, _: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = with_doc(|d| d.create(NodeData::Document))?;
    wrap(id, cx)
}

/// `__computedValue(el, name)`: the computed value of the CSS property `name` (kebab case), `''` when unknown.
pub(crate) fn computed_value(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(args.first().unwrap_or(&JsValue::undefined()), cx)?;
    let name = arg_str(args, 1, cx)?;
    let mut state = crate::bridge::st(cx).borrow_mut();
    state.wants_styles = true;
    let v = state.styles.get(&id.index()).and_then(|l| l.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()));
    Ok(s(v.unwrap_or_default()))
}

/// `__attrNames(el)`: the attribute names of an element as an array.
pub(crate) fn attr_names(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = node_of(args.first().unwrap_or(&JsValue::undefined()), cx)?;
    let names: Vec<String> = with_doc(|d| {
        d.element(id).map(|e| e.attrs.iter().map(|a| a.name.local.to_string()).collect()).unwrap_or_default()
    })?;
    let items: Vec<JsValue> = names.iter().map(|n| JsString::from(n.as_str()).into()).collect();
    Ok(boa_engine::object::builtins::JsArray::from_iter(items, cx).into())
}

pub(crate) fn create_comment(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let text = arg_str(args, 0, cx)?;
    let id = with_doc(|d| d.create(NodeData::Comment(text)))?;
    wrap(id, cx)
}

/// `__runScript(text)`: runs `text` as a classic script in the global scope (like the page's own scripts, not as
/// `eval`); returns `''` or the error text. A panic of the engine on a script is caught and reported.
pub(crate) fn run_script(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let text = arg_str(args, 0, cx)?;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        cx.eval(boa_engine::Source::from_bytes(text.as_str())).map(|_| ())
    }));
    let msg = match result {
        Ok(Ok(())) => String::new(),
        Ok(Err(e)) => e.to_string(),
        Err(_) => "the script engine failed on this script".to_string(),
    };
    Ok(s(msg))
}
