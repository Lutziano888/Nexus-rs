# Nexus M0–M1: Fundament (Workspace, Arena-DOM, Fenster, RAM-Messung) – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Der Workspace steht. HTML (auch kaputtes und nicht-UTF-8) wird in ein kompaktes eigenes Arena-DOM geparst. Ein Fenster öffnet eine lokale Datei und zeigt den RAM-Verbrauch. Das Werkzeug `nexus-shot` misst Parse-Zeit, Knotenzahl und RAM über einen echten Seiten-Korpus.

**Architecture:** html5ever liefert über einen eigenen `TreeSink` in ein `Document`, das alle Knoten in einem `Vec<Node>` hält und sie über `NodeId(NonZeroU32)` verlinkt (kein `Rc` pro Knoten). Den Zeichensatz erkennt `encoding_rs` vor dem Parsen. Plattformcode für die RAM-Messung liegt isoliert in `nexus-sys`.

**Tech Stack:** Rust 1.95, Edition 2024 · html5ever 0.40.1 (markup5ever 0.40.0, tendril 0.5) · encoding_rs 0.8.44 · winit 0.30.13 · softbuffer 0.4.8 · windows-sys 0.59 (nur `nexus-sys`)

**Spec:** `docs/superpowers/specs/2026-12-04-nexus-engine-design.md`

**Umfang dieses Plans:** Meilenstein M0 und der DOM-Teil von M1. Das UA-Stylesheet und `display:none` setzen einen CSS-Parser voraus und wandern deshalb in den Plan für M2. Jeder weitere Meilenstein bekommt einen eigenen Plan.

## Global Constraints

- Windows 11, Rust 1.95 stable; der Build läuft ohne CMake und ohne NASM.
- Nur stabile Crate-Versionen (keine beta, rc oder dev).
- Kein Servo, kein Skia, kein tokio, kein `markup5ever_rcdom`, kein Crate `selectors`.
- Release-Profil: `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = true`.
- Eine kaputte Seite führt nie zu einem Absturz (kein `unwrap` auf Eingabedaten).
- Keine Debug-Ausgaben auf stdout in Bibliotheks-Crates.
- Das alte Projekt `D:\ZMC\NexusRust-alt-CustomEngine` wird nur gelesen, nie verändert.

## Review Focus

1. **Seiten, die nicht in UTF-8 kodiert sind** (`<meta charset="iso-8859-1">`, Windows-1252 ohne Angabe): Umlaute müssen richtig ankommen. Getestet in Task 3.
2. **Extrem tief verschachteltes HTML** (100 000 verschachtelte `<div>`): Weder Parsen noch `dump` noch `Drop` dürfen einen Stack-Overflow auslösen. Getestet in Task 2.
3. **Leere Eingabe `""`:** Ergebnis ist ein Dokument mit `html`, `head` und `body`, kein Absturz. Getestet in Task 2.
4. **`nexus-shot` mit fehlender Datei oder Binärdaten:** verständliche Fehlermeldung, Exit-Code 1, kein Panic. Getestet in Task 5.
5. **Fenster minimieren** (Größe 0 × 0): `softbuffer` verlangt `NonZeroU32` und darf deshalb nicht paniken; die Größe 0 wird übersprungen. Manueller Check in Task 6.

---

## Dateistruktur

```
Nexus-rs/
  Cargo.toml                      Workspace + Release-Profil
  .gitignore                      target/, corpus/*/index.html bleibt versioniert
  crates/nexus-dom/
    Cargo.toml
    src/lib.rs                    Re-Exports, parse_html, decode_html
    src/arena.rs                  NodeId, Node, NodeData, ElementData, Document + Baum-Operationen
    src/sink.rs                   TreeSink-Implementierung (DomSink)
    src/charset.rs                Zeichensatz-Erkennung
    src/dump.rs                   Document::dump (iterativ)
    tests/arena.rs  tests/parse.rs  tests/charset.rs
  crates/nexus-sys/
    src/lib.rs                    working_set_bytes()
    tests/mem.rs
  apps/nexus-shot/
    src/main.rs                   CLI: Datei laden, parsen, Statistik/Dump ausgeben
    tests/cli.rs
  apps/nexus/
    src/main.rs                   winit-Fenster, Datei öffnen, RAM im Titel
  corpus/
    fetch.ps1                     lädt rohes Server-HTML der 5 Korpus-Seiten
    <name>/index.html
    BASELINE.md                   Messwerte aus nexus-shot
```

