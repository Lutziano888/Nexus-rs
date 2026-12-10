# Nexus M10 – JavaScript über Boa (Entwurf)

Stand: Entwurf zur Freigabe. Ausgang: M9 fertig (`e1a8334`), Layout/Paint tragen die Seiten des Korpus.

## 1. Ziel

Seiten, die ihren Inhalt oder ihr Aussehen per Skript ändern, sollen anfangen zu funktionieren: Menüs, die per
Klick aufklappen, Tabs, eingeklappte Abschnitte, Cookie-Banner zum Wegklicken, per Skript gesetzte Klassen, einfache
Zähler und Timer. **Nicht** Ziel von M10: YouTube, Google-Suche und andere schwere Web-Apps (brauchen `fetch`, Module,
Web Components, Canvas, Workers; siehe Nicht-Ziele). Der Meilenstein ist „dynamische Seiten (Anfang)“.

## 2. Entscheidungen

- **Engine: `boa_engine` (aktuell 0.22), nur diese eine Version.** Kein tokio. Ein Thread, eine Realm pro Seite.
  Beim Einbau prüft der Plan die API von 0.22 in den Quellen (docs.rs), nicht aus dem Gedächtnis.
- **Neue Crate `nexus-js`** zwischen `nexus-dom` und `nexus-engine`. Sie kennt `Document` (Arena) und Boa, sonst
  nichts. Die Engine (`Page`) besitzt eine optionale `Scripting`-Instanz. Ohne sie (Cargo-Feature `js`, an in
  `nexus`, aus in den reinen Layout-Crates) bleibt alles wie vor M10, `<noscript>` wird dann weiter angezeigt.
- **DOM-Brücke schmal.** JS-Objekte halten nur eine `NodeId` (u32) und gehen bei jedem Zugriff über die Arena. Keine
  Kopie des Baums, keine Referenzzyklen, Boa-GC und Arena bleiben getrennt. Knoten, die aus dem Baum fallen, bleiben in
  der Arena (kein Freigeben), also gibt es keine hängenden Ids.
- **Änderungen markieren die Seite „schmutzig“.** Nach jedem Skript-Lauf (Seitenskripte, ein Ereignis, ein Timer) wird
  höchstens **einmal** neu gestylt, gebaut, gelayoutet und gemalt (die vorhandene `Page::resize`-Kette:
  `styles_for` → `layout` → `paint`). Das ist grob (Wikipedia ~120 ms), aber richtig und für Klicks reicht es.
  Inkrementelles Restyling ist ausdrücklich später.
- **Ablauf wie im Browser (vereinfacht):** parsen → Stylesheets sammeln → `<script>` in Dokumentreihenfolge
  ausführen (Inline und `src`, `async`/`defer` wie `defer`: nach dem Parsen, in Reihenfolge) →
  `DOMContentLoaded` → erstes Layout → `load`. `document.write` nur vor dem Ende des Parsens ist **nicht** dabei
  (kommt in Korpusseiten kaum vor); `type=module` und `nomodule` werden übersprungen bzw. ausgeführt wie `nomodule`.
- **Sicherheit/Robustheit:** Ein Skriptfehler (Ausnahme) wird in die Konsole geschrieben und beendet nur dieses Skript.
  Eine Endlosschleife wird durch ein Instruktions-/Zeitbudget (Boa `RuntimeLimits`, ~200 ms pro Skript, ~50 ms pro
  Ereignis) abgebrochen. Mehr als 200 Timer, 100 000 DOM-Knoten oder 4 MB Skripttext pro Seite: Rest wird ignoriert.
  Kein Zugriff auf Dateien, keine Netzwerk-APIs außer dem, was M10c ausdrücklich erlaubt. Skripte laufen mit der
  Herkunft der Seite; fremde `src` werden wie Stylesheets über den `ResourceLoader` geholt.
- **`<noscript>`:** Läuft JS, wird `<noscript>` nicht dargestellt (Parser mit `scripting_enabled = true`, wie im Browser).
  Ist JS aus (Feature oder Einstellung), bleibt es wie bisher.

