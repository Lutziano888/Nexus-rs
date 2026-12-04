# Nexus – eigene Browser-Engine in Rust · Design

Stand: 2026-12-04 · Status: Entwurf, wartet auf Freigabe

## 1. Absicht und Warum

Nexus wird eine **eigene Browser-Engine** in Rust. Der Nutzer hat schon ein älteres Projekt
(`D:\ZMC\NexusRust-alt-CustomEngine`). Das hat nicht funktioniert: **keine Website sah gut aus.**

Der Hauptgrund dafür war technisch. Das alte Layout lief über `taffy`. Taffy kann nur Boxen
anordnen (Flexbox, Grid). Fließtext kann es nicht: Zeilenumbruch, Wörter gemischt mit Links und
Fettschrift, Text um Bilder. Genau daraus bestehen aber die meisten Webseiten. Dazu kamen Skia
und ein voller tokio, die viel RAM brauchten, zwei Boa-Versionen gleichzeitig und ein zweiter
Programmzweig, der einfach Servo einbettet.

Ziele des Nutzers, in seinen Worten: **RAM-sparend, performant, viele Websites laden, komplett
eigene Engine.**

## 2. Ziele, Nicht-Ziele, Anti-Ziele

**Ziele**
- Echte Seiten sehen erkennbar richtig aus. Gemessen wird das am Test-Korpus in §6.
- Wenig RAM: deutlich unter Chrome pro Seite, mit festem Budget (§6).
- Schnell: kurze Zeit bis zum ersten Bild, flüssiges Scrollen.
- Der **Kern gehört dem Nutzer** und ist selbst geschrieben: DOM, Selektor-Matching, Kaskade,
  berechnete Stile, Layout, Display-Liste und Zeichnen.

**Nicht-Ziele (vorerst)**
- Vollständige Kompatibilität mit Chrome.
- Eine eigene JavaScript-Engine, ein eigener TLS-Stack, ein eigener HTML-Tokenizer.
- Video und Audio, WebGL, Erweiterungen, Mehrprozess-Sandbox, Tabs.
- Paralleles Styling und Layout. Das kommt erst später, wenn Messungen es rechtfertigen.

**Anti-Ziele.** Das wäre ein Fehlschlag, selbst wenn es technisch läuft:
- Servo, WebView, Chromium oder Skia als Unterbau. Dann wäre es nicht mehr die eigene Engine.
- Ein Layout, das nur Boxen kann und keinen Fließtext.
- RAM wie im alten Projekt: schwere Laufzeitumgebung, rohe Bilder in voller Auflösung, unbegrenzte
  Caches.
- Konsolen-Spam mit Debug-Ausgaben als Ersatz für Werkzeuge.

## 3. Rahmenbedingungen

- Windows 11, Rust 1.95 (stable). Der Build muss ohne zusätzliche Werkzeuge gehen, also ohne
  CMake und ohne NASM.
- Nur Crates in stabilen Versionen, keine Betas oder RCs. Die genauen Versionsnummern legt der
  Plan fest.
- Das alte Projekt dient **nur als Nachschlagewerk**. Code wird nicht übernommen, weil dessen
  `network_fetch` auf reqwest und tokio baut und damit dem RAM-Ziel widerspricht.

## 4. Gewählter Ansatz und Alternativen

| Ansatz | Bewertung |
|---|---|
| A) Altes Projekt weiterbauen | Verworfen. Der Kern (taffy-Layout, Skia, Stile) hätte ohnehin ersetzt werden müssen. Das wäre eine Neuschreibung mit Altlasten. |
| **B) Neu: Kern selbst geschrieben, kleine Hilfs-Crates für standardisierten Kleinkram** | **Gewählt.** Selbst geschrieben wird dort, wo eine Engine sich unterscheidet und wo RAM und Geschwindigkeit entschieden werden. |
| C) Alles selbst, auch HTML-Parser, Font-Rasterung und JS-Engine | Verworfen. Es würde Jahre dauern, bis die erste echte Seite gut aussieht. |