---

### Task 1: Workspace und Arena-DOM

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `crates/nexus-dom/Cargo.toml`, `crates/nexus-dom/src/lib.rs`, `crates/nexus-dom/src/arena.rs`
- Test: `crates/nexus-dom/tests/arena.rs`

**Interfaces:**
- Produces (in `nexus_dom`, re-exportiert aus `arena`):
  - `pub struct NodeId(NonZeroU32)`: `Copy, Eq, Hash, Debug`. Index im Vec + 1, sodass `Option<NodeId>` 4 Byte hat.
  - `pub enum NodeData { Document, Doctype { name: StrTendril }, Element(Box<ElementData>), Text(StrTendril), Comment(StrTendril) }`
  - `pub struct ElementData { pub name: QualName, pub attrs: Vec<Attribute>, pub template_contents: Option<NodeId> }`
  - `pub struct Node { pub data: NodeData, pub parent: Option<NodeId>, pub first_child: Option<NodeId>, pub last_child: Option<NodeId>, pub prev_sibling: Option<NodeId>, pub next_sibling: Option<NodeId> }`
  - `pub struct Document { pub quirks_mode: QuirksMode, /* nodes: Vec<Node> privat */ }`
  - `impl Document`:
    - `new() -> Self`: legt den Wurzelknoten `NodeData::Document` an
    - `root() -> NodeId`
    - `node(&self, NodeId) -> &Node`
    - `create(&mut self, NodeData) -> NodeId`
    - `append(&mut self, parent: NodeId, child: NodeId)`: hängt `child` vorher ab, falls es schon einen Elternknoten hat
    - `insert_before(&mut self, sibling: NodeId, new: NodeId)`
    - `detach(&mut self, NodeId)`
    - `children(&self, NodeId) -> impl Iterator<Item = NodeId> + '_`
    - `len(&self) -> usize`
    - `element(&self, NodeId) -> Option<&ElementData>`
    - `local_name(&self, NodeId) -> Option<&str>`
    - `attr(&self, NodeId, name: &str) -> Option<&str>`
    - `find_first(&self, local_name: &str) -> Option<NodeId>`: Pre-Order, iterativ
    - `text_content(&self, NodeId) -> String`: iterativ
  - Re-Exports aus `nexus_dom`: `QualName`, `LocalName`, `Attribute`, `StrTendril`, `QuirksMode`, `ns`, `local_name` (aus `html5ever`).

- [ ] **Step 1: Git-Repo und Workspace anlegen**

`git init` in `D:\ZMC\Nexus-rs`. Die Root-`Cargo.toml` enthält `[workspace]` mit `members = ["crates/*", "apps/*"]`, `resolver = "3"`, `[workspace.package] edition = "2024"`, `[workspace.dependencies]` mit den Versionen aus dem Tech Stack und `[profile.release]` mit den Werten aus den Global Constraints. In `.gitignore` steht `/target`. `nexus-dom` hängt von `html5ever` und `encoding_rs` ab.

- [ ] **Step 2: Failing tests schreiben** (`tests/arena.rs`)

```rust
use nexus_dom::*;
fn el(doc: &mut Document, name: &str) -> NodeId {
    doc.create(NodeData::Element(Box::new(ElementData {
        name: QualName::new(None, ns!(html), LocalName::from(name)),
        attrs: vec![], template_contents: None })))
}
fn names(doc: &Document, p: NodeId) -> Vec<String> {
    doc.children(p).map(|c| doc.local_name(c).unwrap_or("#text").to_string()).collect()
}

#[test] fn append_keeps_order() { /* root ← a, b, c */ assert_eq!(names(&d, d.root()), ["a","b","c"]); }
#[test] fn insert_before_first_and_middle() { /* a,c; insert b vor c; z vor a */ assert_eq!(names(..), ["z","a","b","c"]); }
#[test] fn detach_relinks_siblings() { /* a,b,c; detach b */ assert_eq!(names(..), ["a","c"]); assert!(d.node(b).parent.is_none()); }
#[test] fn append_moves_existing_child() { /* p1←x; append(p2,x) */ assert_eq!(d.children(p1).count(), 0); assert_eq!(d.node(x).parent, Some(p2)); }
#[test] fn text_content_concatenates_descendants() { /* div ← "a", span ← "b" */ assert_eq!(d.text_content(div), "ab"); }
#[test] fn node_is_compact() { assert!(std::mem::size_of::<Node>() <= 48); assert_eq!(std::mem::size_of::<Option<NodeId>>(), 4); }
```

