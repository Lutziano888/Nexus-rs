//! What a page may not load: a [`Gate`] is asked before each request a page makes. The pages themselves, updates and
//! everything else the browser wants for itself are never asked about: only a client from [`Client::for_page`] asks.

use std::sync::{Arc, RwLock};

use url::Url;

use crate::{Client, Kind, NetError, NetErrorKind, Response, ScriptReply};

/// What a request of a page is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Frame,
    Script,
    Stylesheet,
    Image,
    Media,
    /// `fetch`, `XMLHttpRequest` and what else scripts send.
    Fetch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Go,
    /// The request is not made.
    Stop,
    /// The request is not made, the page gets this: some wait for their file to arrive, whatever is in it.
    Instead { content_type: String, body: Vec<u8> },
}

/// Where a request comes from: the document that makes it and the page of the tab, which is another one in a frame.
#[derive(Clone, Copy, Debug)]
pub struct From<'a> {
    pub top: &'a Url,
    pub document: &'a Url,
}

/// What a document gets on top of what its server sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// A stylesheet that wins over those of the page.
    pub css: String,
    /// Runs before the scripts of the page.
    pub script: String,
    /// Whether [`Gate::hidden_names`] has something to say about this document.
    pub by_name: bool,
}

pub trait Gate: Send + Sync {
    fn ask(&self, from: From, url: &Url, what: What) -> Answer;

    fn extras(&self, from: From) -> Extras;

    /// The rules (CSS) for elements with these classes and ids, which are new in the document.
    fn hidden_names(&self, from: From, classes: &[&str], ids: &[&str]) -> String;
}

/// The document a client makes requests for.
#[derive(Clone)]
pub(crate) struct ForPage {
    /// The page of the tab, for a document in a frame.
    top: Option<Url>,
    document: Arc<RwLock<Url>>,
}

impl ForPage {
    fn document(&self) -> Url {
        self.document.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Client {
    /// Has `gate` asked about the requests of all pages from now on, for this client and its clones.
    pub fn set_gate(&self, gate: Arc<dyn Gate>) {
        *self.gate.write().unwrap_or_else(|e| e.into_inner()) = Some(gate);
    }

    /// The client for the requests of the document at `url`. From the client of another document: one in a frame there.
    pub fn for_page(&self, url: &Url) -> Client {
        let top = self.page.as_ref().map(|p| p.top.clone().unwrap_or_else(|| p.document()));
        Client { page: Some(ForPage { top, document: Arc::new(RwLock::new(url.clone())) }), ..self.clone() }
    }

    /// The client for what the browser itself wants: nobody is asked.
    pub fn for_browser(&self) -> Client {
        Client { page: None, ..self.clone() }
    }

    /// The document of this client turned out to be at `url`, after redirects.
    pub fn arrived_at(&self, url: &Url) {
        if let Some(p) = &self.page {
            let mut document = p.document.write().unwrap_or_else(|e| e.into_inner());
            if *document != *url {
                *document = url.clone();
            }
        }
    }

    fn with_gate<R>(&self, f: impl FnOnce(&dyn Gate, From) -> R) -> Option<R> {
        let page = self.page.as_ref()?;
        let gate = self.gate.read().unwrap_or_else(|e| e.into_inner()).clone()?;
        let document = page.document();
        Some(f(&*gate, From { top: page.top.as_ref().unwrap_or(&document), document: &document }))
    }

    /// Whether the page may load `url`.
    pub fn ask(&self, url: &Url, what: What) -> Answer {
        self.with_gate(|gate, from| gate.ask(from, url, what)).unwrap_or(Answer::Go)
    }

    /// See [`Gate::extras`].
    pub fn extras(&self) -> Extras {
        self.with_gate(|gate, from| gate.extras(from)).unwrap_or_default()
    }

    /// See [`Gate::hidden_names`].
    pub fn hidden_names(&self, classes: &[&str], ids: &[&str]) -> String {
        self.with_gate(|gate, from| gate.hidden_names(from, classes, ids)).unwrap_or_default()
    }

    /// `Ok(None)`: go on with the request.
    pub(crate) fn stopped(&self, url: &Url, what: What) -> Result<Option<Response>, NetError> {
        match self.ask(url, what) {
            Answer::Go => Ok(None),
            Answer::Stop => Err(NetError { kind: NetErrorKind::Blocked, detail: url.to_string() }),
            Answer::Instead { content_type, body } => {
                Ok(Some(Response { url: url.clone(), status: 200, content_type: Some(content_type), body, truncated: false }))
            }
        }
    }
}

impl Kind {
    /// `None` for the page itself.
    pub(crate) fn what(self) -> Option<What> {
        match self {
            Kind::Document => None,
            Kind::Stylesheet => Some(What::Stylesheet),
            Kind::Image => Some(What::Image),
            Kind::Script => Some(What::Script),
        }
    }
}

/// The answer a script gets for `res`, which no server sent: every origin may read it.
pub(crate) fn reply(res: Response) -> ScriptReply {
    let headers = vec![
        ("content-type".to_owned(), res.content_type.unwrap_or_default()),
        ("access-control-allow-origin".to_owned(), "*".to_owned()),
        (crate::FINAL_URL.to_owned(), res.url.to_string()),
    ];
    ScriptReply { url: res.url, status: res.status, headers, body: res.body }
}