Der Nutzer hat die Wahl des „Wie“ abgegeben. Alle Technik-Entscheidungen unten sind
**Entscheidungen des Designers** und können korrigiert werden.

## 5. Architektur

### 5.1 Pipeline

```
Bytes (Netz oder Datei)
  → Zeichensatz erkennen (encoding_rs)
  → HTML-Parser (html5ever, eigener TreeSink)  → Arena-DOM
  → CSS: UA-Stylesheet + <style> + <link>  → eigener Parser auf cssparser-Basis → Stylesheets
  → Kaskade + Selektor-Matching (eigen)  → berechnete Stile (geteilt, dedupliziert)
  → Box-Baum (eigen)  → Layout (eigen): Block, Inline/Text, Floats, Positionierung, Tabellen, Flex, Grid
  → Display-Liste (eigen)  → Rasterizer (tiny-skia + swash-Glyphen)  → Fenster (softbuffer)
```

Scrollen zeichnet nur die Display-Liste mit neuem Versatz neu und berechnet **kein** neues
Layout. Erst eine Änderung der Fensterbreite löst ein neues Layout aus.

### 5.2 Crate-Aufteilung (Cargo-Workspace in `D:\ZMC\Nexus-rs`)

| Crate | Inhalt | Fremde Crates |
|---|---|---|
| `nexus-dom` | Arena-DOM, TreeSink, Zeichensatz-Erkennung | html5ever, encoding_rs |
| `nexus-css` | CSS-Parser, Selektoren, Matching, Kaskade, berechnete Werte, `var()`, `calc()`, `@media` | cssparser |
| `nexus-text` | Schriftsuche, Fallback, Shaping, Zeilenumbruch-Möglichkeiten, Glyphen-Cache | fontdb, rustybuzz, swash, unicode-linebreak, unicode-bidi |
| `nexus-layout` | Box-Baum und alle Layout-Modi | – |
| `nexus-paint` | Display-Liste, Rasterisierung, Bild-Cache | tiny-skia, image (nur png/jpeg/gif/webp) |
| `nexus-net` | Laden über HTTP(S), Weiterleitungen, gzip/brotli, Cookies, Datei-URLs | ureq (TLS über rustls mit **ring**, kein aws-lc) |
| `nexus-engine` | Verbindet alles: `Document` laden → stylen → layouten → Display-Liste | – |
| `nexus` (App) | Fenster, Adressleiste, Zurück, Scrollen, Links, RAM-Anzeige | winit 0.30.x, softbuffer 0.4.x |
| `nexus-shot` (Werkzeug) | Rendert ohne Fenster in eine PNG, für den Korpus-Vergleich | – |

### 5.3 Entscheidungen zum RAM

- **Arena-DOM:** alle Knoten liegen in einem `Vec<Node>` und werden über `NodeId(u32)`
  angesprochen. Es gibt kein `Rc<RefCell<…>>` pro Knoten und kein `markup5ever_rcdom`.
- **Namen nur einmal gespeichert:** Tag- und Attributnamen nutzen die Atome von html5ever
  (`LocalName` und string_cache). Es kommt kein zusätzlicher String-Interner dazu.
- **Geteilte Stile:** Ein berechneter Stil wird in einen vererbten und einen nicht vererbten Teil
  getrennt. Beide liegen als `Arc` vor und werden über einen Hash dedupliziert. Tausend gleiche
  `<p>` teilen sich einen einzigen Stil.
- Der **Layout-Baum** ist getrennt vom DOM, ebenfalls eine Arena, und wird bei Bedarf neu gebaut.
- **Bilder** werden passend zur Anzeigegröße dekodiert. Der Bild-Cache hat ein Byte-Budget mit
  LRU-Verdrängung, ebenso der Glyphen-Cache.