- [ ] **Step 3: Test laufen lassen, er muss fehlschlagen**

Run: `cargo test -p nexus-dom --test arena`
Expected: Kompilierfehler, weil `Document` usw. noch fehlen.

- [ ] **Step 4: `arena.rs` implementieren.** Die Links werden über `fn node_mut(&mut self, NodeId) -> &mut Node` (privat) gesetzt. `children` läuft über `first_child` und `next_sibling`. `text_content` und `find_first` arbeiten mit einem expliziten Stack (keine Rekursion, siehe Review Focus 2).

- [ ] **Step 5: Tests laufen lassen**

Run: `cargo test -p nexus-dom --test arena`
Expected: 6 passed

- [ ] **Step 6: Commit**

```
git add -A && git commit -m "feat(dom): workspace and compact arena DOM"
```

---

### Task 2: HTML parsen über eigenen TreeSink, Dump

**Files:**
- Create: `crates/nexus-dom/src/sink.rs`, `crates/nexus-dom/src/dump.rs`
- Modify: `crates/nexus-dom/src/lib.rs`
- Test: `crates/nexus-dom/tests/parse.rs`

**Interfaces:**
- Consumes: `Document` und die Baum-Operationen aus Task 1.
- Produces:
  - `pub fn parse_html(html: &str) -> Document`
  - `impl Document { pub fn dump(&self) -> String }`. Format: eine Zeile pro Knoten, 2 Leerzeichen Einrückung pro Tiefe, Wurzel ohne Einrückung:
    - `#document`
    - `<!DOCTYPE html>`
    - `<p class="a" id="b">` (Attribute in Quell-Reihenfolge)
    - `"text"` (`\n` wird als `\n` escaped)
    - `<!-- c -->`
  - Kein abschließender Zeilenumbruch nach der letzten Zeile.

- [ ] **Step 1: Failing tests schreiben** (`tests/parse.rs`)

```rust
use nexus_dom::*;
#[test] fn parses_simple_document() {
    let d = parse_html("<!DOCTYPE html><html><head><title>T</title></head><body><p class=\"a\">Hi</p></body></html>");
    assert_eq!(d.dump(), "#document\n  <!DOCTYPE html>\n  <html>\n    <head>\n      <title>\n        \"T\"\n    <body>\n      <p class=\"a\">\n        \"Hi\"");
}
#[test] fn empty_input_gives_html_head_body() {
    assert_eq!(parse_html("").dump(), "#document\n  <html>\n    <head>\n    <body>");
}
#[test] fn implied_end_tags() { let d = parse_html("<p>a<p>b"); assert_eq!(body_children(&d), ["p","p"]); }
#[test] fn adjacent_text_is_merged() { let d = parse_html("<b>x</b>a&amp;b"); assert_eq!(body_children(&d), ["b","#text"]); let body = d.find_first("body").unwrap(); assert_eq!(d.text_content(body), "xa&b"); }
#[test] fn table_text_is_foster_parented() { let d = parse_html("<table>x<tr><td>y</td></tr></table>"); assert_eq!(body_children(&d), ["#text","table"]); let t = d.find_first("table").unwrap(); assert_eq!(d.text_content(t), "y"); }
#[test] fn template_content_is_kept() { let d = parse_html("<template><p>t</p></template>"); let t = d.find_first("template").unwrap(); let c = d.element(t).unwrap().template_contents.unwrap(); assert_eq!(d.text_content(c), "t"); }
#[test] fn quirks_mode_without_doctype() { assert_eq!(parse_html("<p>x").quirks_mode, QuirksMode::Quirks); }
#[test] fn deep_nesting_does_not_overflow() {
    let html = "<div>".repeat(100_000);
    let d = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || { let d = parse_html(&html); let _ = d.dump(); d.len() }).unwrap().join().unwrap();
    assert!(d > 1000);
}
```

