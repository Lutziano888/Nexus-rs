//! Shadow trees, style sheets made or loaded by scripts, and events through both, from script to picture. Only the V8
//! half of the scripts knows them, so without `NEXUS_ENGINE=v8` there is nothing to test. What is expected is what
//! Chrome does.

use std::collections::HashMap;
use std::time::Duration;

use nexus_css::Device;
use nexus_engine::{frames, Js, MapLoader, Page, Url};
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
                page.live(&mut self.fonts, &mut |_| (), |doc| js.run_due_timers(doc, std::time::Instant::now() + Duration::from_millis(1)));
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
            if frames::draw(page, &mut self.fonts) {
                page.paint(&self.fonts);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn eval(&mut self, src: &str) -> String {
        let js = self.js.as_mut().unwrap();
        let r = self.page.live(&mut self.fonts, &mut |_| (), |doc| js.run(doc, src));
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


/// What the scripts of the tests use: the color of an element, and the element of a tree by its id.
const TOOLS: &str = "<script>var log=[],$=(i,r)=>(r||document).getElementById(i),color=e=>getComputedStyle(e).color.replace('rgb(255, 0, 0)','red').replace('rgb(0, 128, 0)','green').replace('rgb(0, 0, 255)','blue').replace('rgb(0, 0, 0)','black')</script>";

fn with_tools(html: &str) -> String {
    format!("{TOOLS}{html}")
}

#[test]
fn a_component_is_drawn_with_its_own_styles() {
    let mut t = open!(
        &with_tools("<style>p{color:red} #h{display:block;width:300px}</style><div id=h><p id=l>light</p><b slot=x id=b>b</b><i slot=none id=i>i</i></div><p id=o>o</p>
         <script>var r=$('h').attachShadow({mode:'open'});r.innerHTML='<style>p{color:green;margin:0;height:20px} :host{background:blue}</style><p id=p>in</p><slot name=x></slot><section id=s><slot></slot></section>'</script>"),
        &[]
    );
    assert_eq!(t.eval("console.log(color($('p',r)),color($('o')),color($('l')),$('p',r).getBoundingClientRect().height,getComputedStyle($('h')).backgroundColor)"), "green red red 20 rgb(0, 0, 255)");
    // In the order of the slots, and not at all without one.
    assert_eq!(t.eval("var y=e=>e.getBoundingClientRect().top;console.log(y($('p',r))<y($('b')),y($('b'))<y($('l')),$('i').getBoundingClientRect().height,$('p'),$('h').shadowRoot===r,$('p',r).isConnected)"), "true true 0 null true true");
}

#[test]
fn a_shadow_tree_written_in_the_html_is_one() {
    let mut t = open!(
        &with_tools("<my-x id=h><template shadowrootmode=open><style>span{color:green}</style><span id=s>a</span><slot></slot></template><span id=l>b</span></my-x>
         <script>customElements.define('my-x',class extends HTMLElement{constructor(){super();log.push(!!this.shadowRoot,this.childNodes.length)}connectedCallback(){log.push('in')}})</script>"),
        &[]
    );
    assert_eq!(t.eval("console.log(log.join(),color($('s',$('h').shadowRoot)),color($('l')),document.querySelector('template'))"), "true,1,in green black null");
}

#[test]
fn elements_in_shadow_trees_come_to_life() {
    let mut t = open!(
        &with_tools("<style>:not(:defined){color:red}</style><div id=h></div><script>var r=$('h').attachShadow({mode:'open'});r.innerHTML='<my-y id=y></my-y>'</script><my-y id=z></my-y>"),
        &[]
    );
    assert_eq!(t.eval("console.log(color($('z')))"), "red");
    assert_eq!(
        t.eval("customElements.define('my-y',class extends HTMLElement{connectedCallback(){log.push(this.id)}disconnectedCallback(){log.push('-'+this.id)}});$('h').remove();console.log(log.join());setTimeout(()=>console.log(color($('z'))),20)"),
        "y,z,-y|black"
    );
}

#[test]
fn an_event_shows_each_tree_its_own_target() {
    let mut t = open!(&with_tools("<div id=h><b id=l>x</b></div><script>var r=$('h').attachShadow({mode:'open'});r.innerHTML='<a id=a><i id=i>y</i><slot id=s></slot></a>';
        var say=(n,o,c)=>o.addEventListener('ping',e=>log.push(n+':'+(e.target.id||e.target.nodeName)+e.eventPhase),c);
        say('doc',document);say('h',$('h'));say('hc',$('h'),true);say('a',$('a',r));say('s',$('s',r));</script>"), &[]);
    assert_eq!(t.eval("$('i',r).dispatchEvent(new Event('ping',{bubbles:true,composed:true}));console.log(log.join());log=[]"), "hc:h2,a:i3,h:h2,doc:h3");
    assert_eq!(t.eval("$('i',r).dispatchEvent(new Event('ping',{bubbles:true}));console.log(log.join());log=[]"), "a:i3");
    // From a slotted child through the slot that shows it.
    assert_eq!(t.eval("$('l').dispatchEvent(new Event('ping',{bubbles:true}));console.log(log.join())"), "hc:l1,s:l3,a:l3,h:l3,doc:l3");
}

#[test]
fn a_click_in_a_shadow_tree_finds_the_link() {
    let mut t = open!("<div id=h><b id=l>text</b></div><script>var r=h.attachShadow({mode:'closed'});r.innerHTML='<a href=/there style=\"display:block;height:40px\"><slot></slot></a>'</script>", &[]);
    assert_eq!(t.eval("console.log(document.elementFromPoint(20,20).id)"), "l");
    let at = t.page.element_at_scrolled(20.0, 20.0, 0.0, 600.0).unwrap();
    assert_eq!(t.page.link_of_node(at).unwrap().as_str(), "https://a.test/there");
}

#[test]
fn sheets_made_by_scripts_apply_where_they_are_adopted() {
    let mut t = open!(
        &with_tools("<p id=o>o</p><div id=h></div><script>var r=$('h').attachShadow({mode:'open'});r.innerHTML='<p id=p>x</p>';var s=new CSSStyleSheet;s.replaceSync('p{color:red}');r.adoptedStyleSheets=[s]</script>"),
        &[]
    );
    assert_eq!(t.eval("console.log(color($('p',r)),color($('o')),document.querySelectorAll('style').length)"), "red black 0");
    assert_eq!(t.eval("s.insertRule('p{color:green}',1);document.adoptedStyleSheets.push(s);setTimeout(()=>console.log(color($('p',r)),color($('o')),s.cssRules.length),10)"), "green green 2");
    assert_eq!(t.eval("r.adoptedStyleSheets=[];console.log(color($('p',r)),color($('o')))"), "black green");
}

#[test]
fn the_rules_of_a_sheet_can_be_read_and_changed() {
    let css = "/* a { } */ p { color: red } @media (min-width: 1px) { .a > b { color: blue } i { margin: 0 } } @keyframes k { from { left: 0 } } .c::after { content: '}' }";
    let mut t = open!(&with_tools(&format!("<style id=s>{css}</style><p id=p>x</p>")), &[]);
    assert_eq!(
        t.eval("var sh=$('s').sheet,R=sh.cssRules;console.log(R.length,R[0].selectorText,R[0].style.color,R[1].conditionText,R[1].cssRules[0].selectorText,R[2].name,R[3].style.content,R[1] instanceof CSSMediaRule,document.styleSheets[0]===sh)"),
        "4 p red (min-width: 1px) .a > b k '}' true true"
    );
    assert_eq!(t.eval("R[0].style.color='green';console.log(color($('p')))"), "green");
    assert_eq!(t.eval("sh.insertRule('#p{color:blue}',4);console.log(color($('p')),sh.cssRules.length);sh.deleteRule(4);console.log(color($('p')));try{sh.insertRule('p{}',9)}catch(e){console.log(e.name)}"), "blue 5|green|IndexSizeError");
    assert_eq!(t.eval("sh.disabled=true;console.log(color($('p')))"), "black");
}

#[test]
fn has_follows_what_scripts_do() {
    let mut t = open!(&with_tools("<style>#a:has(.on) p{color:red}</style><div id=a><p id=p>x</p><b id=b></b></div>"), &[]);
    assert_eq!(t.eval("console.log(color($('p')));$('b').className='on';console.log(color($('p')));$('b').remove();console.log(color($('p')))"), "black|red|black");
}

// Computed values, places and sheets as Chromium gives them.

#[test]
fn computed_values_are_those_of_this_moment() {
    let mut t = open!("<!doctype html><style>#a{width:50%;padding:10px;border:2px solid;--x: 5px ;color:rgba(255,0,0,.5);transform:translate(50%,10px)} #a::before{content:'hi';color:blue} .w{width:100px!important;box-sizing:border-box}</style><body style='margin:0'><div id=a>x</div><script>var a=document.getElementById('a'),c=getComputedStyle(a)</script>", &[]);
    assert_eq!(t.eval("console.log(c.width,c.getPropertyValue('--x'),c.color,c.transform,c.padding,c.borderTopWidth,c['border-top-style'],c.border)"), "400px 5px rgba(255, 0, 0, 0.5) matrix(1, 0, 0, 1, 212, 10) 10px 2px solid 2px solid rgba(255, 0, 0, 0.5)");
    assert_eq!(t.eval("a.className='w';console.log(c.width,c.boxSizing);a.style.color='red';console.log(c.color,c.opacity,c.position,c.zIndex)"), "100px border-box|rgb(255, 0, 0) 1 static auto");
    assert_eq!(t.eval("var p=getComputedStyle(a,'::before');console.log(p.content,p.color,getComputedStyle(a,'::after').content);a.style.display='none';console.log(c.display,c.width)"), "\"hi\" rgb(0, 0, 255) none|none 100px");
    assert_eq!(t.eval("a.remove();console.log('['+c.color+']');try{c.color='red'}catch(e){console.log(e.name)}"), "[]|NoModificationAllowedError");
}

#[test]
fn inline_elements_have_a_place() {
    let mut t = open!("<!doctype html><script></script><style>*{font:16px/20px monospace}</style><body style='margin:0;width:200px'><div>ab <a id=a style='padding:0 5px'>link</a></div><span id=s>text<div id=d style='height:30px'></div></span>", &[]);
    assert_eq!(t.eval("var r=a.getBoundingClientRect();console.log(r.width>30&&r.width<80,r.left>10&&r.left<60,r.top>=0&&r.bottom<=20);console.log(s.getBoundingClientRect().height>=30,s.getBoundingClientRect().width)"), "true true true|true 200");
    assert_eq!(t.eval("console.log(document.elementFromPoint(r.left+r.width/2,10).id,document.elementFromPoint(5,30).id||document.elementFromPoint(5,30).nodeName,document.elementsFromPoint(5,45).map(e=>e.id||e.nodeName).join(),document.elementFromPoint(-1,5))"), "a s d,s,BODY,HTML null");
}

#[test]
fn sheets_a_script_links_are_loaded_and_say_so() {
    let mut t = open!("<!doctype html><body style='margin:0'><link rel=stylesheet href='/a.css' onload=\"window.first=1\"><p id=p>x</p>", &[("https://a.test/a.css", "p{color:red}")]);
    assert_eq!(t.eval("console.log(window.first,document.styleSheets.length,getComputedStyle(p).color)"), "1 1 rgb(255, 0, 0)");
    assert_eq!(t.eval("var l=document.createElement('link');l.rel='stylesheet';l.media='print';l.href='data:text/css,p{color:green}';l.onload=()=>{var c=getComputedStyle(p).color;l.media='all';console.log(c,getComputedStyle(p).color,l.sheet.cssRules.length,l.sheet.ownerNode===l)};document.body.append(l)"), "rgb(255, 0, 0) rgb(0, 128, 0) 1 true");
    assert_eq!(t.eval("var q=document.createElement('link');q.rel='preload';q.as='style';q.href='data:text/css,p{color:blue}';q.onload=()=>{q.onload=null;q.rel='stylesheet';q.onload=()=>console.log(getComputedStyle(p).color)};document.body.append(q)"), "rgb(0, 0, 255)");
    assert_eq!(t.eval("q.remove();console.log(getComputedStyle(p).color,q.sheet)"), "rgb(0, 128, 0) null");
}

#[test]
fn a_page_can_construct_its_own_elements() {
    let mut t = open!(&with_tools("<script>class A extends HTMLElement{constructor(){super();log.push('a');this.attachShadow({mode:'open'}).innerHTML='<b>x</b>'}connectedCallback(){log.push('in')}}
        class B extends HTMLElement{constructor(){super();this.a=new A;this.t=document.createElement('x-a');log.push('b')}}customElements.define('x-a',A);customElements.define('x-b',B)</script>"), &[]);
    assert_eq!(t.eval("var a=new A;console.log(a.localName,a instanceof A,a.matches(':defined'),a.shadowRoot.innerHTML,log.join());log=[];document.body.append(a);console.log(log.join());log=[]"), "x-a true true <b>x</b> a|in");
    assert_eq!(t.eval("var b=document.createElement('x-b');console.log(b.localName,b.a!==b.t,b.a.localName,b.t.localName,log.join());class C extends HTMLElement{};for(var K of [C,HTMLElement])try{new K}catch(e){console.log(e.name)}"), "x-b true x-a x-a a,a,b|TypeError|TypeError");
}

/// A script that measures again and again after changes gets real places each time (heise and IKEA do so dozens of
/// times in one go; after the eighth everything used to be 0).
#[test]
fn a_script_may_measure_as_often_as_it_likes() {
    let mut t = open!("<!doctype html><script></script><body style='margin:0'><div id=a style='height:10px'></div>", &[]);
    assert_eq!(t.eval("var l=[];for(var i=1;i<=40;i++){a.style.width=i+'px';l.push(a.getBoundingClientRect().width)}console.log(l.every((w,i)=>w===i+1),l.length)"), "true 40");
}