- **Kein tokio.** Das Laden läuft auf wenigen `std::thread`-Arbeitern mit Kanälen zum UI-Thread.
- **Release-Profil:** `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = true`.
- Die **RAM-Anzeige** (Working Set des Prozesses) ist ab Meilenstein 0 im Fenster sichtbar und
  wird auch von `nexus-shot` ausgegeben.

### 5.4 Weitere Entscheidungen

- **Selektor-Matching wird selbst geschrieben**, kein Crate `selectors`. Es ist Kern-Engine-Code,
  und der Trait-Unterbau von Servo wird so vermieden.
- **TreeSink:** Die TreeSink-Schnittstelle von html5ever hat sich zwischen den Versionen geändert
  (aktuell `&self` mit innerer Veränderbarkeit). Der Builder prüft die Signatur von 0.40 in den
  Quellen oder auf docs.rs, statt sie aus dem Gedächtnis zu schreiben.
- **Einheiten:** Layout rechnet mit `f32` in CSS-Pixeln. Der HiDPI-Skalierungsfaktor von Windows
  wird erst beim Rasterisieren angewendet.
- **JavaScript** kommt in einem späten Meilenstein über **Boa**, mit einer schmalen eigenen
  DOM-Brücke. Bis dahin wird der Inhalt von `<noscript>` angezeigt, wie in einem Browser mit
  ausgeschaltetem JS.
- **Fehler:** Eine kaputte Seite oder eine kaputte CSS-Regel darf nie zum Absturz führen.
  Unbekanntes CSS wird übersprungen, wie es die Spezifikation verlangt.

## 6. Wie „sieht gut aus“ gemessen wird

**Test-Korpus.** Die Seiten werden als HTML mit CSS und Bildern lokal unter `corpus/`
gespeichert, damit Tests nicht vom Netz abhängen:
1. ein Artikel aus der de.wikipedia (mit Infobox, Bildern, Tabellen)
2. Hacker News, Startseite
3. eine Seite aus der MDN-Dokumentation
4. ein schlichter Blog-Artikel
5. eine Nachrichtenseite (z. B. tagesschau.de, Artikel)

**Referenz.** Zu jeder Seite gibt es einen Chrome-Screenshot bei 1280 × 800 und Skalierung 1 mit
ausgeschaltetem JavaScript, also auf dem Stand, den Nexus vor dem JS-Meilenstein erreichen kann.

**Urteil.** `nexus-shot` erzeugt die PNG. Ein kleines Skript stellt Nexus und Chrome
nebeneinander in eine HTML-Vergleichsseite. Der Nutzer urteilt nach Augenmaß, ob eine Seite
„erkennbar richtig“ aussieht: gleiche Spalten, Überschriften, Abstände, Bilder und Text an der
richtigen Stelle. Pixelgenauigkeit ist nicht gefordert.

**Budgets** (Release-Build, gemessen mit `nexus-shot` bei 1280 × 800):
- RAM (Working Set nach dem Laden): Ziel **unter 80 MB** pro Korpus-Seite, Obergrenze 120 MB.
- Zeit bis zum ersten Bild für eine lokale Korpus-Seite: unter 300 ms.
- Scrollen: kein neues Layout beim Scrollen. Neu zeichnen dauert pro Bild unter 16 ms.

## 7. Meilensteine

Die Reihenfolge richtet sich danach, was der Korpus braucht, um richtig auszusehen, nicht nach
Komponenten.