`body_children` ist eine Test-Hilfsfunktion: Sie gibt die `local_name`s der Kinder von `find_first("body")` zurück.

- [ ] **Step 2: Test laufen lassen, er muss fehlschlagen**

Run: `cargo test -p nexus-dom --test parse`
Expected: Kompilierfehler, `parse_html` fehlt.

- [ ] **Step 3: `DomSink` in `sink.rs` implementieren**

Die API ist gegen markup5ever 0.40.0 geprüft:
- `struct DomSink { doc: RefCell<Document> }`, `impl TreeSink for DomSink` mit `type Handle = NodeId`, `type Output = Document`, `type ElemName<'a> = Ref<'a, QualName>`.
- `elem_name` liefert `Ref::map(self.doc.borrow(), |d| &d.element(*h).expect("elem_name on non-element").name)`. Hier ist `expect` erlaubt: html5ever ruft das nur für Elemente auf, ein Fehlschlag wäre also ein Programmierfehler.
- `create_element`: Wenn `flags.template` gesetzt ist, wird zusätzlich ein `NodeData::Document`-Fragment-Knoten als `template_contents` angelegt.
- `append` und `append_before_sibling` mit `NodeOrText::AppendText`: Ist das letzte Kind (bzw. das vorherige Geschwister) ein `Text`, wird der Text **angehängt** statt ein neuer Knoten angelegt.
- `append_based_on_parent_node`: Hat `element` einen Elternknoten, verhält es sich wie `append_before_sibling(element, child)`, sonst wie `append(prev_element, child)`.
- `parse_error` ignoriert den Fehler. `set_quirks_mode` schreibt `doc.quirks_mode`. `get_template_contents` liefert `template_contents.unwrap()` (nur für Templates aufgerufen).
- `remove_from_parent` ruft `detach` auf. `reparent_children` hängt alle Kinder der Reihe nach um.
- `add_attrs_if_missing` vergleicht `attr.name`.
- `parse_html(html)` läuft über `html5ever::parse_document(DomSink::default(), Default::default()).one(html)` (`one` kommt aus `tendril::TendrilSink`).

- [ ] **Step 4: `dump.rs` implementieren**

Iterativ mit einem Stack aus `(NodeId, depth)`: Die Kinder kommen in umgekehrter Reihenfolge auf den Stack, sodass sie in der richtigen Reihenfolge herauskommen.

- [ ] **Step 5: `Drop` absichern**

`Document` besteht aus einem `Vec<Node>` ohne rekursive Besitzverhältnisse. Der Test `deep_nesting_does_not_overflow` beweist, dass `Drop` mit 256 KB Stack durchläuft.

- [ ] **Step 6: Tests laufen lassen**

Run: `cargo test -p nexus-dom`
Expected: alle Tests aus `arena` und `parse` bestehen (14 passed)

- [ ] **Step 7: Commit**

```
git add -A && git commit -m "feat(dom): html5ever TreeSink into arena DOM, iterative dump"
```

---

### Task 3: Zeichensatz-Erkennung

**Files:**
- Create: `crates/nexus-dom/src/charset.rs`
- Modify: `crates/nexus-dom/src/lib.rs`
- Test: `crates/nexus-dom/tests/charset.rs`

**Interfaces:**
- Produces:
  - `pub struct Decoded { pub text: String, pub encoding: &'static encoding_rs::Encoding }`
  - `pub fn decode_html(bytes: &[u8], content_type: Option<&str>) -> Decoded`
  - `pub fn parse_html_bytes(bytes: &[u8], content_type: Option<&str>) -> Document`, entspricht `parse_html(&decode_html(..).text)`

