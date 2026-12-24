//! `<canvas>`: what scripts draw, read back and see on the page, and the pictures they load for it. Only the V8 half of
//! the scripts has a 2D context, so without `NEXUS_ENGINE=v8` there is nothing to test.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_engine::{data_url, frames, ImageSource, Js, MapLoader, Page, Probe, Url};
use nexus_image::Bitmap;
use nexus_text::Fonts;

struct Tab {
    page: Page,
    js: Js,
    fonts: Fonts,
    said: Vec<String>,
    bitmaps: HashMap<Arc<str>, Bitmap>,
    source: ImageSource,
    asked: Vec<String>,
}

/// The page `html`; `None` without V8.
fn open(html: &str) -> Option<Tab> {
    if std::env::var("NEXUS_ENGINE").as_deref() != Ok("v8") {
        return None;
    }
    let mut fonts = Fonts::system();
    let device = Device { width: 800.0, height: 600.0, scale: 1.0, dark: false };
    let mut page = Page::load(html.as_bytes(), Some("text/html; charset=utf-8"), Some(&Url::parse("https://a.test/").unwrap()), &MapLoader(HashMap::new()), &device);
    let source = ImageSource::default();
    page.set_media_source(source.clone());
    frames::begin(Some(&page));
    let js = page.run_scripts_live(&mut fonts)?;
    page.layout(&mut fonts);
    page.paint(&fonts);
    let mut tab = Tab { page, js, fonts, said: Vec::new(), bitmaps: HashMap::new(), source, asked: Vec::new() };
    tab.settle();
    Some(tab)
}