| # | Inhalt | Danach sichtbar |
|---|---|---|
| M0 | Workspace, Fenster, lokale Datei öffnen, RAM-Anzeige, Gerüst von `nexus-shot` | leeres Fenster mit RAM-Wert |
| M1 | Arena-DOM, TreeSink, Zeichensatz, **UA-Stylesheet**, `display:none` | DOM-Ausgabe als Baum |
| M2 | CSS-Parser, Selektoren, Spezifität, Kaskade, Vererbung, berechnete Werte, `var()`, `calc()`, `@media` (Viewport), `!important`, geteilte Stile | Stil-Ausgabe pro Knoten |
| M3 | Block-Layout, Margin-Collapsing, `box-sizing`, **Inline-Layout mit Zeilenumbruch und Shaping**, Schrift-Fallback | Text fließt richtig |
| M4 | Display-Liste, tiny-skia, Glyphen-Cache, Hintergründe, Rahmen, `border-radius`, Textdekoration, HiDPI, Scrollen | **Blog-Seite sieht gut aus** |
| M5 | Netzwerk: ureq, Weiterleitungen, Kompression, Cookies (einfach), externes CSS, Adressleiste, Links, Zurück | echte URLs ladbar |
| M6 | Bilder: Dekodieren in Anzeigegröße, `srcset`, `loading=lazy`, Cache mit Budget | Bilder |
| M7 | **Floats**, `position` absolute/fixed/sticky, `z-index`/Stacking, `overflow` clip/scroll, **Tabellen** | **Wikipedia sieht gut aus** |
| M8 | Flexbox (eigen) | HN, News-Layouts |
| M9 | Grid (eigen) | MDN, moderne Seiten |
| M10 | JavaScript über Boa: DOM-Grundfunktionen, Events, Timer | dynamische Seiten (Anfang) |
| später | Web-Fonts (`@font-face`), SVG, Formulare, inkrementelles Layout, Parallelität | – |

Jeder Meilenstein endet mit einem Durchlauf über den Korpus, neuen Vergleichsbildern und
aktuellen RAM-Werten.

## 8. Teststrategie

- Unit-Tests pro Crate: Parser, Selektor-Matching, Kaskade, einzelne Layout-Fälle mit kleinem
  HTML und den erwarteten Box-Positionen.
- Layout-Tests als Snapshots: Zu kleinen HTML-Schnipseln wird der Box-Baum als Text verglichen.
- Den Korpus-Durchlauf (§6) übernimmt `nexus-shot`.
- Später ausgewählte Tests aus WPT (web-platform-tests) für CSS 2.1 und Flexbox.

## 9. Was dem Builder überlassen bleibt

- Genaue Crate-Versionen (nur stabile Versionen) und Feature-Flags.
- Die interne Struktur der berechneten Stile (welche Eigenschaften in welchen Teil kommen).
- Wie das Skript für die Vergleichsseite aussieht.
- Wie die Browser-Oberfläche im Detail aussieht. Vorgabe: minimal, mit Adressleiste,
  Zurück-Knopf und RAM-Anzeige.
- Welche einzelnen Seiten genau im Korpus landen, solange die fünf Kategorien abgedeckt sind.

**Festgelegt vom Designer, aus dem Builder-Check:**
- Korpus-Seiten werden als **rohes Server-HTML** gespeichert, mit CSS und Bildern daneben und
  umgeschriebenen URLs. Nicht über „Seite speichern“ in Chrome: Das speichert das DOM nach
  JavaScript und würde den Vergleich verfälschen.
- Die Chrome-Referenzbilder entstehen headless mit abgeschaltetem JS
  (`--headless --screenshot --window-size=1280,800 --blink-settings=scriptEnabled=false`) aus
  derselben lokalen Kopie.
- Standardschriften unter Windows: serif = Times New Roman, sans-serif = Arial,
  monospace = Consolas, Fallback über fontdb. Die Startschrift ist `serif` mit 16px, wie in
  Chrome.

## 10. Offene Entscheidungen des Designers (zur Prüfung durch den Nutzer)

- Neuer Ordner `D:\ZMC\Nexus-rs`. Das alte Projekt bleibt unangetastet.
- Ein Git-Repository wird in `Nexus-rs` erst nach Rückfrage angelegt.
- JavaScript kommt bewusst erst mit M10. Bis dahin sind YouTube und Google nicht nutzbar.
- RAM-Ziel: unter 80 MB pro Seite ohne JS.