**Reihenfolge der Erkennung** (meine Entscheidung, angelehnt an die HTML-Spezifikation):
1. BOM, über `Encoding::for_bom`
2. `charset=` im Content-Type-Header (Anführungszeichen erlaubt, `Encoding::for_label`)
3. Prescan der ersten 1024 Bytes: Groß- und Kleinschreibung egal, gesucht wird nach `<meta`, dann `charset=` im Tag (als Attribut `charset` oder im `content` von `http-equiv`). UTF-16-Labels aus `<meta>` werden als UTF-8 behandelt.
4. Fallback: Sind die Bytes gültiges UTF-8, dann UTF-8, sonst `WINDOWS_1252`.

Dekodiert wird mit `encoding.decode_with_bom_removal`. Ungültige Bytes werden zu U+FFFD und führen nicht zu einem Fehler.

- [ ] **Step 1: Failing tests schreiben** (`tests/charset.rs`)

```rust
use nexus_dom::*;
#[test] fn utf8_bom() { let d = decode_html(b"\xEF\xBB\xBF<p>\xC3\xA4", None); assert_eq!(d.encoding, encoding_rs::UTF_8); assert_eq!(d.text, "<p>ä"); }
#[test] fn utf16le_bom() { let d = decode_html(b"\xFF\xFE<\x00p\x00>\x00", None); assert_eq!(d.encoding, encoding_rs::UTF_16LE); assert_eq!(d.text, "<p>"); }
#[test] fn header_wins_over_meta() { let d = decode_html(b"<meta charset=utf-8>\xE4", Some("text/html; charset=\"ISO-8859-1\"")); assert_eq!(d.text.chars().last(), Some('ä')); }
#[test] fn meta_charset_latin1() { let d = decode_html(b"<html><head><meta charset=\"iso-8859-1\"></head><body>Enzyklop\xE4die", None); assert!(d.text.ends_with("Enzyklopädie")); }
#[test] fn meta_http_equiv() { let d = decode_html(b"<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=windows-1252\">\x80", None); assert!(d.text.ends_with('€')); }
#[test] fn meta_utf16_label_means_utf8() { let d = decode_html("<meta charset=utf-16>ä".as_bytes(), None); assert_eq!(d.encoding, encoding_rs::UTF_8); }
#[test] fn fallback_invalid_utf8_is_1252() { let d = decode_html(b"caf\xE9", None); assert_eq!(d.text, "café"); }
#[test] fn fallback_valid_utf8() { assert_eq!(decode_html("ü".as_bytes(), None).encoding, encoding_rs::UTF_8); }
```

- [ ] **Step 2: Test laufen lassen, er muss fehlschlagen**

Run: `cargo test -p nexus-dom --test charset`
Expected: Kompilierfehler, `decode_html` fehlt.

- [ ] **Step 3: `charset.rs` gemäß der Reihenfolge oben implementieren**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-dom`
Expected: alle Tests bestehen (22 passed)

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(dom): charset detection (BOM, header, meta prescan, fallback)"
```

---

### Task 4: RAM-Messung (`nexus-sys`)

**Files:**
- Create: `crates/nexus-sys/Cargo.toml`, `crates/nexus-sys/src/lib.rs`
- Test: `crates/nexus-sys/tests/mem.rs`

**Interfaces:**
- Produces: `pub fn working_set_bytes() -> Option<u64>`. Unter Windows kommt der Wert aus `K32GetProcessMemoryInfo(GetCurrentProcess(), …)` mit dem Feld `WorkingSetSize`. Auf anderen Plattformen ist das Ergebnis `None` (`#[cfg(not(windows))]`). Die Abhängigkeit `windows-sys 0.59` mit den Features `Win32_System_ProcessStatus`, `Win32_System_Threading` und `Win32_Foundation` gibt es nur unter `[target.'cfg(windows)'.dependencies]`.

- [ ] **Step 1: Failing test schreiben**

```rust
#[cfg(windows)] #[test] fn working_set_grows_after_touching_memory() {
    let before = nexus_sys::working_set_bytes().unwrap();
    assert!(before > 1_000_000);
    let v = vec![1u8; 64 * 1024 * 1024];            // 64 MB, beschrieben → im Working Set
    let after = nexus_sys::working_set_bytes().unwrap();
    assert!(after >= before + 50 * 1024 * 1024, "before={before} after={after}");
    std::hint::black_box(&v);
}
```