impl Tab {
    /// Does what the window does: timers, pictures, layout.
    fn settle(&mut self) {
        let mut quiet = 0;
        let end = Instant::now() + Duration::from_secs(8);
        while quiet < 5 && Instant::now() < end {
            quiet += 1;
            let (page, js) = (&mut self.page, &mut self.js);
            page.live(&mut self.fonts, &mut |_| (), |doc| js.run_due_timers(doc, Instant::now() + Duration::from_millis(1)));
            for r in self.page.image_requests(0.0) {
                self.asked.push(r.url.to_string());
                let blob = self.source.blobs.lock().unwrap().get(r.url.as_str()).map(|b| b.to_vec());
                let size = blob.or_else(|| data_url(r.url.as_str())).and_then(|b| nexus_image::probe(&b));
                let probe = size.map_or(Probe::Broken, |(_, width, height)| Probe::Ready { width, height });
                self.page.image_probed(&r.key, probe);
                quiet = 0;
            }
            let loaded = self.page.take_loaded_images();
            let (page, js) = (&mut self.page, &mut self.js);
            page.live(&mut self.fonts, &mut |_| (), |doc| {
                for (n, ok) in loaded {
                    js.dispatch(doc, Some(n), if ok { "load" } else { "error" }, false, "Event", &[]);
                }
            });
            let said = self.js.take_console();
            if !said.is_empty() || self.js.take_dirty() {
                quiet = 0;
            }
            self.said.extend(said);
            let known = &self.bitmaps;
            let (new, relayout) = self.page.canvas_frames(&|k| known.contains_key(k), true);
            self.bitmaps.extend(new);
            if relayout || self.page.boxes.is_none() {
                self.page.restyle();
                self.page.layout(&mut self.fonts);
                self.page.paint(&self.fonts);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn run(&mut self, code: &str) {
        let (page, js) = (&mut self.page, &mut self.js);
        page.live(&mut self.fonts, &mut |_| (), |doc| js.run(doc, code)).unwrap();
        self.settle();
    }

    fn said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.said)
    }
}

#[test]
fn drawings_look_like_those_of_chrome() {
    let page = format!(
        "<!doctype html><body><script>{}{}done().then(o=>{{for(const k in CHROME){{const d=differs(CHROME[k],o[k]);if(d)console.log(k+': '+d)}}console.log('all '+Object.keys(o).length)}})</script>",
        include_str!("canvas/cases.js"),
        include_str!("canvas/chrome.js")
    );
    let Some(mut tab) = open(&page) else { return };
    assert_eq!(tab.said(), ["all 53"]);
}

#[test]
fn text_is_measured_and_drawn_where_it_is_asked_for() {
    let Some(mut tab) = open(
        "<body><script>const c=document.createElement('canvas').getContext('2d');c.font='40px sans-serif';
        const w=c.measureText('Hxg'),near=(a,b)=>Math.abs(a-b)<=1;
        console.log(near(w.width,c.measureText('H').width+c.measureText('x').width+c.measureText('g').width),w.actualBoundingBoxAscent>25,w.actualBoundingBoxDescent>4,w.fontBoundingBoxAscent>30);
        c.fillText('H',50,100);const d=c.getImageData(0,0,300,150).data;let x0=300,x1=0,y0=150,y1=0;
        for(let y=0;y<150;y++)for(let x=0;x<300;x++)if(d[(y*300+x)*4+3]>40){x0=Math.min(x0,x);x1=Math.max(x1,x);y0=Math.min(y0,y);y1=Math.max(y1,y)}
        const h=c.measureText('H');console.log(near(50-h.actualBoundingBoxLeft,x0),near(50+h.actualBoundingBoxRight,x1+1),near(100-h.actualBoundingBoxAscent,y0),y1);
        c.textAlign='right';c.textBaseline='top';const r=c.measureText('H');console.log(near(r.actualBoundingBoxLeft+h.actualBoundingBoxLeft*-1,h.width)||r.actualBoundingBoxLeft>10,r.actualBoundingBoxAscent<=0);
        console.log(document.createElement('canvas').getContext('2d').measureText('').width)</script>",
    ) else {
        return;
    };
    assert_eq!(tab.said(), ["true true true true", "true true true 99", "true true", "0"]);
}

#[test]
fn a_canvas_shows_on_the_page_and_again_when_it_changes() {
    let Some(mut tab) = open("<body style='margin:0'><canvas id=c width=20 height=10 style='width:40px'></canvas><script>const x=document.getElementById('c').getContext('2d');x.fillStyle='red';x.fillRect(0,0,20,10)</script>") else {
        return;
    };
    let dump = tab.page.display.as_ref().unwrap().dump(&tab.fonts);
    let line = dump.lines().find(|l| l.contains("canvas:")).unwrap_or_else(|| panic!("no picture of the canvas in {dump}")).to_owned();
    assert!(line.contains("40") && line.contains("20"), "{line}");
    let pixel = |tab: &Tab| tab.bitmaps.values().next().unwrap().data()[..4].to_vec();
    assert_eq!((tab.bitmaps.len(), pixel(&tab)), (1, vec![255, 0, 0, 255]));
    assert!(!tab.page.canvas_changed());
    let layouts = tab.page.layout_count;
    tab.run("x.fillStyle='blue';x.fillRect(0,0,20,10)");
    assert_eq!((pixel(&tab), tab.page.layout_count), (vec![0, 0, 255, 255], layouts));
    // What the window dropped it gets again.
    tab.bitmaps.clear();
    tab.settle();
    assert_eq!(pixel(&tab), [0, 0, 255, 255]);
}

const DOT: &str = "data:image/gif;base64,R0lGODlhAQABAIAAAAUEBAAAACwAAAAAAQABAAACAkQBADs=";

#[test]
fn pictures_outside_of_the_document_load() {
    let Some(mut tab) = open("<body>") else { return };
    tab.run(&format!(
        "var a=new Image();a.onload=()=>console.log('load',a.complete,a.naturalWidth,a.width);a.onerror=()=>console.log('error');a.src='{DOT}';console.log(a.complete);
         var b=new Image();b.onload=()=>console.log('b loaded');b.onerror=()=>console.log('b failed',b.complete,b.naturalWidth);b.src='https://a.test/none.png'"
    ));
    let mut said = tab.said();
    said.sort();
    assert_eq!(said, ["b failed true 0", "false", "load true 1 1"]);
    assert!(tab.asked.contains(&"https://a.test/none.png".to_owned()), "{:?}", tab.asked);
}

#[test]
fn a_canvas_with_a_foreign_picture_cannot_be_read() {
    let Some(mut tab) = open("<body>") else { return };
    // The picture is there, but it is not from `a.test`.
    let png = "c.getContext('2d').fillRect(0,0,2,2)";
    tab.run(&format!("var c=document.createElement('canvas');c.width=c.height=2;{png};c.toBlob(b=>b.arrayBuffer().then(b=>console.log([...new Uint8Array(b)].join())))"));
    let bytes: Vec<u8> = tab.said()[0].split(',').map(|b| b.parse().unwrap()).collect();
    let packed = Arc::new(std::sync::Mutex::new(nexus_image::PackedCache::new(1 << 20)));
    for url in ["https://b.test/x.png", "https://a.test/x.png"] {
        packed.lock().unwrap().insert(Arc::from(url), Arc::from(&bytes[..]));
    }
    tab.page.set_media_source(ImageSource { packed: Some(packed), ..tab.source.clone() });
    let draw = |url: &str| {
        format!(
            "{{const i=document.createElement('img');i.setAttribute('src','{url}');i.__imgSrc='{url}';const c=document.createElement('canvas').getContext('2d');c.drawImage(i,0,0);
             const t=f=>{{try{{f();return 'ok'}}catch(e){{return e.name}}}};console.log(t(()=>c.getImageData(0,0,1,1)),t(()=>c.canvas.toDataURL()),t(()=>document.createElement('canvas').getContext('2d').drawImage(c.canvas,0,0)))}}"
        )
    };
    tab.run(&draw("https://b.test/x.png"));
    tab.run(&draw("https://a.test/x.png"));
    assert_eq!(tab.said(), ["SecurityError SecurityError ok", "ok ok ok"]);
}

