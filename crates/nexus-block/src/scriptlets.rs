//! What rules of the form `site##+js(name, …)` run in a page before its own scripts, and the empty files that take the
//! place of a blocked one. Written for this browser after uBlock Origin's documentation of the names.
//!
//! Only what takes advertising out of data and stops the scripts that show it. Rules that change what a page sends or
//! rewrite its scripts (`trusted-…`, `rpnt`) get past checks of a site, and are left alone on purpose: a rule whose name
//! is not here does nothing.

use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use base64::{engine::general_purpose::STANDARD, Engine as _};

const SCRIPT: &str = include_str!("scriptlets.js");

/// Names in the lists, the function in `scriptlets.js`.
const NAMES: [(&str, &[&str], &str); 10] = [
    ("set-constant.js", &["set.js"], "setConstant"),
    ("json-prune.js", &[], "jsonPrune"),
    ("json-prune-fetch-response.js", &[], "jsonPruneFetchResponse"),
    ("json-prune-xhr-response.js", &[], "jsonPruneXhrResponse"),
    ("abort-on-property-read.js", &["aopr.js"], "abortOnPropertyRead"),
    ("abort-on-property-write.js", &["aopw.js"], "abortOnPropertyWrite"),
    ("abort-current-script.js", &["acs.js", "abort-current-inline-script.js", "acis.js"], "abortCurrentScript"),
    ("remove-node-text.js", &["rmnt.js"], "removeNodeText"),
    ("no-setTimeout-if.js", &["nostif.js", "prevent-setTimeout.js"], "noTimeoutIf"),
    ("no-setInterval-if.js", &["nosiif.js", "prevent-setInterval.js"], "noIntervalIf"),
];
const SHARED: &str = "shared.fn";

/// Names, content type, bytes.
const FILES: [(&str, &[&str], MimeType, &[u8]); 5] = [
    ("noop.js", &["noopjs"], MimeType::ApplicationJavascript, b"(function(){})()"),
    ("noop.txt", &["nooptext"], MimeType::TextPlain, b""),
    ("noop.css", &["noopcss"], MimeType::TextCss, b""),
    ("noop.html", &["noopframe"], MimeType::TextHtml, b"<!DOCTYPE html>"),
    ("1x1.gif", &["1x1-transparent.gif"], MimeType::ImageGif, b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\0\0\0!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;"),
];

pub(crate) fn resources() -> Vec<Resource> {
    let make = |name: &str, aliases: &[&str], kind, content: &[u8], dependencies| Resource {
        name: name.to_owned(),
        aliases: aliases.iter().map(|&a| a.to_owned()).collect(),
        kind: ResourceType::Mime(kind),
        content: STANDARD.encode(content),
        dependencies,
        permission: PermissionMask::default(),
    };
    let mut out = vec![make(SHARED, &[], MimeType::FnJavascript, SCRIPT.as_bytes(), Vec::new())];
    for (name, aliases, function) in NAMES {
        // The matcher calls the function it finds here with the arguments of the rule.
        let call = format!("function {function}Rule() {{ {function}.apply(null, arguments); }}");
        out.push(make(name, aliases, MimeType::ApplicationJavascript, call.as_bytes(), vec![SHARED.to_owned()]));
    }
    out.extend(FILES.iter().map(|(name, aliases, kind, bytes)| make(name, aliases, kind.clone(), bytes, Vec::new())));
    out
}

/// `script` without a trace of its functions in the page.
pub(crate) fn wrap(script: &str) -> String {
    if script.trim().is_empty() { String::new() } else { format!("(function () {{\n{script}\n}})();") }
}
