//! `fetch` and `XMLHttpRequest`: the script side queues requests, the host sends them (on its network threads)
//! and hands the answers back with [`Scripting::net_done`].

use boa_engine::{js_string, Context, JsNativeError, JsResult, JsString, JsValue};

use crate::bridge::{arg_str, lend, log, st, unlend, Scripting};
use nexus_dom::Document;

/// A request a script made, ready to send.
#[derive(Clone, Debug)]
pub struct NetRequest {
    pub id: u32,
    pub method: String,
    /// Absolute URL (relative ones are resolved against the page address).
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl NetRequest {
    /// The request body as bytes: binary bodies (typed arrays) arrive as a marker plus one char per byte.
    pub fn body_bytes(&self) -> Vec<u8> {
        match self.body.strip_prefix("\u{0}\u{1}bin:") {
            Some(rest) => rest.chars().map(|c| c as u32 as u8).collect(),
            None => self.body.clone().into_bytes(),
        }
    }
}

/// The answer to a [`NetRequest`].
#[derive(Clone, Debug)]
pub struct NetReply {
    pub status: u16,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// `__netSend(id, method, url, headerLines, body)`: queues the request; returns the absolute URL, `''` when the
/// URL is not a valid http(s) one.
pub(crate) fn net_send(_: &JsValue, args: &[JsValue], cx: &mut Context) -> JsResult<JsValue> {
    let id = args.first().and_then(JsValue::as_number).ok_or_else(|| JsNativeError::typ().with_message("id"))? as u32;
    let method = arg_str(args, 1, cx)?;
    let raw = arg_str(args, 2, cx)?;
    let lines = arg_str(args, 3, cx)?;
    let body = arg_str(args, 4, cx)?;
    let base = st(cx).borrow().base.clone();
    let url = url::Url::parse(&base).ok().and_then(|b| b.join(&raw).ok()).or_else(|| url::Url::parse(&raw).ok());
    let Some(url) = url.filter(|u| matches!(u.scheme(), "http" | "https")) else { return Ok(js_string!("").into()) };
    let headers = lines
        .lines()
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    let mut state = st(cx).borrow_mut();
    if state.net_out.len() < 256 {
        state.net_out.push(NetRequest { id, method, url: url.to_string(), headers, body });
    }
    Ok(JsString::from(url.as_str()).into())
}

impl Scripting {
    /// The requests scripts made since the last call.
    pub fn take_requests(&mut self) -> Vec<NetRequest> {
        std::mem::take(&mut st(&self.cx).borrow_mut().net_out)
    }

    /// Hands the answer (or the failure) of request `id` to the script that waits for it.
    pub fn net_done(&mut self, doc: &mut Document, id: u32, reply: Result<NetReply, ()>) {
        let prev = lend(doc);
        let result = crate::bridge::guarded(|| (|| -> JsResult<()> {
            let f = self.cx.global_object().get(js_string!("__netDone"), &mut self.cx)?;
            let f = f.as_callable().ok_or_else(|| JsNativeError::typ().with_message("no __netDone"))?;
            let args = match reply {
                Ok(r) => {
                    let headers: String = r.headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
                    [
                        JsValue::from(id),
                        true.into(),
                        r.status.into(),
                        JsString::from(r.url.as_str()).into(),
                        JsString::from(headers.as_str()).into(),
                        JsString::from(String::from_utf8_lossy(&r.body).as_ref()).into(),
                    ]
                }
                Err(()) => [
                    JsValue::from(id),
                    false.into(),
                    0.into(),
                    js_string!("").into(),
                    js_string!("").into(),
                    js_string!("").into(),
                ],
            };
            f.call(&JsValue::undefined(), &args, &mut self.cx)?;
            Ok(())
        })()).unwrap_or(Ok(()));
        let _ = crate::bridge::guarded(|| self.cx.run_jobs());
        unlend(prev);
        if let Err(e) = result {
            log(&self.cx, format!("error: {e}"));
        }
    }
}