## 3. Schnitte

**M10a – Motor und lesendes/schreibendes DOM (Grundlage)**
- `nexus-js`: Realm, `console.log/warn/error` (nach stderr und in einen Ringpuffer, den die Titelleiste/Fehlersuche
  lesen kann), globale Objekte `window`, `document`, `navigator` (fester User-Agent), `location` (nur lesen, `href`,
  `origin`, `pathname`), `setTimeout/setInterval/clearTimeout/clearInterval/requestAnimationFrame` (nur Platzhalter in
  M10a: Callback wird in die Warteschlange gelegt, läuft nach dem Skript).
- `document`: `getElementById`, `querySelector(All)` (der vorhandene Selektor-Code aus `nexus-css` wird wiederverwendet),
  `getElementsByClassName/TagName`, `createElement`, `createTextNode`, `body`, `head`, `documentElement`, `title`,
  `readyState`, `cookie` (leerer String, Schreiben ignoriert).
- `Element`/`Node`: `tagName`, `id`, `className`, `classList` (`add/remove/toggle/contains`), `getAttribute/
  setAttribute/removeAttribute/hasAttribute`, `textContent`, `innerHTML` (Lesen: Serialisierung; Schreiben: Fragment
  parsen mit html5ever), `appendChild/removeChild/insertBefore/replaceChild/remove`, `parentNode`, `children`,
  `childNodes`, `firstChild/lastChild/nextSibling/previousSibling`, `style.<prop>` und `style.cssText`
  (Schreiben legt eine zusätzliche Inline-Deklaration an, die vom Cascade-Code gelesen wird), `hidden`.
- Neustyling/Layout/Paint nach dem Lauf; `getBoundingClientRect`, `offsetWidth/offsetHeight`, `clientWidth` aus dem
  letzten Layout (erzwingen bei schmutziger Seite ein Layout).
- Tests: Rust-Tests in `nexus-js` gegen `Document` (ohne Fenster), dazu Korpusseiten mit Skripten, die per
  `nexus-shot --png` vor/nach verglichen werden.

**M10b – Ereignisse und Zeit**
- `addEventListener/removeEventListener/dispatchEvent`, Ereignisfluss (Capture, Target, Bubble), `preventDefault`,
  `stopPropagation`, `event.target/currentTarget/type`, `Event`, `CustomEvent`, `MouseEvent` (Koordinaten),
  `KeyboardEvent`, `on<event>`-Attribute (`onclick="..."`) und -Eigenschaften.
- Die App leitet `click`, `mousedown/up`, `mouseover/out`, `keydown/up`, `input/change` (Formularfelder: M10b enthält
  nur das Ereignis, noch keine Eingabefelder), `scroll`, `resize`, `DOMContentLoaded`, `load` weiter. Der Treffertest
  (`hit.rs`) liefert das Ziel-Element. Ein Klick auf einen Link ohne `preventDefault` navigiert danach wie bisher.
- Echte Timer: eine Zeitgeberliste in der Engine, die Fenster-Schleife fragt `next_timer_due()` und weckt sich dann
  (`ControlFlow::WaitUntil`), kein Dauer-Neuzeichnen. `requestAnimationFrame` läuft höchstens mit 60 Hz und nur, wenn
  ein Callback wartet.
- `MutationObserver` und `IntersectionObserver` (nur „sichtbar“ nach Layout, ohne Schwellen): gebraucht von
  Lazy-Loading-Skripten; zunächst als schmale Version.

**M10c – Netz und Daten (nur wenn M10a/b stabil sind)**
- `fetch` (GET/POST, `Response.text()/json()`), `XMLHttpRequest` (asynchron), `Promise`/`async` kommen von Boa mit.
  Anfragen laufen auf dem vorhandenen Netz-Thread, Ergebnisse kommen als Ereignis in die Skript-Warteschlange zurück.
  Same-Origin plus CORS-Prüfung (einfach: nur wenn die Antwort `Access-Control-Allow-Origin` erlaubt).