- [ ] **Step 2: Test laufen lassen, er muss fehlschlagen**

Run: `cargo test -p nexus-sys`
Expected: Kompilierfehler.

- [ ] **Step 3: `working_set_bytes` implementieren.** Ein `unsafe`-Block, `cb` = `size_of::<PROCESS_MEMORY_COUNTERS>()`. Liefert der Aufruf 0 (Fehler), ist das Ergebnis `None`.

- [ ] **Step 4: Test laufen lassen**

Run: `cargo test -p nexus-sys`
Expected: 1 passed

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(sys): process working-set readout"
```

---

### Task 5: `nexus-shot` CLI

**Files:**
- Create: `apps/nexus-shot/Cargo.toml`, `apps/nexus-shot/src/main.rs`
- Test: `apps/nexus-shot/tests/cli.rs`

**Interfaces:**
- Consumes: `nexus_dom::parse_html_bytes`, `Document::{len, dump}`, `nexus_sys::working_set_bytes`.
- Produces (für spätere Pläne, die PNG-Ausgabe kommt in M4): CLI `nexus-shot <datei> [--dump]`.
  - Ausgabe ohne `--dump`: genau eine Zeile `nodes=<n> parse_ms=<f.1> ram_mb=<f.1> encoding=<name>`. `parse_ms` umfasst Dekodieren und Parsen. `ram_mb` ist das Working Set nach dem Parsen in MiB.
  - Mit `--dump` erscheint zuerst `Document::dump()`, danach die Statistikzeile.
  - Fehler: `error: <grund>` auf stderr, Exit-Code 1. Argumente werden von Hand geparst, ohne clap.
  - Ist die Datei mehr als 30 % NUL-Bytes in den ersten 8 KiB, gilt sie als Binärdatei und führt zu `error: not an HTML/text file`.

- [ ] **Step 1: Failing tests schreiben** (`tests/cli.rs`, ruft `env!("CARGO_BIN_EXE_nexus-shot")` über `std::process::Command` auf; Fixtures werden in `std::env::temp_dir()` geschrieben)

```rust
#[test] fn prints_stats_line() { /* Datei "<p>hi" */ let out = run(&[path]); assert!(out.status.success()); let s = stdout(&out); assert!(s.starts_with("nodes=")); assert!(s.contains(" parse_ms=") && s.contains(" ram_mb=") && s.contains(" encoding=UTF-8")); }
#[test] fn dump_flag_prints_tree_first() { let s = stdout(&run(&[path, "--dump"])); assert!(s.starts_with("#document\n")); assert!(s.contains("\"hi\"")); }
#[test] fn missing_file_is_error() { let out = run(&["C:/does/not/exist.html"]); assert_eq!(out.status.code(), Some(1)); assert!(stderr(&out).starts_with("error: ")); }
#[test] fn binary_file_is_error() { /* 16 KiB Nullbytes */ assert_eq!(run(&[bin]).status.code(), Some(1)); }
#[test] fn no_args_prints_usage() { let out = run(&[]); assert_eq!(out.status.code(), Some(1)); assert!(stderr(&out).contains("usage: nexus-shot")); }
```

- [ ] **Step 2: Test laufen lassen, er muss fehlschlagen**

Run: `cargo test -p nexus-shot`
Expected: FAIL (Binary fehlt bzw. Ausgabe falsch)

- [ ] **Step 3: `main.rs` implementieren.** Zeitmessung mit `std::time::Instant`.

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-shot`
Expected: 5 passed

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(shot): nexus-shot CLI with parse stats and DOM dump"
```

---

### Task 6: Fenster-App `nexus`

**Files:**
- Create: `apps/nexus/Cargo.toml`, `apps/nexus/src/main.rs`

**Interfaces:**
- Consumes: `nexus_dom::parse_html_bytes`, `Document::len`, `nexus_sys::working_set_bytes`.
- Produces: `nexus [datei]`. Ein winit-0.30-Fenster (`ApplicationHandler`) mit 1280 × 800 logischen Pixeln, weiß gefüllt über `softbuffer` (`Context` und `Surface` auf einem `Rc<Window>`, Puffer als `u32` `0x00FFFFFF`). Der Titel lautet `Nexus — <dateiname> — <n> Knoten — RAM <x.y> MB`, ohne Datei `Nexus — RAM <x.y> MB`. Er wird über `ControlFlow::WaitUntil(now + 1 s)` jede Sekunde aktualisiert. Text im Fenster selbst kommt erst mit M4. Bis dahin zeigt die Titelleiste den RAM, das ist meine Entscheidung.
- Ladefehler: Der Titel zeigt `Nexus — Fehler: <grund>`, es gibt keinen Panic.

- [ ] **Step 1: `main.rs` implementieren.** Bei `WindowEvent::Resized` mit Breite oder Höhe 0 wird nicht neu gezeichnet und `surface.resize` nicht aufgerufen (Review Focus 5). `CloseRequested` beendet die Event-Loop.

- [ ] **Step 2: Bauen**

Run: `cargo build -p nexus`
Expected: Erfolg, keine Warnungen.

- [ ] **Step 3: Manueller Check**

Run: `cargo run -p nexus --release -- corpus/blog/index.html`. Die Datei kommt aus Task 7. Falls noch nicht vorhanden, eine beliebige `.html` verwenden.

Expected: Ein weißes Fenster erscheint. Der Titel zeigt die Knotenzahl und den RAM-Wert, und der RAM-Wert aktualisiert sich. Minimieren und Wiederherstellen ohne Absturz. Fenster vergrößern und verkleinern ohne Absturz, die Fläche bleibt weiß. Schließen beendet den Prozess.

- [ ] **Step 4: Commit**

```
git add -A && git commit -m "feat(app): window with file loading and RAM readout in title"
```

---

### Task 7: Korpus und Baseline

**Files:**
- Create: `corpus/fetch.ps1`, `corpus/<name>/index.html` (5×), `corpus/BASELINE.md`

**Interfaces:**
- Consumes: `nexus-shot` aus Task 5.
- Produces: den Korpus, auf den alle späteren Meilensteine aufbauen. CSS, Bilder und Chrome-Referenzbilder kommen erst im Plan für M4, weil sie vorher nicht gebraucht werden.

| Name | URL |
|---|---|
| `wikipedia` | https://de.wikipedia.org/wiki/Rust_(Programmiersprache) |
| `hackernews` | https://news.ycombinator.com/ |
| `mdn` | https://developer.mozilla.org/de/docs/Web/CSS/display |
| `blog` | https://blog.rust-lang.org/ |
| `news` | https://www.tagesschau.de/ |

- [ ] **Step 1: `fetch.ps1` schreiben.** Das Skript lädt jede URL mit `Invoke-WebRequest -UseBasicParsing` und speichert die **rohen Bytes** (`.RawContentStream`, nicht `.Content`, damit kein Umkodieren stattfindet) nach `corpus/<name>/index.html`. Der `Content-Type` wird nach `corpus/<name>/content-type.txt` geschrieben.

- [ ] **Step 2: Ausführen**

Run: `powershell -ExecutionPolicy Bypass -File corpus/fetch.ps1`
Expected: 5 Ordner, jede `index.html` größer als 10 KB.

- [ ] **Step 3: Baseline messen**

Run: `cargo build -p nexus-shot --release`, danach für jede Seite `target/release/nexus-shot corpus/<name>/index.html`.

Expected: Fünf Statistikzeilen, kein Fehler. Bei `encoding=` steht überall `UTF-8`, `nodes` ist größer als 500 und `parse_ms` kleiner als 100.

- [ ] **Step 4: `BASELINE.md` schreiben.** Eine Tabelle mit Name, `nodes`, `parse_ms`, `ram_mb` und dem Datum 2026-12-04, dazu der Hinweis „Messung: Release-Build, M1, nur Parsen“.

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "test(corpus): five-page corpus with M1 parse baseline"
```

---

## Abnahme für M0–M1

- `cargo test --workspace` ist grün. `cargo build --workspace --release` läuft ohne Warnungen.
- Alle fünf Korpus-Seiten parsen fehlerfrei. Die Werte stehen in `BASELINE.md`.
- Das Fenster öffnet eine Korpus-Seite und zeigt die Knotenzahl und den RAM-Wert.
