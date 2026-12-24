//! Frames: documents and scripts of their own, kept apart by origin. Only V8 has realms side by side, so without
//! `NEXUS_ENGINE=v8` there is nothing to test. What is expected is what Chrome does.

use std::collections::HashMap;
use std::time::Duration;

use nexus_css::Device;
use nexus_engine::{frames, Edit, Js, MapLoader, Page, Url};
use nexus_text::Fonts;

struct Tab {
    page: Page,
    js: Option<Js>,
    fonts: Fonts,
    loader: MapLoader,
    said: Vec<String>,
}

fn device() -> Device {
    Device { width: 800.0, height: 600.0, scale: 1.0, dark: false }
}

impl Tab {
    /// The page at `https://a.test/` and what lies at the other addresses.
    fn open(html: &str, others: &[(&str, &str)]) -> Option<Tab> {
        if std::env::var("NEXUS_ENGINE").as_deref() != Ok("v8") {
            return None;
        }
        let loader = MapLoader(others.iter().map(|(u, b)| (u.to_string(), b.as_bytes().to_vec())).collect::<HashMap<_, _>>());
        let mut fonts = Fonts::system();
        let mut page = Page::load(html.as_bytes(), Some("text/html; charset=utf-8"), Some(&Url::parse("https://a.test/").unwrap()), &loader, &device());
        frames::begin(Some(&page));
        let js = page.run_scripts_live(&mut fonts);
        page.layout(&mut fonts);
        page.paint(&fonts);
        let mut tab = Tab { page, js, fonts, loader, said: Vec::new() };
        tab.settle();
        Some(tab)
    }

