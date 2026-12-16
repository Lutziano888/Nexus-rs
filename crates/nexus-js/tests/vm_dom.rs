use nexus_dom::parse_html;
use nexus_js::VmScripting;

fn run(html: &str, script: &str) -> Vec<String> {
    let mut doc = parse_html(html);
    let mut js = VmScripting::new();
    js.set_location("https://example.com/a/b?x=1#h");
    if let Err(e) = js.run(&mut doc, script) {
        panic!("{e}");
    }
    js.finish_loading(&mut doc);
    js.take_console()
}

#[test]
fn queries_and_attributes() {
    let out = run(
        "<div id=a class='x y'><p>hi</p><p class=z>there</p></div>",
        "var a = document.getElementById('a'); console.log(a.tagName, a.className, a.children.length, document.querySelectorAll('p').length, document.querySelector('.z').textContent, a.getAttribute('id'), a.classList.contains('y'), location.hostname);",
    );
    assert_eq!(out, vec!["DIV x y 2 2 there a true example.com"]);
}

#[test]
fn mutation_and_html() {
    let out = run(
        "<ul id=l></ul>",
        "var l = document.getElementById('l'); for (var i = 0; i < 3; i++) { var li = document.createElement('li'); li.textContent = 'n' + i; li.setAttribute('data-i', i); l.appendChild(li); } console.log(l.innerHTML); l.removeChild(l.firstChild); l.innerHTML += '<li>x</li>'; console.log(l.children.length, l.lastChild.textContent);",
    );
    assert_eq!(out, vec!["<li data-i=\"0\">n0</li><li data-i=\"1\">n1</li><li data-i=\"2\">n2</li>", "3 x"]);
}

#[test]
fn events_bubble_and_timers_and_promises() {
    let out = run(
        "<div id=o><button id=b>go</button></div>",
        "var log = []; document.getElementById('o').addEventListener('click', function (e) { log.push('outer:' + e.target.id); }); var b = document.getElementById('b'); b.addEventListener('click', function (e) { log.push('inner'); }); b.dispatchEvent(new Event('click', { bubbles: true })); Promise.resolve(1).then(function (v) { log.push('p' + v); console.log(log.join()); }); document.addEventListener('DOMContentLoaded', function () { console.log('ready'); });",
    );
    assert_eq!(out, vec!["inner,outer:b,p1".to_string(), "ready".to_string()]);
}
