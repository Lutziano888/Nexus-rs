use std::time::{Duration, Instant};

use nexus_dom::{parse_html, Document};
use nexus_js::Scripting;

fn run(html: &str, js: &str) -> Vec<String> {
    let mut doc: Document = parse_html(html);
    let mut s = Scripting::new();
    s.run(&mut doc, js).unwrap_or_else(|e| panic!("{e}"));
    s.run_due_timers(&mut doc, Instant::now() + Duration::from_secs(1));
    s.take_console()
}

#[test]
fn define_upgrades_existing_elements_and_runs_the_callbacks() {
    let log = run(
        "<body><my-el id=a title=t></my-el></body>",
        "class MyEl extends HTMLElement {
           static get observedAttributes() { return ['title']; }
           constructor() { super(); console.log('ctor', this.id); }
           connectedCallback() { console.log('connected', this.id, this.isConnected); }
           disconnectedCallback() { console.log('disconnected'); }
           attributeChangedCallback(n, o, v) { console.log('attr', n, o, v); }
           hello() { return 'hi'; }
         }
         customElements.define('my-el', MyEl);
         var a = document.getElementById('a');
         console.log(a instanceof MyEl, a.hello(), customElements.get('my-el') === MyEl);
         a.setAttribute('title', 'u'); a.setAttribute('other', 'x');
         a.remove();",
    );
    assert_eq!(
        log,
        ["ctor a", "attr title null t", "connected a true", "true hi true", "attr title t u", "disconnected"]
    );
}

#[test]
fn created_elements_are_upgraded_and_connect_on_insertion() {
    let log = run(
        "<body></body>",
        "class X extends HTMLElement { constructor() { super(); this.setAttribute('made', '1'); console.log('ctor'); }
           connectedCallback() { console.log('connected', this.getAttribute('made')); } }
         customElements.define('x-y', X);
         var e = document.createElement('x-y');
         console.log('created', e instanceof X);
         document.body.appendChild(e);
         var f = new X(); console.log(f.localName);",
    );
    assert_eq!(log, ["ctor", "created true", "connected 1", "ctor", "x-y"]);
}

#[test]
fn inserted_markup_is_upgraded_and_when_defined_resolves() {
    let log = run(
        "<body><div id=d></div></body>",
        "class Z extends HTMLElement { connectedCallback() { console.log('z', this.textContent); } }
         customElements.whenDefined('z-z').then(function () { console.log('defined'); });
         customElements.define('z-z', Z);
         document.getElementById('d').innerHTML = '<z-z>t</z-z>';",
    );
    assert_eq!(log, ["z t", "defined"]);
}

#[test]
fn character_data_is_the_interface_of_text_and_comments() {
    let log = run(
        "<body><p id=p>x</p></body>",
        "var p = document.getElementById('p');
         console.log(p.firstChild instanceof CharacterData, document.createComment('c') instanceof CharacterData,
                     p instanceof CharacterData, typeof CharacterData.prototype.remove);",
    );
    assert_eq!(log, ["true true false function"]);
}

#[test]
fn instanceof_a_subclass_walks_the_prototype_chain() {
    let log = run(
        "<body></body>",
        "class A extends HTMLElement {} class B extends A {}
         console.log(document.body instanceof A, B.prototype instanceof A, A.prototype instanceof B,
                     B.prototype instanceof HTMLElement, document.body instanceof HTMLElement, ({}) instanceof A);",
    );
    assert_eq!(log, ["false true false true true false"]);
}

#[test]
fn every_insertion_path_upgrades_and_connects() {
    let log = run(
        "<body><div id=d></div><p id=p></p><template id=t><q-q id=q1><q-q id=q2></q-q></q-q></template></body>",
        "class Q extends HTMLElement { connectedCallback() { console.log('c', this.id || this.getAttribute('k')); } }
         customElements.define('q-q', Q);
         var d = document.getElementById('d'), p = document.getElementById('p');
         function mk(k) { var e = document.createElement('q-q'); e.setAttribute('k', k); return e; }
         var f = document.createDocumentFragment(); f.appendChild(mk('frag')); d.appendChild(f);
         d.appendChild(document.importNode(document.getElementById('t').content, true));
         var f2 = document.createDocumentFragment(); f2.appendChild(mk('ins')); d.insertBefore(f2, null);
         p.before(mk('before')); p.after(mk('after'));
         var r = document.createElement('i'); d.appendChild(r); r.replaceWith(mk('replaceWith'));
         p.insertAdjacentElement('beforebegin', mk('adj'));
         p.replaceChildren(mk('rc'));
         var t2 = document.getElementById('t').content.cloneNode(true); document.body.append(t2);
         var h = document.createElement('div'); h.innerHTML = '<q-q k=\"inner\"></q-q>'; document.body.appendChild(h);
         var f3 = document.createDocumentFragment(); var wrap = document.createElement('div'); wrap.appendChild(mk('deep')); f3.appendChild(wrap);
         var c3 = f3.cloneNode(true); var host = document.createElement('section'); document.body.appendChild(host); host.appendChild(c3);
         console.log(Array.from(document.querySelectorAll('q-q')).filter(function (e) { return !e.isConnected; }).length);",
    );
    let connected: Vec<&str> = log.iter().map(|s| s.as_str()).collect();
    for want in ["c frag", "c q1", "c q2", "c ins", "c before", "c after", "c replaceWith", "c adj", "c rc", "c inner", "c deep"] {
        assert!(connected.contains(&want), "missing {want}: {log:?}");
    }
}