    fn settle(&mut self) {
        for _ in 0..30 {
            let step = frames::step(&mut self.page, &mut self.fonts, 0.0);
            for load in step.loads {
                let done = load.run_with(&self.loader);
                frames::loaded(&mut self.page, &mut self.fonts, done);
            }
            let (page, js) = (&mut self.page, &mut self.js);
            if let Some(js) = js {
                frames::with_fonts(&mut self.fonts, || js.run_due_timers(&mut page.doc, std::time::Instant::now() + Duration::from_millis(1)));
                // The window asks when to wake up; that covers the frames.
                let _ = (js.next_wakeup(), js.next_timer_due());
                self.said.extend(js.take_console());
                if js.take_dirty() {
                    page.restyle();
                    page.layout(&mut self.fonts);
                }
            } else {
                frames::run_due(page, &mut self.fonts, Duration::from_millis(50));
            }
            if frames::draw(page, &mut self.fonts) || page.display.is_none() {
                page.paint(&self.fonts);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn eval(&mut self, src: &str) -> String {
        let js = self.js.as_mut().unwrap();
        let r = frames::with_fonts(&mut self.fonts, || js.run(&mut self.page.doc, src));
        if let Err(e) = r {
            self.said.push(e);
        }
        self.settle();
        std::mem::take(&mut self.said).join("|")
    }
}

macro_rules! open {
    ($($a:expr),*) => {
        match Tab::open($($a),*) {
            Some(t) => t,
            None => return,
        }
    };
}

const OWN: &str = "https://a.test/f.html";
const OTHER: &str = "https://b.test/f.html";

#[test]
fn a_frame_of_the_same_origin_is_open_to_the_page() {
    let mut t = open!(
        "<iframe id=f name=kid src=f.html></iframe><script>f.onload=()=>console.log('load',f.contentDocument.title,f.contentWindow.x)</script>",
        &[(OWN, "<title>in</title><p id=p>text</p><script>var x=42;parent.fromChild=location.href</script>")]
    );
    assert_eq!(t.eval("console.log(fromChild)"), "load in 42|https://a.test/f.html");
    let w = "var w=f.contentWindow;";
    assert_eq!(t.eval(&format!("{w}console.log(w===frames[0],w===window.kid,w.parent===window,w.top===window,length,w.frameElement===f,w.document.defaultView===w,w.self===w,w.name)")), "true true true true 1 true true true kid");
    // Every window has its own built-ins, and what is said inside stays inside.
    assert_eq!(t.eval(&format!("{w}console.log(w.Array===Array,w.document===document,w.document.querySelector('p').textContent,w.location.pathname)")), "false false text /f.html");
}

#[test]
fn a_frame_of_another_origin_shows_only_what_it_must() {
    let mut t = open!(
        "<iframe id=f src=https://b.test/f.html></iframe><script>addEventListener('message',e=>console.log(e.data.a,e.origin,e.source===f.contentWindow))</script>",
        &[(OTHER, "<script>var secret=1;let r;try{r=parent.document.title}catch(e){r=e.name}parent.postMessage({a:r},'*');onmessage=e=>parent.postMessage({a:'got '+e.data+' from '+e.origin},e.origin)</script>")]
    );
    assert_eq!(t.eval("0"), "SecurityError https://b.test true");
    assert_eq!(t.eval("var w=f.contentWindow;for(const k of ['document','secret','eval','localStorage']){try{w[k];console.log('open '+k)}catch(e){console.log(e.name)}}"), ["SecurityError"; 4].join("|"));
    assert_eq!(t.eval("console.log(f.contentDocument,f.contentWindow.length,f.contentWindow.closed,f.contentWindow.parent===window)"), "null 0 false true");
    assert_eq!(t.eval("try{f.contentWindow.location.href}catch(e){console.log(e.name)}"), "SecurityError");
    assert_eq!(t.eval("f.contentWindow.postMessage('hi','https://b.test')"), "got hi from https://a.test https://b.test true");
    assert_eq!(t.eval("f.contentWindow.postMessage('hi','https://c.test')"), "", "a message for somebody else is not delivered");
}

#[test]
fn a_window_kept_from_before_does_not_open_another_origin() {
    // The empty document a frame starts with has the page's origin; the window object stays when the frame moves on.
    let mut t = open!(
        "<script>f=document.createElement('iframe');document.documentElement.append(f);w=f.contentWindow;d=f.contentDocument;console.log(typeof w.document);f.src='https://b.test/f.html'</script>",
        &[(OTHER, "<script>var secret=1</script>")]
    );
    assert_eq!(t.eval("for(const g of [()=>w.document,()=>w.secret,()=>w.eval('1'),()=>Object.getPrototypeOf(w).constructor,()=>w.Array]){try{const v=g();console.log(v===undefined||v===null?'nothing':'open')}catch(e){console.log('shut')}}"), "object|shut|shut|shut|shut|shut");
    assert_eq!(t.eval("console.log(d.nodeType)"), "9", "the old document is still there");
}

#[test]
fn a_hidden_frame_can_send_the_page_on() {
    // How a search engine leaves its page: through a frame of its own.
    let mut t = open!(
        "<script>onclick=()=>{const f=document.createElement('iframe');f.src='/post.html';f.onload=()=>f.contentWindow.postMessage('ddg:https://target.test/x',location.origin);document.body.append(f)}</script><p>hit",
        &[("https://a.test/post.html", "<script src=/p.js></script>"), ("https://a.test/p.js", "onmessage=e=>{if(e.origin===location.origin&&e.data.startsWith('ddg:'))parent.window.location.href=e.data.slice(4)}")]
    );
    t.eval("onclick()");
    assert_eq!(t.js.as_mut().unwrap().take_navigation().as_deref(), Some("https://target.test/x"));
}

#[test]
fn a_page_writes_into_its_frame() {
    let mut t = open!(
        "<iframe id=f></iframe><script>const d=f.contentWindow.document;d.open();d.write('<title>w</title><p>one</p><scr'+'ipt>parent.ran=(parent.ran||0)+1</scr'+'ipt>');d.write('<b>two</b>');d.close();console.log(ran,d.title,d.body.innerHTML.replace(/<script.*script>/,''))</script>",
        &[]
    );
    assert_eq!(t.eval("console.log(ran)"), "1 w <p>one</p><b>two</b>|1");
}

#[test]
fn srcdoc_and_blank_belong_to_the_page_and_a_sandbox_does_not() {
    let mut t = open!(
        "<iframe id=a srcdoc='<p>doc</p><script>parent.a1=origin+location.href</script>'></iframe><iframe id=b sandbox=allow-scripts srcdoc='<script>try{parent.x=1}catch(e){parent.postMessage(e.name+origin,\"*\")}</script>'></iframe><iframe id=c sandbox srcdoc='<script>parent.postMessage(1,\"*\")</script>'></iframe><script>onmessage=e=>console.log(e.data,e.origin)</script>",
        &[]
    );
    assert_eq!(t.eval("console.log(a1,a.contentDocument.querySelector('p').textContent,b.contentDocument)"), "SecurityErrornull null|https://a.testabout:srcdoc doc null");
}

#[test]
fn a_sandbox_without_scripts_can_still_let_the_page_in() {
    // YouTube takes an untouched `history` from such a frame.
    let mut t = open!(
        "<script>f=document.createElement('iframe');f.sandbox='allow-same-origin';document.documentElement.append(f);console.log(typeof f.contentWindow.history.pushState)</script>",
        &[]
    );
    assert_eq!(
        t.eval("var d=f.contentDocument;parent.no=0;d.body.innerHTML='<p onclick=\"parent.no=1\">';d.body.firstChild.click();var s=d.createElement('script');s.textContent='parent.no=2';d.body.append(s);console.log(no,d.querySelectorAll('p').length)"),
        "function|0 1"
    );
}

/// A page may call them with its own `history` (YouTube does, for fear of scripts that replaced its own).
#[test]
fn the_history_functions_of_a_frame_work_on_the_history_they_are_called_with() {
    let Some(tab) = Tab::open(
        "<script>var out=[],say=function(x){out.push(x)};
        var f=document.createElement('iframe');f.sandbox='allow-same-origin';document.documentElement.append(f);
        var w=f.contentWindow,h=w.history,P=w.History.prototype;
        P.replaceState.call(history,{a:1},'','/x');say(location.pathname+history.state.a+w.location.href);
        h.pushState.apply(history,[{a:2},'','y?q']);say(location.pathname+location.search+history.state.a);
        try{h.replaceState(null,'','/z')}catch(e){say(e.name)}
        try{P.pushState.call({},null,'')}catch(e){say(e.name)}
        history.replaceState.call(h,{b:3},'');say(h.state.b+':'+history.state.a);
        say(['pushState','replaceState','back','forward','go','length','state'].map(function(k){return +History.prototype.hasOwnProperty(k)}).join(''));
        say(Object.keys(history).length);console.log(out.join('|'))</script>",
        &[],
    ) else { return };
    assert_eq!(tab.said.join("|"), "/x1about:blank|/y?q2|SecurityError|TypeError|3:2|1111111|0");
}

#[test]
fn nodes_move_between_documents() {
    let mut t = open!("<iframe id=f></iframe><div id=d><i>in</i></div><script></script>", &[]);
    assert_eq!(
        t.eval("var d=document.getElementById('d');const b=f.contentDocument.body,i=d.firstChild;b.append(d);console.log(d.isConnected,d.ownerDocument===f.contentDocument,b.innerHTML,document.getElementById('d'),i.parentNode===d,i.textContent);i.textContent='x';console.log(b.textContent)"),
        "true true <div id=\"d\"><i>in</i></div> null true in|x"
    );
    assert_eq!(t.eval("const e=f.contentDocument.createElement('p');e.textContent='back';document.body.append(e);console.log(document.querySelector('p').textContent,e.ownerDocument===document)"), "back true");
}

/// The natives work on the state of one window. It is put in place when a script comes to work on another one, not again
/// for every call (Speedometer runs its tests in a frame, from the page around it).
#[test]
fn a_script_that_works_on_a_frame_stays_in_it() {
    let mut t = open!("<iframe id=f></iframe><script></script>", &[]);
    let js = t.js.as_mut().unwrap();
    js.run(&mut t.page.doc, "var b=f.contentDocument.body").unwrap();
    let before = frames::switches();
    js.run(&mut t.page.doc, "for(let i=0;i<500;i++)b.appendChild(b.ownerDocument.createElement('p')).className='c'+i").unwrap();
    let n = frames::switches() - before;
    assert!(n <= 4, "{n} for 2000 calls");
    assert_eq!(t.eval("console.log(b.childNodes.length,b.lastChild.className,document.querySelector('p'))"), "500 c499 null");
}

/// Wherever a script goes from inside a native or a job, each native finds the document it belongs to.
#[test]
fn natives_find_their_document_whoever_ran_in_between() {
    let mut t = open!("<iframe id=f srcdoc='<title>in</title><i>kid</i>'></iframe><b>page</b><script></script>", &[]);
    t.eval("var d=f.contentDocument,seen=[]");
    // The argument of a native of the page asks the frame, and the other way round.
    let twisted = "var ask=(doc,sel)=>({toString(){doc.querySelector(sel).textContent;return 'x'}});";
    assert_eq!(
        t.eval(&format!("{twisted}document.querySelector('b').setAttribute('k',ask(d,'i'));d.querySelector('i').setAttribute('k',ask(document,'b'));console.log(document.querySelector('b').outerHTML,d.querySelector('i').outerHTML)")),
        "<b k=\"x\">page</b> <i k=\"x\">kid</i>"
    );
    // A script a native starts leaves the realm of that native alone.
    assert_eq!(
        t.eval("window.go=()=>d.querySelector('i').textContent;const s=document.createElement('script');s.textContent='go();seen.push(document.querySelector(\\'b\\').textContent)';document.body.append(s);console.log(seen[0],s.isConnected,document.body.lastChild===s)"),
        "page true true"
    );
    // Jobs and listeners of both, mixed.
    assert_eq!(
        t.eval("f.contentWindow.eval('Promise.resolve().then(()=>parent.seen.push(document.title))');Promise.resolve().then(()=>seen.push(document.querySelector('b').textContent));d.querySelector('i').addEventListener('click',()=>seen.push(document.querySelector('b').textContent));d.querySelector('i').click();setTimeout(()=>console.log(seen.join(),document.querySelectorAll('b').length,d.querySelectorAll('i').length),5)"),
        "page,page,in,page 1 1"
    );
}

#[test]
fn timers_channels_and_changes_reach_across() {
    let mut t = open!(
        "<iframe id=f src=https://b.test/f.html></iframe><script>const c=new MessageChannel();c.port1.onmessage=e=>console.log('port',e.data);f.onload=()=>f.contentWindow.postMessage('p','*',[c.port2]);</script>",
        &[(OTHER, "<script>onmessage=e=>{const p=e.ports[0];p.onmessage=m=>setTimeout(()=>p.postMessage(m.data+1),3);p.postMessage('open')}</script>")]
    );
    assert_eq!(t.eval("c.port1.postMessage(41)"), "port open|port 42");
}

/// Measured again and again: each time what is true then, whether something moved or not.
#[test]
fn measurements_follow_every_kind_of_change() {
    let html = "<style>.m{transform:translate(9px)}.w{width:30px}</style><div id=d style='width:50px;height:10px'>x</div>";
    let ask = "var l=[],m=()=>{const r=e.getBoundingClientRect();l.push(r.left+':'+r.width)};m();e.className='n';m();e.className='m';m();e.className='n';m();e.style.width='';e.className='w';m();e.title='t';m();console.log(l.join())";
    let mut t = open!("<iframe id=f src=f.html></iframe><script></script>", &[(OWN, html)]);
    assert_eq!(t.eval(&format!("var e=f.contentDocument.getElementById('d');{ask}")), "8:50,8:50,17:50,8:50,8:30,8:30");
    let mut t = open!(&format!("{html}<script></script>"), &[]);
    // The page itself measures through `Page::live`, as in the window.
    let (page, js) = (&mut t.page, t.js.as_mut().unwrap());
    page.live(&mut t.fonts, &mut |_| {}, |doc| js.run(doc, &format!("var e=document.getElementById('d');{ask}"))).unwrap();
    assert_eq!(js.take_console(), ["8:50,8:50,17:50,8:50,8:30,8:30"]);
}

#[test]
fn a_removed_frame_is_gone() {
    let mut t = open!("<iframe id=f src=f.html></iframe><script></script>", &[(OWN, "<script>setInterval(()=>parent.n=(parent.n||0)+1,1)</script>")]);
    assert_eq!(t.eval("var e=f;e.remove();globalThis.m=n;console.log(length,e.contentWindow,n>0)"), "0 null true");
    assert_eq!(t.eval("console.log(n-m<3)"), "true");
}

#[test]
fn a_frame_is_laid_out_in_its_own_size_and_painted_in_place() {
    let mut t = open!(
        "<style>body{margin:0}iframe{border:0;width:300px;height:100px;margin:50px 0 0 20px;display:block}</style><iframe id=f src=f.html></iframe><script></script>",
        &[(OWN, "<style>body{margin:0;background:#ff0000}div{height:400px;background:#0000ff}@media(width:300px){div{width:50%}}</style><div>x</div><script>w=innerWidth;h=innerHeight;d=document.querySelector('div').getBoundingClientRect().width</script>")]
    );
    assert_eq!(t.eval("var w=f.contentWindow;console.log(w.w,w.h,w.d,w.document.documentElement.scrollHeight)"), "300 100 150 400");
    let list = t.page.display.as_ref().unwrap();
    let blue = list.items.iter().find_map(|i| match i {
        nexus_paint::Item::Rect { rect, color, .. } if color.b == 255 && color.r == 0 => Some(*rect),
        _ => None,
    });
    let blue = blue.expect("the frame is in the picture");
    assert_eq!((blue.x, blue.y, blue.width, blue.height), (20.0, 50.0, 150.0, 400.0));
    assert!(list.items.iter().any(|i| matches!(i, nexus_paint::Item::PushClip { rect, .. } if rect.width == 300.0 && rect.height == 100.0)));
    // A measurement inside after a change lays the frame out anew.
    assert_eq!(t.eval("const e=w.document.querySelector('div');e.style.width='70px';console.log(e.getBoundingClientRect().width,e.offsetWidth)"), "70 70");
    // The mouse finds what is under it, the wheel scrolls the frame first.
    let iframe = t.page.doc.find_first("iframe").unwrap();
    let hit = frames::hit(&t.page, iframe, 25.0, 60.0).unwrap();
    assert_eq!((hit.x, hit.y), (5.0, 10.0));
    assert!(frames::wheel(&mut t.page, &mut t.fonts, hit, 120.0));
    let hit = frames::hit(&t.page, iframe, 25.0, 60.0).unwrap();
    assert_eq!(hit.y, 130.0);
    t.settle();
    assert!(t.page.display.as_ref().unwrap().items.iter().any(|i| matches!(i, nexus_paint::Item::Rect { rect, color, .. } if color.b == 255 && color.r == 0 && rect.y == -70.0)));
}

#[test]
fn a_click_in_a_frame_stays_there() {
    let mut t = open!(
        "<style>body{margin:0}iframe{border:0}</style><iframe id=f src=f.html></iframe><script>f.onload=()=>console.log('at '+f.contentWindow.location.pathname);onclick=()=>console.log('outer')</script>",
        &[(OWN, "<style>body,p{margin:0}a{display:block;height:20px}</style><a href=/g.html onclick='parent.console.log(event.clientY)'>go</a><a target=_top href=/h.html>top</a>"), ("https://a.test/g.html", "<p>g")]
    );
    let iframe = t.page.doc.find_first("iframe").unwrap();
    let hit = frames::hit(&t.page, iframe, 5.0, 25.0).unwrap();
    let to = frames::click(&mut t.page, &mut t.fonts, hit);
    assert!(matches!(to, Some(nexus_engine::Target::Url(u)) if u.as_str() == "https://a.test/h.html"));
    let hit = frames::hit(&t.page, iframe, 5.0, 5.0).unwrap();
    assert!(frames::click(&mut t.page, &mut t.fonts, hit).is_none());
    assert_eq!(t.eval("0"), "at /f.html|5|at /g.html");
}

#[test]
fn the_keyboard_goes_to_the_frame_that_was_clicked() {
    let mut t = open!(
        "<style>body{margin:0}iframe{border:0}</style><iframe id=f src=f.html></iframe><script>addEventListener('keydown',()=>console.log('outer'))</script>",
        &[(OWN, "<style>body{margin:0}input,button{display:block;height:20px}</style><form action=/g.html><input id=a name=a><input id=p type=password><input id=c type=checkbox name=c><button id=b onclick='parent.console.log(1);return false'>b</button></form><p style='height:900px'><script>const say=parent.console.log;for(const t of ['keydown','input','change','focusin','submit'])addEventListener(t,e=>say(t+' '+(e.target.id||e.target.localName)+(e.key?[e.key,e.code,e.keyCode,e.which,e.ctrlKey,e.shiftKey].join():'')))</script>"), ("https://a.test/g.html?a=hey&c=on", "<p>g")]
    );
    let iframe = t.page.doc.find_first("iframe").unwrap();
    let hit = frames::hit(&t.page, iframe, 5.0, 10.0).unwrap();
    assert!(!frames::has_keyboard() && !frames::edit(&mut t.page, &mut t.fonts, Edit::SelectAll));
    frames::click(&mut t.page, &mut t.fonts, hit);
    assert_eq!((frames::has_keyboard(), frames::field()), (true, Some(false)));
    assert!(frames::key(&mut t.page, &mut t.fonts, "keydown", ("h", "KeyH"), &[("keyCode", 72.0), ("which", 72.0), ("ctrlKey", 0.0), ("shiftKey", 1.0)]));
    assert!(frames::edit(&mut t.page, &mut t.fonts, Edit::Insert("hey".into())) && frames::edit(&mut t.page, &mut t.fonts, Edit::SelectAll));
    assert_eq!(frames::selected_text().as_deref(), Some("hey"));
    assert_eq!(t.eval("console.log(f.contentDocument.getElementById('a').value)"), "focusin a|keydown ah,KeyH,72,72,false,true|input a|hey");
    // Tab goes on, a password is not copied, Space switches the box and clicks the button.
    assert!(frames::tab(&mut t.page, &mut t.fonts, false) && frames::edit(&mut t.page, &mut t.fonts, Edit::Insert("x".into())) && frames::edit(&mut t.page, &mut t.fonts, Edit::SelectAll));
    assert_eq!((frames::selected_text(), frames::press(&mut t.page, &mut t.fonts, true).is_some()), (None, false));
    assert!(frames::tab(&mut t.page, &mut t.fonts, false) && frames::press(&mut t.page, &mut t.fonts, false).is_none() && frames::press(&mut t.page, &mut t.fonts, true).is_some());
    assert!(frames::tab(&mut t.page, &mut t.fonts, false) && frames::press(&mut t.page, &mut t.fonts, false).is_some());
    assert_eq!(t.eval("0"), "focusin p|input p|focusin c|change c|focusin b|1");
    assert!(frames::scroll(&mut t.page, &mut t.fonts, 0.5, 0.0) && frames::scroll(&mut t.page, &mut t.fonts, -9.0, 0.0));
    // Back to the first field: Enter sends the form.
    for _ in 0..3 {
        assert!(frames::tab(&mut t.page, &mut t.fonts, true));
    }
    assert!(frames::enter(&mut t.page, &mut t.fonts).is_none());
    assert_eq!(t.eval("0"), "focusin c|focusin p|focusin a|submit form");
    assert_eq!(t.eval("console.log(f.contentWindow.location.href)"), "https://a.test/g.html?a=hey&c=on");
    // Behind the last one the page gets the keyboard back.
    assert!(!frames::tab(&mut t.page, &mut t.fonts, false) && !frames::has_keyboard());
}

#[test]
fn a_select_in_a_frame_opens_its_list() {
    let mut t = open!(
        "<style>body{margin:0}iframe{border:0}</style><iframe id=f src=f.html></iframe><script></script>",
        &[(OWN, "<style>body{margin:0}select{display:block;height:20px;width:80px}</style><select id=s><option>a<option>b<option>c</select><script>s.onchange=e=>parent.console.log(e.type,e.target.id,s.value)</script>")]
    );
    let iframe = t.page.doc.find_first("iframe").unwrap();
    let click = |t: &mut Tab, y: f32| {
        let hit = frames::hit(&t.page, iframe, 5.0, y).unwrap();
        frames::click(&mut t.page, &mut t.fonts, hit);
        t.eval("0")
    };
    assert_eq!(click(&mut t, 5.0), "");
    let list = t.page.display.as_ref().unwrap().items.len();
    // The second row of the list below the select.
    let row = 48.0;
    assert_eq!(click(&mut t, row), "change s b");
    assert!(t.page.display.as_ref().unwrap().items.len() < list);
    // Opened again and closed by Escape and by a click beside it.
    click(&mut t, 5.0);
    assert!(frames::close_select() && !frames::close_select());
    assert_eq!(t.eval("console.log(f.contentDocument.getElementById('s').selectedIndex)"), "1");
}

/// What a promise of the page goes on with may run right after a script of a frame; `import()` is the page's all the
/// same: a module it knows already does not run a second time.
#[test]
fn a_page_imports_its_modules_whoever_ran_before() {
    let mut t = open!("<iframe id=f src=f.html></iframe><script></script>", &[(OWN, "<script>var go;const p=new Promise(r=>go=r);parent.wait=p</script>")]);
    assert_eq!(t.eval("var u=URL.createObjectURL(new Blob(['export const n=(globalThis.runs=(globalThis.runs||0)+1)'],{type:'text/javascript'}));import(u).then(m=>console.log(m.n))"), "1");
    assert_eq!(t.eval("wait.then(()=>import(u)).then(m=>console.log(m.n));f.contentWindow.setTimeout('go()',0)"), "1");
}

/// A frame that loads has modules of its own; those of the page stay.
#[test]
fn a_frame_leaves_the_modules_of_the_page_alone() {
    let map = |n: u32| format!("<script type=importmap>{{\"imports\":{{\"x\":\"data:text/javascript,export const n={n}\"}}}}</script>");
    let inside = format!("{}<script type=module>import{{n}}from'x';parent.inside=n</script>", map(2));
    let mut t = open!(&format!("{}<iframe id=f src=f.html></iframe><script></script>", map(1)), &[(OWN, &inside)]);
    assert_eq!(t.eval("import('x').then(m=>console.log(m.n,inside))"), "1 2");
}

#[test]
fn a_page_with_a_foreign_base_keeps_its_own_origin() {
    let mut t = open!("<base href=https://b.test/x/><iframe id=f src=/f.html></iframe><script></script>", &[(OTHER, "<p>b")]);
    assert_eq!(t.eval("console.log(origin,location.href,document.baseURI,f.contentDocument)"), "https://a.test https://a.test/ https://b.test/x/ null");
}