/// The window does not wait for a canvas that is still drawn on: it gets it when it is done, or after a while.
#[test]
fn what_is_still_drawn_comes_later() {
    let Some(mut tab) = open("<canvas id=c width=600 height=600></canvas><script>var x=c.getContext('2d')</script>") else { return };
    // Long to draw, quick to say.
    tab.page.canvas_frames(&|_| true, true);
    let (page, js) = (&mut tab.page, &mut tab.js);
    let code = "for(let i=0;i<300;i++){x.beginPath();x.arc(300,300,290,0,7);x.fillStyle=i<299?'red':'rgb(0,0,255)';x.fill()}";
    page.live(&mut tab.fonts, &mut |_| (), |doc| js.run(doc, code)).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let bitmap = loop {
        assert!(Instant::now() < end);
        if let Some((_, b)) = page.canvas_frames(&|_| true, false).0.pop() {
            break b;
        }
        assert!(page.canvas_busy() || page.canvas_changed());
        std::thread::sleep(Duration::from_millis(1));
    };
    let at = (300 * 600 + 300) * 4;
    assert_eq!(&bitmap.data()[at..at + 4], [0, 0, 255, 255]);
    assert!(!page.canvas_busy() && !page.canvas_changed());
    // Whoever reads the pixels waits for them.
    let read = "x.fillStyle='lime';x.fillRect(0,0,600,600);console.log([...x.getImageData(5,5,1,1).data].join())";
    page.live(&mut tab.fonts, &mut |_| (), |doc| js.run(doc, read)).unwrap();
    assert_eq!(js.take_console(), ["0,255,0,255"]);
}

/// A canvas that is emptied need not be drawn first; one that was drawn on another before stays there.
#[test]
fn emptying_a_canvas_waits_for_nothing() {
    let Some(mut tab) = open("<canvas id=c width=900 height=900></canvas><canvas id=d width=900 height=900></canvas><script>var x=c.getContext('2d',{alpha:false}),y=d.getContext('2d')</script>") else { return };
    let (page, js) = (&mut tab.page, &mut tab.js);
    let mut run = |code: &str| {
        let t = Instant::now();
        page.live(&mut tab.fonts, &mut |_| (), |doc| js.run(doc, code)).unwrap();
        (t.elapsed(), js.take_console())
    };
    let long = "for(let i=0;i<1500;i++){x.beginPath();x.arc(450,450,440,0,7);x.fillStyle='rgb(0,0,'+(i%200+55)+')';x.fill()}x.font='30px serif';";
    let (drawn, said) = run(&format!("{long}console.log(x.getImageData(450,450,1,1).data.join())"));
    assert_eq!(said, ["0,0,154,255"]);
    let (emptied, said) = run(&format!("{long}c.width=20;console.log(c.width,x.font)"));
    assert_eq!(said, ["20 10px sans-serif"]);
    assert!(emptied < drawn / 2, "{emptied:?} of {drawn:?}");
    // Still without transparency, and as large as it is now.
    assert_eq!(run("x.fillRect(0,0,1,1);console.log(x.getImageData(5,5,1,1).data.join(),x.getImageData(25,5,1,1).data.join())").1, ["0,0,0,255 0,0,0,0"]);
    let copied = "c.width=900;x.fillStyle='red';x.fillRect(0,0,900,900);y.drawImage(c,0,0);x.fillStyle='lime';x.fillRect(0,0,900,900);y.fillRect(0,0,1,1);c.width=900;console.log(y.getImageData(5,5,1,1).data.join())";
    assert_eq!(run(copied).1, ["255,0,0,255"]);
}