- `localStorage/sessionStorage` (im Speicher, pro Herkunft, nicht auf Platte), `JSON`, `URL`, `URLSearchParams`,
  `matchMedia` (aus `Device`), `getComputedStyle` (liest `StyleMap`).
- Formular-Grundlagen (`<input>`, `<button>` anklickbar, Wert lesen/setzen), damit Suchfelder per Skript reagieren
  können; Texteingabe im Fenster selbst ist ein eigener Meilenstein.

## 4. Speicher und Geschwindigkeit

- Boa kostet Binärgröße (grob +5 bis +10 MB) und RAM (Realm + Builtins grob 5–10 MB). Ohne Skripte auf der Seite wird
  die Realm **nicht angelegt** (erst beim ersten `<script>` oder `on*`-Attribut). So bleibt Hacker News/Blog bei den
  bisherigen Werten.
- Skripte großer Seiten (MDN, Wikipedia: viele hundert KB) werden **nicht vorab geparst**, sondern in Reihenfolge, mit
  dem Budget aus §2. Messen: `nexus-shot --bench-scroll` darf sich nicht verschlechtern; neu: `js_ms` in `Timings`.
- Abnahmegrenze M10a: `first_paint_ms` der Korpusseiten steigt um höchstens 30 % (bei Seiten mit Skripten), bei Seiten
  ohne Skripte um 0 %.

## 5. Abnahme

- Automatisch: neue Tests in `nexus-js` (DOM-Brücke, Ereignisse, Timer, Budget-Abbruch, Fehler stürzen nicht ab),
  `cargo test --workspace` grün, `paint.ps1` 29 von 29, `compare.ps1` ohne neue Abweichler (JS ist in den Probeseiten
  aus), Korpus-Schnappschüsse mit/ohne JS im Vergleich.
- Im Fenster (Nutzer): kleine eigene Testseite `corpus/probe/js.html` (Klick-Zähler, Menü auf/zu, Tabs, Timer, Liste per
  `innerHTML`), dann Wikipedia (Menü „Hauptmenü“, Abschnitte), tagesschau (Menü), MDN (Seitenleiste).

## 6. Nicht-Ziele und bekannte Grenzen

Kein `document.write`, keine Web Components/Shadow DOM, keine ES-Module, keine Canvas-/WebGL-/Audio-APIs, keine Workers,
keine Service Worker, keine Drittanbieter-Tracker mit Absicht (wer sie lädt, läuft ins Budget), kein inkrementelles
Restyling, kein Debugger. YouTube und Google bleiben damit auch nach M10 nicht nutzbar; realistisch sind danach einfache
bis mittlere Seiten mit etwas Skript.

## 7. Risiken

1. **Boa-API und -Stand** (Version, `Context`, `NativeFunction`, Klassen): im Plan zuerst ein 1-Tag-Spike, der `1+1`,
   ein Host-Objekt und einen Timer baut; scheitert er, wird der Entwurf angepasst, bevor viel Code entsteht.
2. **Skriptlast realer Seiten:** große Bundles sprengen das Budget; dann Seite ohne Skript zeigen (Rückfall), nicht
   hängen.
3. **Neu-Layout pro Ereignis** kann bei Seiten mit Scroll-Handlern, die Stile setzen, zu teuer werden: Ereignisse
   `scroll/mousemove` werden auf 1 pro Bild zusammengefasst und lösen nur bei echter DOM-Änderung ein Layout aus.

## 8. Fragen an den Nutzer

1. Darf die Binärdatei und der RAM-Verbrauch durch Boa wachsen (§4), solange Seiten ohne Skript unverändert bleiben?
2. Ist die Reihenfolge M10a → M10b → M10c (Netz zuletzt) richtig, oder sollen Menüs/Klicks (M10b) vor dem breiten
   DOM (M10a) kommen? Vorschlag: so lassen, M10b braucht die DOM-Brücke aus M10a.
