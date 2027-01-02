# Zuerst lesen (Stand 21.12.2026): häufige Fehler

**Aktueller Stand, Zweige und Todo-Liste (24.12.): [docs/TODO.md](docs/TODO.md).** Was in diesem Abschnitt steht, ist älter.

## Für dich am Morgen (PowerShell, im Ordner `D:\ZMC\Nexus-rs`)
Nexus vorher schließen, sonst kann die `nexus.exe` nicht überschrieben werden. Die Arbeit aus der Cloud ist erst nach dem Holen und Bauen in deiner `nexus.exe`.

```powershell
git fetch origin
```
```powershell
git checkout main-m5rm6p-wmbmvh-ym60l2
```
```powershell
git pull
```
```powershell
cargo build --release -p nexus
```
```powershell
$env:NEXUS_ENGINE="vm"
```
```powershell
.\target\release\nexus.exe https://www.youtube.com
```

- Die Titelzeile muss `Skript: Nexus-VM` zeigen. Steht dort `Boa`, fehlt `NEXUS_ENGINE` (viel langsamer). Die Variable gilt nur in diesem PowerShell-Fenster.
- Hat die Cloud-Sitzung einen anderen Zweig benutzt, steht sein Name hier oben oder in ihrer Abschlussmeldung.
- Cookies neu importieren nur bei geschlossenem Nexus.
- Neu aus der Cloud (Nachtrag 55): Code-Cache, Lazy-Übersetzung und Generationen-GC sind an; Inline-Caches (`$env:NEXUS_IC="1"`) und JIT (`$env:NEXUS_JIT="1"`) sind aus, weil sie auf der Seite nichts brachten. Abschalten falls etwas komisch aussieht: `$env:NEXUS_CODE_CACHE="0"`, `$env:NEXUS_LAZY="0"`, `$env:NEXUS_VM_GEN="0"`. Cache-Prüfung (zweimal laden, Schlüssel vergleichen): Nachtrag 55, Schritt 1.

### Zusätzlich: Videos und YouTube testen (Stand 21.12., Nachtrag 81)
Die Schritte oben (bis `git pull`), dann mit V8 bauen und starten:

```powershell
cargo build --release -p nexus --features v8
```
```powershell
$env:NEXUS_ENGINE="v8"
```
```powershell
$env:NEXUS_PLAYER="1"
```
```powershell
.\target\release\nexus.exe https://www.youtube.com
```

Bitte prüfen (ging in der Cloud nicht):
1. Spielt ein Video, und ist der Ton da, ohne Knacken an den Segmentnähten?
2. Läuft es flüssig? (Windows-Timer und -Grafik sind anders als unter Linux.)
3. Vor- und zurückspringen, Qualität wechseln, Pause, ein zweites Video öffnen.
4. Laufen Fortschrittsbalken, Regler und Zeit mit?
5. Hover-Effekte und Scrollen: bleiben keine alten Bildreste stehen?

Sehen Teile des Bildes falsch oder verschoben aus: `$env:NEXUS_PAINT_THREADS="1"` setzen und sagen, ob es dann weg ist (Nachtrag 82).

Wenn etwas ruckelt: vor dem Start `$env:NEXUS_PERF="1"` setzen und die Ausgabe mitschicken.

## Für jede Sitzung
- **Zweig:** Die Arbeit liegt auf `main-m5rm6p-wmbmvh-ym60l2`. `main` (Standardzweig auf GitHub) ist über 140 Commits zurück, nicht davon ausgehen.
- **Zwei Programme:** Was `nexus-shot` registriert, braucht auch das Fenster (`apps/nexus`). Genau das fehlte beim schwarzen Logo (Nachtrag 34).
- **Cloud ist nicht Windows:** Unter Linux gesehen heißt nicht beim Nutzer geprüft. Der Cookie-Dialog brauchte viele Cloud-Runden mit Vermutungen (38–46) und war lokal in einer Sitzung gelöst (48). Erst Ursache belegen, dann ändern; Ungeprüftes so nennen.
- **Messen:** `js_ms` von `nexus-shot` ist nur das Zeitbudget (8 s), kein Tempomaß. Netz und YouTube schwanken: vorher/nachher im Wechsel, Median aus mehreren Läufen. Ohne Cookies gibt YouTube bei jedem Laden andere Paket-Adressen aus.
- **Nexus-VM kann kein** Spread, Destructuring, Rest-Parameter; `for-of` nur über Array-artige. Gilt auch für unsere eigenen Dateien `vmdom.js`, `prelude.js` usw.
- **GC-Wurzeln:** Wer in Rust JS-Werte über Aufrufe hinweg hält, muss sie als Wurzel melden (Nachtrag 27).
- **DOM-Prototypen:** kein Accessor `data` auf dem gemeinsamen Node-Prototyp (Nachtrag 2). `instanceof` pro Schnittstelle nach Knotenart (Nachtrag 48).
- **Bekannter Fehlschlag unter Linux:** `existing_relative_path_on_the_command_line_opens_the_file`.
- **Echtes Profil:** Unter `%APPDATA%\Nexus` liegt die echte Google-Sitzung. Tests nur mit Wegwerf-`APPDATA`; echte Cookies nie lesen oder ausgeben, `NEXUS_COOKIES` nie darauf zeigen lassen.
- **Grenzen:** Cookie-Einwilligung und Anmeldung macht der Nutzer selbst. Googles Browser-Prüfung (BotGuard) und Stream-Schutz werden nicht nachgebaut oder umgangen.
- **Wunsch des Nutzers:** eigene Engine, kein V8. Antworten auf Deutsch, kurz und einfach.
- **Heap-Schreibzugriffe (Nachtrag 55, Schritt 3):** Jeder `&mut`-Zugriff auf ein Objekt läuft durch `Heap::index_mut` (Schreibbarriere des Generationen-GC); nie am `Heap` vorbei schreiben. Schreiben in eine `Env` einer Elternfunktion braucht `env_written` (so macht es `SetUp`). Neue Wurzeln wie in Nachtrag 27 melden.
- **Lazy-Übersetzung (Schritt 2):** Funktionen mit `arguments`, Rest/Vorgabe/Destructuring, Generatoren/async werden sofort übersetzt. Neue Compiler-Konstrukte, die Namensbereiche ändern, müssen `freeze()`/`thawed()` in `compile.rs` mitmachen, sonst stimmen `GetUp`-Tiefen nicht (Test: alle Suiten mit `NEXUS_LAZY=2 NEXUS_LAZY_MIN=0`).
- **Neues Bytecode-Op:** auch in `codecache.rs` (Kodierung), `jit.rs` (`effect()`, sonst bleibt die Funktion im Interpreter) und im Versionsstempel bedenken. Codec ist aus dem `Op`-Enum erzeugt; `compile.rs` zu ändern macht alte Cache-Dateien ungültig.
- **Messen von Seitenladen:** `NEXUS_MARK=ytd-video-renderer NEXUS_JS_CONSOLE=1 nexus-shot <url> --settle 8` (Zeit seit Skriptstart bis zum ersten Element). YouTubes große Skriptbündel sind ohne Anmeldung bei jedem Laden anders, der Code-Cache hilft dort nur den stabilen.


## M16.3 – ES-Module + M17-Rest
- `<script type=module>` läuft jetzt (nach den klassischen Skripten, in Dokumentreihenfolge, vor DOMContentLoaded). `script.rs::collect_modules` holt den Modulgraphen vorab (grober Scan `nexus_js::import_specifiers` nach `from "x"`/`import "x"`/`import("x")`), Importmap (`imports`, `scopes`) über `nexus_js::ImportMap`. `crates/nexus-js/src/modules.rs`: Boa-`ModuleLoader` aus den vorgeholten Quellen, `import.meta.url`, JSON-Module. Tests `nexus-engine/tests/modules.rs`.
- Offen: dynamische `import()` mit nicht-literalem Pfad scheitert (nicht vorgeholt); keine Top-level-await-Garantie über Modulgrenzen hinaus; `NEXUS_JS_CONSOLE=1` zeigt Modul-Ladebericht.
- M17-Rest: ein Relayout pro Frame nach Skripten (`script_dirty`/`flush_script` in `apps/nexus`), Bild-Budgets 48/16 MB, Layer-Cap 16 MP, `NEXUS_MEM=1` zeigt Bitmaps/Knoten/Boxen/Items im Fenstertitel.

## localStorage (persistent)
- `localStorage` wird pro Origin (http/https) als JSON in `%APPDATA%\Nexus\storage\<origin>.json` gespeichert (`nexus_js::set_storage_dir`, in `apps/nexus` gesetzt; nexus-shot/Tests ohne Verzeichnis = nur Speicher). Laden bei `set_location`, Schreiben bei `take_dirty()` und `Drop` (nur wenn geändert). Quota 2,5 MB/500 Keys → `QuotaExceededError`. `sessionStorage` nur Speicher. Test `nexus-js/tests/storage.rs`. Noch offen: Cookies (`document.cookie` leer), `storage`-Event.

## Cookies + Web-APIs (web.js)
- **Cookies:** `nexus-net::Client` hat jetzt einen eigenen `cookie_store`-Jar (ureq-Cookies aus), folgt Redirects selbst (`Client::call`), damit `Set-Cookie` auf jedem Hop gespeichert wird. `script_cookies(url)` (ohne HttpOnly) / `set_script_cookie` / `load_cookies` / `save_cookies` (nur persistente). `nexus_js::set_cookie_hooks` verbindet `document.cookie` mit dem Jar (App: `browser_client()`, Datei `%APPDATA%\Nexus\cookies.json`, gespeichert nach jedem Seitenladen und beim Schließen). Ohne Hooks (Tests/nexus-shot): Cookies nur im Realm. Offen: SameSite, Partitionierung, Cookie-Löschen-UI.
- **`crates/nexus-js/src/web.js`** (nach observers.js): Event-Klassen (Pointer/Wheel/Drag/Touch/Input/Message/Error/…), DOMRect, `crypto.subtle` (digest SHA-1/256/384/512, HMAC sign/verify; kein AES/RSA), ReadableStream/WritableStream/TransformStream (einfach), trustedTypes, scheduler, Canvas-2D-Stand-in (no-op, nichts wird gezeichnet; `getContext('webgl')` → null), media-Stand-in (`play()` lehnt ab, kein MediaSource), `<dialog>`, Popover, `requestSubmit`, `createNodeIterator`. Tests `nexus-js/tests/web.rs`, `cookie_hooks.rs`.
- `<template>.content` und `CSSStyleSheet`/`adoptedStyleSheets` (compat.js), Diagnose `NEXUS_DUMP_HTML=<dir>`.

## Tabs (M18 Anfang)
- Tab-Leiste unter der Adressleiste (BAR_HEIGHT = 40 Zeile + 30 Leiste, ungestylt – Styling später durch User).
- `App.tabs/active`; Session des aktiven Tabs liegt in `self.session`. Hintergrund-Tabs: `Session::suspend(scroll)` verwirft Seite + JS, `Session::resume()` lädt den History-Eintrag neu (Scroll wird wiederhergestellt).
- Bedienung: Klick = wechseln, × = schließen, + = neu, Mittelklick = schließen; Strg+T / Strg+W / Strg+Tab / Strg+Umschalt+Tab / Strg+1…9. Letzten Tab schließen → leerer Tab.
- Titel = `<title>` der Seite, sonst Host.

## GitHub-Dateiliste (Stand 2026-12-14)
- Behoben: Dateinamen erschienen als "…" (`nexus-layout/src/inline.rs::ellipsize_line`): 1/64-px-Rundung galt als Überlauf, und der Rahmen eines `<a>` brach das Kürzen vor dem Text ab.
- `nexus-shot --settle <s>` führt Timer und fetch/XHR der Skripte aus und lädt Module zur Laufzeit nach (wie das Fenster).
- Offen: Commit-Meldung/-Datum bleiben Skeletons. GitHub ruft `fetch`/XHR gar nicht auf; React Router meldet "No `HydrateFallback` element provided…", die Hydrierung wird offenbar nie fertig. Ausgeschlossen: Lazy-Chunks (laden), IndexedDB-Platzhalter (ohne ihn gleich). Nächster Schritt: herausfinden, auf welches Promise der Route-Loader (`treeCommitInfo`, Chunk `code-view`) wartet.

## YouTube (Stand 2026-12-14)
- Behoben: fehlende Globals (`CharacterData`, `NodeFilter`, weitere Interface-Stubs), `instanceof` bei Unterklassen und Prototypen, `document.implementation.createHTMLDocument`, die Kette Knoten/`window` → `EventTarget.prototype` (eigene `EventTarget`-Unterklassen führen ihre Listener in JS), Skripte bis 16 MB (`Kind::Script` in nexus-net, `MAX_SCRIPT` in nexus-js; vorher 4 MB).
- Stand: Kopfzeile, Suchfeld und Menü erscheinen, der Feed ist noch Skeleton. YouTube liefert zwei Bundle-Varianten (ein `kevlar_base` von ~11 MB oder `base` + `late,app`), Ergebnisse schwanken deshalb. `js_ms` mit `kevlar_base` ~24 s.
- Offen: `youtubei/v1/player` und `log_event` antworten 400; `connectedCallback Error: c[object Object]`; `TypeError: cannot convert 'null' or 'undefined' to object` bei 1257:186.
- Zuerst prüfen (400): `fetch` in `net.js` liest nur `init.body`; ein POST als `Request`-Objekt geht ohne Body raus. Body-Länge in die `net:`-Zeile loggen.
- Messen: `NEXUS_JS_CONSOLE=1 nexus-shot <url> --settle 20 --png x.png`. Boa nennt oft nur die äußere Position; dann das Skript lokal in eine Testseite laden und Marker (`window.__L=<zeile>`) setzen.

## Stand Cloud-Sitzung (2026-12-14/15, Linux) – YouTube lädt jetzt
- Cloud-Netz: `youtube.com` erreichbar, `github.com/rust-lang/rust` weiterhin 403 (Proxy-Scope). `nexus-net` vertraut `NEXUS_CA_BUNDLE`/`SSL_CERT_FILE` (Proxy-CA).
- **Größter Fund: Boa kompilierte YouTubes 10-MB-Bundle in 44 s** (`Scope::get_identifier_reference` suchte linear in zehntausenden Bindings). `vendor/boa_ast` (Kopie von 0.22.0 + Namens-Index, `[patch.crates-io]` in `Cargo.toml`) senkt das auf 4 s. Beim Boa-Update den Patch neu prüfen.
- Weitere Fixes: `fetch(Request)`-Body; Binär-/Blob-/Stream-Bodies (`NetRequest::body_bytes`, gzip-`log_event` antwortet jetzt 200); `ReadableStream` drehte ohne `pull`-Quelle endlos in Microtasks (Hänger); `<a>.pathname/hostname/…`; `classList`/`Headers`/`FormData`/`document.fonts` iterierbar; `document.title` setzbar; `caches.keys()/delete()`; `Event.composed` als Prototyp-Accessor (ShadyDOM); Rekursionslimit 400 → 1200 (Windows-Apps linken 64 MB Stack).
- Ergebnis: `nexus-shot "https://www.youtube.com/results?search_query=rust" --settle 50` zeigt echte Ergebnisse (Titel, Kanäle, Kapitel). Ausgeloggt liefert die Startseite serverseitig **keinen Feed** (nur `feedNudge`), leer ist dort korrekt.
- Workaround ohne gefundene Ursache: YouTubes Renderer setzt `el.hidden = 'zClosurez'` (Closure-Sanitizer-Platzhalter) auf `ytd-two-column-search-results-renderer`; wir behandeln den Wert als `false` (`prelude_dom.js`). In Chrome würde das auch verstecken; vermutlich fehlt bei uns ein späteres Entblenden oder die Wert-Quelle weicht ab.
- Offen: Thumbnails (Bilder der Ergebnisse) fehlen; Startseite/Watch-Seite ungeprüft; `fetch` blockt Cross-Origin ohne `Access-Control-Allow-Origin` ("Failed to fetch", z. B. googlevideo); Videowiedergabe gibt es nicht; `--settle` max. 60 s (YouTube braucht ~20–40 s).
- Diagnose-Idee: Skripttext per Env-Variable ersetzen (`old<TAB>new` je Zeile) in `Scripting::run` und `dom2.rs::run_script`, dann `console.log("PROBE …")` in minifizierte Funktionen. Namen wechseln zwischen Ladevorgängen, Muster je Lauf prüfen. `NEXUS_JS_CONSOLE=1` zeigt `settle:` (Zeit je Phase) und bei HTTP ≥ 400 Request-/Antwort-Body.
- Nur bekannter Fehlschlag: `apps/nexus` Test `existing_relative_path_on_the_command_line_opens_the_file` (Linux-Pfad, unabhängig).

## Nachtrag (2026-12-15): Thumbnails, parallele Requests, Disk-Cache

- **Thumbnails laden**: Ursache war, dass `IntersectionObserverEntry` fehlte → YouTubes Polyfill (`intersection-observer.min.js`) ersetzte unseren IO durch eine scrollbasierte Variante, die nie feuerte. Jetzt gibt es `IntersectionObserverEntry` (observers.js), Einträge haben dessen Prototyp, Zero-Size-Ziele melden `intersectionRect` ≥ 1px.
- `.ytCoreImageHost{visibility:hidden}` wird erst durch das `load`-Event des `<img>` aufgehoben. nexus-shot feuert nach `load_images` `load` auf alle `<img src>`, settled bis 5 s und lädt nochmal Bilder. Das App-Fenster feuert `load`/`error` jetzt auch (bei `ImageEvent::Probed`, `Page::image_nodes`). Der Thumbnail-Überlapp war ein Flex-Bug: eine gestreckte Column-Flex-Item-Höhe wurde mit Shrink-Breite gemessen (Prozent-Padding → 0); jetzt wie beim finalen Layout (flex.rs).
- **Parallele Requests**: `settle` in nexus-shot sendet die Requests einer Runde mit bis zu 12 Threads. Netto-Gewinn klein, weil die Requests meist in langen Ketten (1 pro Runde) kommen.
- **Disk-Cache** (nexus-net): Scripts/Stylesheets mit `Cache-Control: max-age ≥ 3600` werden in `NEXUS_CACHE_DIR` (App: `<datadir>/cache`) abgelegt. Boa hat keinen Bytecode-Cache, die 4 s Compile-Zeit des 10-MB-Bundles bleiben.
- **Watch-Seite** (`/watch?v=…`): Titel/Player-Rahmen/Skeleton rendern; `Dieses Video kann nicht abgespielt werden` (kein MediaSource/`<video>`). `new URL(x, location)` (Location-Objekt als Basis) und `String(location)` funktionieren jetzt (war die Ursache von `Invalid URL`).
- **Kanalseite** (`/@fireship`): Beschreibung und Videoreihe rendern; Header/Avatar/Banner fehlen noch: `ytd-tabbed-page-header` enthält nur leere `ps-dom-if`-Templates (kein JS-Fehler) – Polymer-Bedingung bzw. Template-Stamping prüfen.
- **zClosurez**: bleibt Workaround (`hidden='zClosurez'` wird ignoriert). `zClosurez` ist Closures Platzhalter für abgelehnte Werte; Ursprung des Werts nicht gefunden.

## Nachtrag 2 (2026-12-15): MutationObserver, Templates, Stack

- **MutationObserver `characterData`** (observers.js): Setter von `textContent`/`nodeValue` auf Text-/Kommentarknoten (und `textContent` auf Elementen → childList) erzeugen Records. YouTubes Polymer-Scheduler (`Xg`) nutzt einen losgelösten Textknoten als Microtask → vorher liefen `ps-dom-if`-Renders nie. Jetzt rendern Kanal-Header-Bereich, Guide/Sidebar, Avatare, Shelves.
- **Achtung**: keinen Accessor `data` auf dem gemeinsamen Node-Prototyp `P` definieren – er hat Polymers `el.data = …` verschluckt (Suchergebnisse blieben leer).
- **Verschachtelte `<template>`**: `cloneNode`/`importNode` kopieren jetzt den noch nicht adoptierten Template-Inhalt (nexus-dom `clone_node`/`import_node`) und der JS-Klon einer schon gelesenen Vorlage bekommt Kopie von `content`.
- JS-Wertestack-Limit auf 256K Slots (`STACK_LIMIT`), Boas Default (10K) riss bei tiefen Aufrufketten.
- `NEXUS_EVAL=<datei>` in nexus-shot: führt ein Script nach dem Settle aus (Konsole als `eval:`-Zeilen).

## Nachtrag 3 (2026-12-15): Ruckeln – Overlay-Repaint

- **Ursache** (Linux, `nexus-shot --bench-scroll`, 1919x990, Suchseite): Das Scrollen selbst kostet 1–3 ms (Zeilen verschieben + Band malen). Die ~6 Overlays (fixed/sticky) kopierten pro Frame das ganze Pixmap und malten für jeden Overlay die gesamte Seitenliste (`at..until`, ~2000 Items) und den Overlay über das volle Fenster: 40–100 ms. Das entspricht dem "Bild 166 ms" der Titelzeile.
- **Fix** (`crates/nexus-paint/src/frame.rs`): Overlay und Neu-Malen laufen nur in den Zeilen, die der Overlay belegt (`vertical_extent`). Scroll-Frame Median 63 → 11 ms, voller Frame 154 → 48 ms.
- Neu: `NEXUS_VIEW=WxH` für nexus-shot (Viewport, z. B. `1919x990`).
- **Offen**: Startseite `/` bei ≥ ~1312 px Breite: `tp-yt-app-drawer#guide` ist `persistent opened`, aber `ytd-guide-renderer.data` bleibt `undefined` (kein `/youtubei/v1/guide`-Request, kein JS-Fehler) → leere Guide-Spalte; im Fenster erscheint zudem ein grauer Scrim mit dem Guide-Footer ("Ein Google-Unternehmen / de / Anmelden"). Ursache nicht gefunden; Verwalter ist `yt-guide-manager` (Klasse `BJ`, Eigenschaften `renderGuide`, `data`).
- Nicht gemessen (nur Windows-Fenster): Layout/Restyle-Kosten im Leerlauf; Headless-Settle der Suchseite: `layout=5.0s styles=3.3s timers=24s` über 314 Runden.

## Nachtrag 4 (2026-12-15): Kanal-Header, Guide, Watch-Layout, Stil-Snapshot

- **Kanal-Header (`/@fireship`) gelöst**: `yt-page-header-renderer` und `yt-image-banner-view-model` sind keine Polymer-Elemente, sondern Wiz-Wrapper (`isQueuingForData`, `data`-Accessor auf dem Prototyp). Das Template-Stamping per `document.importNode` lieferte *nicht upgegradete* Elemente; das folgende `el.data = …` landete als eigene Eigenschaft und verdeckte den Accessor → Element wartete ewig auf Daten. `document.importNode` upgradet jetzt sofort (observers.js), wie im Browser. Banner, Avatar, Name, Abo-Button, Beschreibung rendern.
- **`all` als Kurzschreibweise** (nexus-css `parse_property`): `all: unset|initial|inherit` setzt alle Longhands (außer `direction`/`unicode-bidi`). Vorher blieb `h1{2em}` aus dem UA-Stylesheet stehen (Kanalname 72 px statt 36 px; YouTubes `.dynamicTextViewModelH1{all:unset}`).
- **Guide (Startseite, Punkt 3)**: nach dem Fragment-Fix (Nachtrag 3 → `999ba12`) kommt `/youtubei/v1/guide`, `ytd-guide-renderer.data` ist gesetzt. Der graue Scrim war YouTubes EU-Cookie-Einwilligung (`ytd-consent-bump-v2-lightbox`), kein Guide-Fehler. Die Startseite ohne Anmeldung zeigt nur `feedNudgeRenderer` ("Gib etwas in das Suchfeld ein"), das ist YouTubes echtes Verhalten für Nutzer ohne Verlauf. Offen: `RuntimeLimitError: reached the maximum stack size` auf der Startseite (vermutlich beim Rendern von `ytd-feed-nudge-renderer`, das nicht erscheint).
- **Watch-Seite in der Cloud ladbar** (die Bot-Sperre trifft nicht jeden Versuch; manchmal Fehlerseite mit ~91 Knoten → wiederholen). Titel, Kanal, Likes, Beschreibung, Empfehlungen (Spalte statt Reihe) rendern.
- **Layout: Prozent-Höhen in absolut positionierten Boxen** (`nexus-layout`): (1) `position:absolute; top:0; bottom:0` mit `height:auto` füllt den Containing Block (CSS 2.1 §10.6.4); diese Höhe ist jetzt auch für Prozent-Höhen der Kinder bestimmt (`layout_box_in`). (2) Ist die Höhe des Containing Blocks noch unbestimmt (`padding-top:56.25%`-Trick bei `#player-container-inner`), werden solche Boxen in `Layouter::late` gesammelt und nach der endgültigen Höhe neu gelegt. Tests: `percent_height_child_of_stretched_absolute*` in `tests/position.rs`. Wirkung auf der Watch-Seite: `ytd-player` 1199×675 statt 1199×0 (per `NEXUS_EVAL` geprüft).
- **Offen (Watch-Seite)**: `#movie_player` bleibt 427×240 (`ytp-tiny-mode`): YouTubes Player misst seine Größe offenbar früher, als die Höhe feststeht; Videowiedergabe ist ohnehin nicht Ziel, aber die Fläche sollte die Containergröße haben. Empfehlungs-Thumbnails bleiben im nexus-shot-PNG leer (im Fenster nicht geprüft).
- **Bilder**: `img.complete`, `naturalWidth/Height` existieren jetzt (observers.js; gesetzt durch das `load`/`error`-Event, das der Host meldet). Quirk: auf `*.youtube.com` wird `img.ytCoreImageHost{visibility:visible!important}` eingefügt (bei `DOMContentLoaded`/`load`), weil YouTube die Bilder bis zum eigenen `load`-Handler versteckt und der Host das nur für bekannte Bilder meldet. Der Quirk zeigt die Mix-Kachel (unscharfes Hintergrundbild), die Thumbnails im Shot-PNG aber nicht → Ursache offen (Bildanforderung/Decode für diese `<img>` prüfen: `images=26/25/1`).
- **Tempo**: `Page::style_snapshot` (Futter für `getComputedStyle`) formatiert pro Layout 22 Werte je Element; jetzt einmal je (inherited, reset)-Paar (~100 statt ~13 000) und als `Arc` geteilt. Im Harness zusätzlich nur nach Restyle neu gebaut. Headless-Kanalseite: Snapshot-Zeit 9,9 s → 0,1 s; Rest ist JS (`timers` ~20 s Cloud-CPU) und Layout (`layout` 3–5 s über ~600 Runden).
- Diagnose: `NEXUS_EVAL` erwartet eine Datei; seine Ausgabe ist `console.log` + `NEXUS_JS_CONSOLE=1`. Dynamische Ausgabe nach `NEXUS_EVAL_SETTLE=<s>`.

## Nachtrag 5: Performance
- Animation-Stub in `compat.js` vervollständigt (Web-Animations-Polyfill-Tick war 9 s).
- Timer-Zeitbudget im Fenster (12 ms pro Frame), `NEXUS_JS_PROFILE=1` zeigt Timer-Hotspots.
- `base.js` des YouTube-Players (`/s/player/*/base.js`, 3,4 MB, ~2 s) wird nicht mehr geladen (Wiedergabe ist kein Ziel); mit `NEXUS_PLAYER=1` wieder aktiv. Watch-Seite rendert ohne ihn fehlerfrei.
- Offen: restliche Zeit steckt in YouTubes eigenem Seitenaufbau (rAF-Callbacks) im Boa-Interpreter; Thumbnails/Logo im Fenster fehlen; Cookie-Dialog-Schleier.

## Nachtrag 6: Aussehen (Nachtsitzung)
- `mask`/`-webkit-mask` Kurzschreibweise; per Skript eingefügte/geänderte `<style>` werden beim Restyle neu gelesen (`Page::refresh_stylesheets`) — damit wirkt YouTubes `img.ytCoreImageHost{visibility:visible!important}` und die Thumbnails erscheinen.
- Flex: `justify-content:center|flex-end` zentriert auch überlaufende Items (Icon-Buttons); Prozenthöhe eines Row-Items bezieht sich auf die definite Höhe des Containers (YouTube-Logo).
- MutationObserver meldet jetzt auch `innerHTML`-Setter, `replaceChildren`, `append/prepend/before/after/replaceWith`, `insertAdjacent*`: YouTubes Beschreibungs-Snippet (`ytd-text-inline-expander`) füllt sich damit.
- Custom-Element-Upgrade setzt vor dem Upgrade gesetzte Eigenschaften über die Accessoren der Klasse neu.
- Offen: EU-Cookie-Dialog-Schleier im Fenster (nur mit deutschem Konto-losem Zustand reproduzierbar), Chips/Mikrofon/„Erstellen" (Mikrofon ist `hidden`, evtl. fehlt `webkitSpeechRecognition`), Performance im Boa-Interpreter.

## Nachtrag 7 (Performance)
- mimalloc als Global Allocator (nexus, nexus-shot): ca. 30 % weniger Skriptzeit in der Cloud.
- `vendor/boa_gc` (Kopie von boa_gc 0.22.0) mit größerer GC-Schwelle (32 MB, Heap darf sich verdoppeln): Suchseite `timers` 28,2/24,8 s statt 32,6/29,9 s, RAM ca. +100 MB.
- Logo-Quirk in `pageQuirks()` (observers.js): das Masthead-Logo wird als zweifarbiges SVG-Bild statt als Maske gezeichnet.
- Profil (Stichproben): GC, malloc, `create_function_object_fast`, `get_by_name` sind die Hotspots im Boa-Interpreter.

## Nachtrag 8 (Plan: schnelleres Laden, eigene Engine)
Messungen (Cloud, 9,8-MB-Bundle `m=late,app`): Boa mit unserem `boa_ast`-Patch parst 3,6 s + kompiliert 1,2 s (ohne Patch 19 s + 25 s).
`oxc_parser` 0.120 parst dasselbe in 147 ms (1,25 MB `base`: 26 ms). Boa 0.22 kann keinen Bytecode serialisieren.
Fenster: Neuzeichnen nach Skript-Aenderungen ist gedrosselt (Frame 132 ms -> 16 ms); leere Cookie-Einwilligung wird ausgeblendet.
JIT-Fork `rubys/boa` (Branch cranelift-jit, Boa main 1.0.0-dev): baut mit kleinem Wrapper (`Trace`+`JsData` fuer den Kontext-Zustand),
stuerzt aber bei YouTube ab (`vm/jit/helpers.rs:2078`), und Boa main allein rendert YouTube nur teilweise (8k statt 23k Knoten). Nicht nutzbar.
Nova (trynova/nova): flache Handle-Heaps, ~80 % test262, RegExp ohne Lookahead/Rueckverweise, nach eigener Angabe nicht schnell -> heute nicht fuer YouTube.

Plan Browser (Reihenfolge):
1. Seite in unsichtbarer zweiter Instanz laden, Fenster bleibt fluessig, dann tauschen (Skript-Thread).
2. Snapshot (Struktur, Styles, Bilder) beim Wiederbesuch sofort zeigen, echte Seite laedt nach.
3. Erster Besuch: aus `ytInitialData` sofort native Liste zeichnen, danach uebernimmt die echte Seite.
4. Skript nur bei Bedarf (Kommentare, Menue).
Darunter: Engine-Schnittstelle in `nexus-js`, damit Boa austauschbar wird.

Plan eigene Engine (Arbeitsname "Nexus-Engine"), Ziel: schneller Seitenstart und wenig RAM:
- Front-end: `oxc_parser` (MIT) statt eigenem Parser; Funktionskoerper lazy, Parsen auf Hilfsthreads, schon beim Download.
- Bytecode: kompakt, serialisierbar, per mmap lesbar -> Code-Cache auf Platte (Schluessel: Inhalt-Hash).
- Heap: 32-Bit-Handles in Arenen (wie Nova), NaN-Boxing, Shapes, kompaktierender Generationen-GC; Heap-Snapshot nach der Initialisierung.
- DOM-Knoten als native Heap-Objekte (keine Wrapper-Tabelle).
- Wiederverwenden: `regress` (RegExp), ICU4X (Unicode/Intl). JIT erst nach Korrektheit (z. B. copy-and-patch).
Meilensteine: M0 Parser-Benchmark (erledigt, oben) -> M1 Bytecode+Interpreter Kernsprache -> M2 Heap+GC -> M3 Builtins/test262 -> M4 hinter Engine-Schnittstelle, YouTube laeuft -> M5 Code-Cache+Snapshot -> M6 Tiering.
Stand `/tmp`-Experimente (nicht im Repo): /tmp/ox (oxc), /tmp/pt (Boa Parse-Zeit), /tmp/nx-jit (Boa-JIT-Fork).

## Nachtrag 9 (eigene Engine `crates/nexus-vm`, Stand M1)
Neues Crate `nexus-vm` (oxc 0.120 als Parser, Bytecode, Stack-Interpreter, Handles fuer Strings/Objekte, noch kein GC).
`cargo test -p nexus-vm` (13 Tests), `cargo run --release -p nexus-vm --example bench`, `--example coverage -- datei.js`.
Tempo gegen Boa 0.22 (Cloud, gleiche Programme, ohne mimalloc): fib(30) 260 vs 439 ms; Schleife 10M 1210 vs 6249 ms;
Objekte 1M 410 vs 1905 ms; Array 1M 301 vs 1303 ms. Vorsicht: die neue Engine kann noch deutlich weniger (siehe unten).
Abdeckung gegen YouTube (`m=base` 1,25 MB: 7200 Funktionen; `m=late,app` 9,8 MB: 40497 Funktionen, Parsen+Uebersetzen 367 ms):
Es fehlen nur wenige Konstrukte (Haeufigkeit im grossen Bundle): try 1687, break in switch (Artefakt) 807, switch 781, throw 742,
instanceof 512, RegExp-Literale 426, labeled break 359, label 254, `in` 244, delete 161, for-in 131, Getter/Setter 46.
Der Code ist ES5 (kein class/async/Template/Destructuring) -> kleine Liste, gut machbar.
Naechste Schritte: try/catch/finally/throw (Handler-Stapel), switch, instanceof/in/delete, for-in, Labels, Getter/Setter,
RegExp (`regress`), Function.prototype.call/apply/bind, Object.*/Array.*/String.*/JSON/Date, dann GC (Meilenstein M2),
dann hinter eine Engine-Schnittstelle in `nexus-js` haengen und YouTube-Skripte Stueck fuer Stueck testen.

## Nachtrag 10: nexus-vm läuft YouTubes Bundles (Stand der Nacht)

Neu in `crates/nexus-vm` (alle Tests grün, `cargo test -p nexus-vm`, 18 Stück):
- Sprache: Ausnahmen (`try/catch/finally/throw`, Fehlerobjekte, Aufräumen bei `return/break/continue`), `switch`, Labels,
  `for-in`, `for-of` (nur Array-ähnliche), `instanceof`, `in`, `delete`, Getter/Setter, `arguments`, benannte
  Funktionsausdrücke, `let/const`/Funktionen werden vor dem ersten Gebrauch deklariert, echtes globales Objekt
  (Top-Level-`var` sind globale Eigenschaften, `globalThis/window/self`), Array-Löcher (`Value::Hole`).
- Standardbibliothek (`builtins.rs`, `prelude.js`): Object/Function/Array/String/Number/Boolean/Math/JSON, RegExp über `regress`,
  Fehlertypen, Symbol (als eindeutige Strings), Map/Set/WeakMap/WeakSet, Reflect, Promise (+ Mikrotask-Queue `__runJobs`),
  Timer (`__runTimers(now)`), Date (UTC), URI-Funktionen, Typed Arrays/DataView (Arrays mit Typ-Prototyp, Puffer nur bei Uint8 geteilt).
- Diagnose: `NEXUS_VM_TRACE=1` druckt bei jeder Ausnahme die Funktionskette und die letzten Operationen; `examples/run.rs`
  führt Skripte nacheinander aus; `examples/yt_shim.js` ist ein grober Ersatz für DOM/Browser-Objekte.
- Abdeckung gegen YouTube (`base`, `late,app`): alles übersetzbar außer Spread (1×); es fehlen nur noch Klassen/async/Generatoren, die YouTube nicht nutzt.

Messung (Cloud, ohne DOM, mit `yt_shim.js`): `base.js` (1,25 MB) in 73 ms ausgeführt; `late.js` (9,8 MB) läuft ~570 ms, bis
YouTubes eigener Code mit einem Konfigurationsfehler abbricht (fehlende Seitendaten, nicht Engine). Boa brauchte für dasselbe 20-30 s.
Kleine Benchmarks (Funktion/Schleife): `fib(30)` 305 ms, Boa 439 ms; Schleife 10M mit globalen Variablen 1660 ms (in Funktionen schneller).

Offen / nächste Schritte:
1. **Engine-Schnittstelle in `nexus-js`**: DOM-Bridge (`bridge.rs`, `dom2.rs`, `events.rs`) ist Boa-spezifisch; die JS-Dateien
   (compat/web/observers/prelude_dom/net) setzen auf wenige native Funktionen auf. Plan: dasselbe Native-Set für `nexus-vm`
   bereitstellen (Host-Objekte als `Kind::Host`), dann Schalter `NEXUS_ENGINE=vm`.
2. Speicher: es gibt noch keine Garbage Collection (Arena wächst); M2.
3. `for-of` über Map/Set/Iteratoren, Spread, Klassen, `async` bei Bedarf.
4. Geschwindigkeit des Interpreters (Inline-Caches, NaN-Boxing) erst nach Korrektheit.

## Nachtrag 11: Nexus-Engine im Browser (`NEXUS_ENGINE=vm`)

- `crates/nexus-vm/src/host.rs`: öffentliche Schnittstelle (Host-Objekte `Kind::Host`, native Funktionen, Accessoren, Aufrufe).
- `crates/nexus-js/src/vmhost.rs` + `vmdom.js`: `VmScripting` – derselbe `Document`-Baum für die neue Engine (Knoten, Attribute, `querySelector`, `innerHTML`,
  Templates, Ereignisse mit Bubbling, `classList`, URL/fetch/XHR (nur GET über den blockierenden Fetch), nachgeladene `<script>`-Elemente, Timer, Promise).
  Test: `cargo test -p nexus-js --test vm_dom`.
- Schalter: `NEXUS_ENGINE=vm nexus-shot <url> ...` führt die Seitenskripte auf der neuen Engine aus (ohne Interaktivität, Realm wird danach verworfen).
- Messung YouTube-Suchseite (Cloud): alle Skripte inkl. `m=base` und `m=late,app` laufen in ~0,8 s (Boa: 20–30 s); die App baut schon DOM (272 -> 548 Knoten),
  bricht dann mit einem YouTube-internen `Error: yd`…` ab (Ursache noch unbekannt, vermutlich fehlende Browser-API). Ohne Rendern noch kein sichtbares Ergebnis.
- Nächste Schritte: die Ursache dieses Fehlers finden (`NEXUS_VM_TRACE=1`), Layout-/Stil-Rückkanal (`getBoundingClientRect`, `getComputedStyle`) anbinden,
  `style`-Objekt mit dem `style`-Attribut verknüpfen, dann Schalter in der Fenster-App; danach GC.

## Nachtrag 12: YouTube-App läuft auf nexus-vm ohne Skriptfehler

- Ursache des `yd`…`-Fehlers (DI-Container, `LIFECYCLE_TOKEN` ohne Provider): nachgeladene `<script src>` liefen synchron im `appendChild`, bevor die Promise-Jobs (`fco` → `fEz`) liefen. Jetzt laufen sie über `setTimeout(0)` wie im Browser.
- Weitere Lücken geschlossen: `Symbol.iterator` für Array/String/Map/Set (YouTubes `c()`-Helfer für Spread/for-of), Funktionsnamen aus Zuweisungen für lesbare Traces, globales `eval`, `getComputedStyle().fontSize`.
- Trace-Hilfen: `NEXUS_VM_TRACE=1`, zusätzlich `NEXUS_VM_LOCALS=1` (Slots, Bytecode-Ausschnitt, Felder des ersten Parameters).
- Stand: Suchseite baut ~1500 Knoten, keine Skriptfehler, aber der Bildschirm zeigt nur das Gerüst (Kopfzeile). Nächster Schritt: `customElements.define` echt umsetzen (Upgrade vorhandener Elemente, Lifecycle-Callbacks) und Layout-Rückkanal (`getBoundingClientRect`, `offsetWidth`).

## Nachtrag 13: customElements, ShadyDOM-Pfad, Knoten-Fixes

- `customElements` (vmdom.js): `define/get/whenDefined/upgrade`, Upgrade vorhandener und neu eingefügter Elemente (Prototyp-Tausch + Konstruktoraufruf mit `HTMLElement`-Rückgabe des Pending-Elements), `connectedCallback`/`disconnectedCallback`/`attributeChangedCallback`; Hooks in `appendChild/insertBefore/replaceChild/removeChild/remove/createElement/cloneNode/setAttribute/removeAttribute/innerHTML`. `CustomElementRegistry.prototype` trägt die Methoden (das webcomponents-Polyfill patcht sie).
- Engine: `__proto__` als Accessor auf `Object.prototype`; `Reflect.construct` mit `newTarget`.
- DOM: DocumentFragment meldet jetzt `nodeType` 11 (vorher 9!) und `#document-fragment`; `Node.*_NODE`-Konstanten; `hasAttributes`, `attributes.getNamedItem`, `replaceWith`, `replaceChildren`, `compareDocumentPosition` u. a.; `a.href/pathname/…`; `Intl`-Stubs; `attachShadow` absichtlich nicht mehr gestubbt, damit das ShadyDOM-Polyfill aktiv wird.
- Ergebnis: Polymer-Elemente stampen ihre Templates (ytd-app, Masthead, Guide …), Skriptphase ≈ 3–5 s, keine unbehandelten Fehler. Das Bild bleibt aber leer.
- **Blocker:** YouTube setzt `ShadyCSS = {disableRuntime: true}` und liefert Komponenten-CSS nur über `adoptedStyleSheets` in echten Shadow Roots (`css-build:shady`-Kommentare, `_styleSheet`). Unter ShadyDOM kommt dieses CSS nie ins Dokument. Nächster Schritt: echtes Shadow DOM in nexus-dom/css/layout (Shadow Root als Kind-Baum des Hosts, Slot-Verteilung beim Layout, `:host`, `::slotted`, scoped Stylesheets, `adoptedStyleSheets`) und dann ShadyDOM wieder aus dem Weg (`attachShadow` nativ).
- Diagnose-Tipps: `NEXUS_VM_TRACE=1`, `NEXUS_VM_LOCALS=1`. Seiten-Skripte tragen pro Abruf andere Minifier-Namen; für Analysen die aktuelle Datei laden.

## Nachtrag 14: erste echte YouTube-Komponente auf nexus-vm gerendert

- Der leere Schirm hatte zwei Ursachen im Host, nicht in YouTube: (1) nach dem VM-Skriptlauf wurde nie neu gestylt (`run_scripts` kannte nur das Boa-`take_dirty`) – jetzt `restyle_quiet` bei `NEXUS_ENGINE=vm`; (2) `insertBefore`/`replaceChild` ließen DocumentFragments im Baum statt ihre Kinder zu übergeben (ShadyDOM nutzt beides).
- `adoptedStyleSheets`/`CSSStyleSheet` (Sheets werden zu `<style data-adopted>` im Dokument), `ShadyDOM.inUse=false` nach dem Laden des Polyfills und ein nativer `attachShadow`-Stub nur für die Feature-Probe; echtes Shadow DOM war nicht nötig, weil YouTubes CSS bereits per `css-build:shady` vorgescopt ist.
- Diagnosen in nexus-shot: `NEXUS_DUMP_BOXES=<datei>` (Boxbaum mit Geometrie), `NEXUS_DUMP_STYLES=<datei>` (display/position/Box je Element).
- Stand: Screenshot zeigt die Suchleiste (Text „rick“). Es fehlen die Ergebnisliste (Daten-Pipeline/Layout-Rückkanal `getBoundingClientRect`, `offsetWidth`, IntersectionObserver) und Masthead-Symbole.

## Nachtrag 15: Layout-Rückkanal für nexus-vm

- `Page::run_scripts_with_layout(&mut fonts)` (nexus-shot nutzt es): bei `NEXUS_ENGINE=vm` wird vor den Skripten und nach jeder Änderung des Dokuments gestylt und gelayoutet; `VmScripting::set_layout(rects, viewport)` reicht die Boxen weiter. Skriptseitig: `__rect(node)`/`__viewport()`, daraus `getBoundingClientRect`, `getClientRects`, `offsetWidth/Height/Top/Left`, `clientWidth/Height`, `scrollWidth/Height`, `innerWidth/innerHeight`.
- `IntersectionObserver` meldet jedes beobachtete Element sofort als sichtbar, `ResizeObserver` einmal mit der aktuellen Größe; `indexedDB`-Stub schlägt asynchron sauber fehl.
- **Blocker (YouTube):** Die Seite navigiert nie zur Anfangsseite: kein `yt-navigate*`-Ereignis, `ytd-page-manager` bleibt leer, obwohl `yt-page-manager-attached` ankommt. Es fehlt außerdem `fetch`/`XMLHttpRequest` mit POST (der Modul-Fetch ist GET-only), YouTube fragt `/youtubei/v1/player` und scheitert mit `BiscottiMissingError`. Nächste Schritte: herausfinden, was die Anfangsnavigation auslöst (Kevlar-Controller, `ytAtP`/`ytAtN`), POST-Fetch im Host.

## Nachtrag 16: POST-Fetch im VM-Pfad

- `nexus_js::set_http_fetch` (blockierender Austausch beliebiger Methode mit Headern/Body → Status/Header/Body), Native `__http`, `fetch`/`XMLHttpRequest` in `vmdom.js` nutzen es (Status, `ok`, Antwort-Header, `setRequestHeader`, POST-Body). `nexus-shot` registriert es (Log `load: POST … -> status` mit `NEXUS_JS_CONSOLE=1`).
- Ergebnis: YouTube-POSTs (`/youtubei/v1/player`, `log_event`) kommen an (aktuell HTTP 400, nicht fatal); `BiscottiMissingError` ist weg.
- Offen: die Ergebnisliste der Suchseite rendert weiterhin nicht (kein `yt-navigate*`, `ytd-page-manager` leer); Fenster-App kennt `set_http_fetch` noch nicht.

## Nachtrag 17: Timer-Schleife wartet auf einmalige Timer (YouTube navigiert)

- Ursache der leeren Seite: `run_scripts_with_layout` brach ab, sobald gerade kein Timer fällig war, obwohl Einmal-Timer in der Zukunft anstanden. YouTubes Lifecycle-Scheduler (`parkOrScheduleJob`, Zustände initialized→rendering→rendered) hängt an verzögerten Jobs und kam deshalb nie voran.
- Fix: `__nextTimer` (prelude.js) / `Vm::next_timer` / `VmScripting::next_timer_in`; die Schleife schläft bis zum nächsten Einmal-Timer (max. 50 ms je Schritt), Intervalle halten sie nicht wach; Gesamtbudget bleibt 8 s.
- Ergebnis: `yt-navigate-finish` kommt, DOM 2304 → 5532 Knoten; Burger-Menü, Logo, Suchsymbol, Löschen-Kreuz und Chip-Platzhalter sind sichtbar.
- Offen: Ergebnisliste (Video-Karten) fehlt noch; Meldung `ytd-watch-flexy.connectedCallback` (Error-Objekt), `Polymer::Attributes: couldn't decode Array as JSON: [[shownItems]]`; Anmelden-Knopf/Rechte Kopfleiste noch nicht sichtbar.

## Nachtrag 18: `host.shadowRoot` für ShadyDOM

- Ursache des falschen Layouts (Skelett-CSS `ytd-masthead.shell` aktiv, winziges Logo): YouTubes `@query`-Dekoratoren lesen `shadowRoot` am **unverpackten** Element (`ShadyDOM.inUse=false` ⇒ `wrap` = Identität), das Polyfill hält die Wurzel aber am Wrapper. `this.background` war `undefined`, `attached` brach ab, `shell` wurde nie entfernt.
- Fix: Accessor `Node.prototype.shadowRoot` in `vmdom.js`, liefert `ShadyDOM.wrap(this).shadowRoot`.
- Ergebnis: Logo, Burger-Menü, Suchleiste sitzen richtig; Ergebnisliste/Anmelden-Knopf/Guide weiter offen.

## Nachtrag 19: Suchergebnisse erscheinen

- `data` gehört nur zu Text-/Kommentarknoten: eigener Prototyp `__CDataProto` (erbt vom Knoten-Prototyp), `'data' in element` ist jetzt `false`. Polymers Resin-Sanitizer behandelte sonst jedes `data`-Binding eines Custom Elements als unsicheren Wert (`Failed to sanitize attribute`).
- `document.all` ist ein wahrheitswertiges Ersatzobjekt: YouTube prüft `!m && m !== document.all`; ohne Objekt wurde `undefined` fälschlich sanitisiert (`hidden="undefined"`).
- Ergebnis (Schnellbuild): Chips, Titel, Kanäle, Zusammenfassung, Abonnieren-Knopf, Filter sichtbar; ~8900 Knoten. Es fehlen Vorschaubilder und Avatare, rechts oben bleiben drei Skelett-Kreise (Anmelden/Einstellungen), Lauf dauert 10–23 s (stark schwankend, Timer-Rechenzeit).
- Offen: `load is not a function` (`audioFeedbackHolder`, Voice-Search-Manager), `Unexpected token in JSON` (Attribut-Deserialisierung), Bilder laden/anzeigen, Laufzeit.

## Nachtrag 20: Vorschaubilder, Observer, Medien-Abruf

- `IntersectionObserverEntry` hat jetzt `intersectionRatio` & Co. am Prototyp: YouTubes `intersection-observer`-Polyfill erkennt nativen Support und ersetzt `window.IntersectionObserver` nicht mehr (der Polyfill sah in unserer Umgebung nie "sichtbar", die Thumbnails bekamen kein `src`).
- `<img src>` meldet asynchron `load` (+ `complete`, `naturalWidth/Height`): Wiz-Komponenten (`ytCoreImageHost`) sind per CSS `visibility:hidden`, bis das Ereignis kommt. Die Pixel lädt weiterhin der Host nach den Skripten.
- `fetch`/XHR lehnen `googlevideo.com`/`/videoplayback` sofort ab. Vorher blockierte der Vorschau-Player den Skript-Thread 2×10 s im synchronen Netz-Aufruf (jeder zweite Lauf dauerte 23 s statt 10 s). `nexus-shot` loggt Netz-Aufrufe jetzt mit Dauer.
- Offen: rechte Kopfleiste (Anmelden/Mikrofon) erscheint nur in manchen Läufen, Avatare (`yt-img-shadow` ohne `src`), restliche ~10 s Skriptzeit (Interpreter), `load is not a function` (Voice-Search).

### Nachtrag 21 – MutationObserver, Medien-Stubs, Icon-Tuning
- `vmdom.js`: echte `MutationObserver`-Implementierung (childList/attributes/characterData, Zustellung per Microtask; Wrapper um DOM-Mutatoren und Setter). Grund: YouTubes Effekt-Scheduler (`$P`/`HNf`) flusht über ein beobachtetes Textknoten-Update; ohne Zustellung liefen `yt-img-shadow`-Effekte nie (keine Avatare).
- `HTMLMediaElement`-Stubs `load/play/pause/canPlayType` (die Sprachsuche rief `load()` auf).
- Mit laufenden Effekten verhungern YouTubes Idle-Jobs (Priorität 0, u. a. Icon-Laden) im Scheduler, solange unser Interpreter die höheren Prioritäten beschäftigt hält. Abhilfe: `yt.config_.EXPERIMENT_FLAGS` wird beim Setzen um `wil_icon_render_when_idle=false` und `wil_icon_load_immediately=true` ergänzt (Seiten-eigene Flags, siehe Kommentar in vmdom.js). Auf lange Sicht hilft nur ein schnellerer Interpreter.
- Offen: `caches`/CacheStorage-Stub (ein Stub verschlechterte die Seite stark, daher nicht gesetzt), `Unexpected token in JSON` bei Polymer-Attributen, player-/guide-/search-POST liefern 400 (`BiscottiMissingError`), Anmelden/Drei-Punkte rechts oben fehlen noch.

### Nachtrag 22 – parallele Netzabrufe
- `fetch`/`XMLHttpRequest` (asynchron) laufen jetzt auf eigenen Threads: `__httpStart` startet, `__httpTake` liefert fertige Ergebnisse, `__pumpHttp` (vmdom.js) ruft die Callbacks; `run_due_timers` pumpt, `next_timer_in` pollt (1 ms) solange Abrufe offen sind (`vmhost::http_open`). Synchrone XHR blockieren weiter (`__http`).
- Messung (Schnellbuild, Suchseite): ~11 600 statt ~9 000 Knoten und 78 statt 55 Icons im gleichen 8-s-Budget. Anmelden/Drei-Punkte rechts oben kommen weiter zu spät: Interpretertempo ist der Engpass.

### Nachtrag 23 – Tempo (Profiler, Strings, Timer, Skriptladen)
- `NEXUS_VM_PROF=1`: Sampling-Profiler in `vm.rs` (Funktion + Opcode, alle 3 s ein Bericht auf stderr). Wartezeit der Timer-Schleife landet bei `__runJobs`/`__nextTimer` – nicht mitzählen.
- Strings: ASCII-Flag pro String (`Vm::ascii`), `length`/Index/`charAt`/`charCodeAt`/`indexOf`/`includes`/`slice`/`substring`/`substr` ohne UTF-16-Umwandlung (vorher O(n) pro Aufruf); Ein-Zeichen-Strings werden geteilt. Native Aufrufe kopieren die Argumente nicht mehr. Schneller Hasher (Fx) für interne Tabellen.
- Prelude: Timer als nach Fälligkeit sortierte Liste (statt zweimal die ganze Liste pro Schleifenlauf), Microtask-Warteschlange ohne `shift()`.
- vmdom: Custom-Element-Suche nativ (`__ceFind`/`__ceName`, statt Selektor mit hunderten Namen), Skripte aus `<script src>` laden auf eigenem Thread (`@script` in `__httpStart`).
- Messung (Schnellbuild, Suchseite, gleiches 8-s-Budget): Knoten im DOM ~9 000 → ~16 500.
- Offen: `arrayIter` kopiert das Array (Iteratoren), `go` = Parse/Compile großer Skripte (~6 %), String-`+=` ist quadratisch (20 000 Anhänge ≈ 190 ms), Inline-Caches für Eigenschaftszugriffe, Bytecode-Cache.

## Nachtrag 24 – VM-Tempo/Speicher (Env-Pool, Promise, Rope-Strings)
- `env_pool`: `Rc<Env>` werden bei `Return` wiederverwendet; `PromiseCore` ohne Executor/Closures; Promise-Ketten ~3× schneller.
- Setter-Suche in `set_prop` nur für Schlüssel, die je Accessor waren (`accessor_keys`).
- `Function.prototype.call/apply` inline im `Op::Call`.
- Strings: `VStr::{Own, View}` mit gemeinsamem `Buf` – Anhängen (`a + b`, ≥256 B) schreibt in-place in freie Kapazität. 20k-Konkatenationen 185 → 3 ms; RSS der Suchseite 2,2 GB → ~0,6 GB.
- Offen: ~49 000 Strings von 4–64 KB (Herkunft unbekannt, Profiler: `NEXUS_VM_PROF=1` zeigt die Größen-Buckets); Boa bleibt bei YouTube schneller (23 000 Knoten in 2,7 s); GC fehlt weiterhin.

## Nachtrag 25 – fetch mit Binär-Body, Request, Animation
- Ursache der 400er bei `guide`/`search`/`player`/`log_event`: YouTube sendet gzip-komprimierte Typed-Array-Bodies; `String(body)` machte daraus "31,139,8,…". Jetzt `bstr` → Marker `\0BIN:` + ein Zeichen je Byte, Host dekodiert (`body_bytes` in vmhost.rs).
- `Request` behält Header/Body, `Headers` nimmt Headers/Arrays; `fetch(Request)` nutzt sie.
- `Animation`-Stub (Polyfill wird übersprungen).
- Windows-Messung: VM 9,8 s bis zum Bild vs. Boa 52,7 s (nexus-shot, Suchseite); in PowerShell Variablen mit `$env:NEXUS_ENGINE="vm"` setzen.

## Nachtrag 26 – IntersectionObserver meldet echte Position
- Vorher meldete der Stub immer `isIntersecting: true` → YouTube lud per Endlos-Scroll dauernd Folgeseiten (50 983 Knoten, 2,2 GB RAM, 13+ search-POSTs). Jetzt: Prüfung gegen Viewport + `rootMargin`, Meldung nur bei Änderung, drei Nachprüfungen (0/0,7/1,4 s).
- `apps/nexus` ruft `run_scripts_with_layout` (Engine-Wahl per `NEXUS_ENGINE=vm`), nur auf Linux per `cargo check` geprüft.

## Nachtrag 27 – Garbage Collection (Mark & Sweep)
- `Vm::collect(&roots)` (vm.rs): markiert ab Global, Built-in-Prototypen und den Host-Wurzeln (`St.wrappers`, `proto`, `cdata_proto`), folgt Props, Prototypen, Array-Slots, Closure-Umgebungsketten (Rc<Env>, Besuchsmenge nach Zeiger) und Bound-Funktionen. Freie Slots in `objs`/`strs` kommen auf Free-Listen (`alloc`/`push_str` nutzen sie). Interned Strings (canon[i]==i) bleiben (der Compiler referenziert sie).
- Sicherer Zeitpunkt: nur wenn kein Skript läuft – `VmScripting::run` und `run_due_timers` rufen `collect_garbage()` bei `gc_wanted()` (live > max(150 000, 2×live nach letzter GC)). `NEXUS_VM_GC=0` schaltet ab, `NEXUS_VM_GCLOG=1` protokolliert (RSS, freigegeben, lebend, Zählung nach Art).
- Wer Werte in Rust über Aufrufe hinweg hält, muss sie als Wurzel melden (bisher nur `St` im vmhost).
- `PropVal::Accessor` hält Getter/Setter als `u32`-ObjIds (`acc_val`/`acc_id`) → `Prop` 48 → 24 Byte (`Object` bleibt 96 B).
- Messung Linux (Suchseite, 12 s): max. RSS 1507 → ~700 MB. Rest: Grundlast ~300 MB schon vor dem ersten GC (Skript-Kompilierung/Bytecode, DOM, CSS) und wachsende lebende Menge (780 k Objekte nach 12 s).

## Nachtrag 28 – Stapelreihenfolge: z-index in Nachfahren einer z-index:auto-Box
- Fehler (Fenster-App, beim Scrollen sichtbar): Der fixierte Kopfbereich (`#masthead-container`, z-index 2020) liegt in `ytd-app` (positioniert, z-index auto). Dessen positionierte Nachfahren wurden in Baumreihenfolge direkt nach der Box gemalt, ohne z-index; der später im Baum kommende Inhalt (`ytd-search`, z-index 0) übermalte den Kopf. Außerdem erstreckte sich `until` des Overlays über die ganze Seite.
- Fix in `nexus-paint/src/build.rs` (`deferred`): Nachfahren mit positivem z-index werden an ihre Stelle unter den zuletzt zu malenden Boxen des umgebenden Stapelkontexts einsortiert, der Rest bleibt in Baumreihenfolge. Negative z-index in solchen Boxen werden weiter wie 0 behandelt (bekannte Ungenauigkeit).
- Offen (nur in der Fenster-App mit deutscher IP gesehen, in der Sandbox nicht nachstellbar): Cookie-Dialog erscheint am Seitenende statt als fixiertes Overlay; Logo-Variante „YouTube DE" erscheint schwarz.

## Nachtrag 29: Inline-Styles aus Skripten (VM)
`element.style` war nur ein JS-Objekt und wurde nie ins `style`-Attribut geschrieben. Polymer setzt z. B. `position:fixed` für Dialoge (iron-fit-behavior) per Inline-Style → das Layout ignorierte es (Cookie-Dialog landete am Seitenende). Jetzt ist `style` ein schreibendes `StyleDecl` in `vmdom.js` (setProperty/removeProperty/cssText/camelCase-Accessoren, Write-Through ins Attribut). Test: `inline_style_writes_through_to_attribute`. Auf dem Nutzer-PC (EU-Variante) noch zu prüfen: Cookie-Dialog als Overlay; offen weiter: schwarzes Logo (yt-ringo2), echtes `getComputedStyle`.

## Nachtrag 30: Fenster-App mit VM interaktiv
Vorher wurde das VM-Realm nach dem Laden verworfen ("Skript nein"): keine Klicks, Timer, Events. Jetzt `nexus_js::Js` (enum Boa/Vm, `crates/nexus-js/src/js.rs`), `Page::run_scripts_live` liefert das Realm beider Engines, `apps/nexus` nutzt `Js`. VM neu: `dispatch_ex` (MouseEvent/KeyboardEvent mit clientX usw. über `__dispatchEx`), `has_listener`, `set_scroll`, `next_timer_due`. VM macht Netz selbst (kein take_requests/net_done), kein Styles-Snapshot, keine Textauswahl. Grenze: `ST` ist threadlokal, ein zweites VM-Realm auf demselben Thread (zweiter Tab) ersetzt den Zustand des ersten. Ungeprueft auf dem Nutzer-PC: Klicks im Fenster (Logo, Suche, Cookie-Dialog nicht anklicken), Dialog sitzt noch links statt mittig (kein style/opened-Attribut am tp-yt-paper-dialog im Dump).

## Nachtrag 31: Scope-Klassen, Flex-Überlauf, NEXUS_EVAL fuer die VM
- Polymer/ShadyCSS: Komponenten-CSS selektiert `tag.style-scope.scope` (z. B. `ytd-video-renderer.ytd-item-section-renderer{margin-top:16px}`, `yt-chip-cloud-chip-renderer.yt-chip-cloud-renderer{margin}`). Dynamisch eingefuegte Knoten (Videos, Chips) bekamen die Klasse nie → keine Abstaende. `vmdom.js` `scopeAdded()` vergibt beim appendChild/insertBefore/replaceChild die Klasse `style-scope <scope des Elternknotens>`.
- Flex: `align-items:center`/`flex-end` mit Kind groesser als Container ueberragt jetzt wie im Standard an beiden Seiten (vorher auf 0 begrenzt) → Loesch-X im Suchfeld sass zu tief. Test `centered_item_larger_than_the_container_overflows_on_both_sides`.
- `NEXUS_EVAL=<datei>` laeuft jetzt auch mit `NEXUS_ENGINE=vm` (nexus-shot), Ausgabe `eval: ...`.
- Offen: Masthead-Skeleton (graue Kreise) bleibt, bis die Topbar-Buttons gestampt sind; das ist ein niedrig priorisierter Job des Kevlar-Schedulers und kommt in der VM erst nach ~10-14 s (mit 8 s Budget fehlt "Anmelden"). Gehoert zum Thema Ladezeit.

## Nachtrag 32: Suchleiste gleich hoch wie der Mic-Button
- Flex: Ein auf `auto` hoehe gestrecktes Item in einem einzeiligen Row-Container mit definiter Hoehe gibt diese Hoehe an seine Kinder weiter (`forced_height` in `layout.rs`/`block.rs`/`flex.rs`); `height:100%` darin loest jetzt auf (Suchfeld war 28 statt 40 px hoch). Test `percentage_height_inside_a_stretched_item_resolves`.
- UA-CSS: `button` ist `inline-flex` (column, zentriert), sein Inhalt sitzt wie in Chrome mittig, wenn der Button hoeher ist (Lupe im Such-Button). `form_controls_are_inline_block` entsprechend angepasst.

## Nachtrag 33: Fenster malt vor dem Settlen
- `Page::run_scripts_live` (Fenster-App) wartet bei der VM nicht mehr bis zu 8 s auf die Timer-Schleife: Skripte + `load`, dann Rueckgabe; die App arbeitet die Timer pro Frame in 12-ms-Scheiben ab (`run_due_timers_within` mit Budget fuer die VM, `__runTimers(now, limit)`), die Seite baut sich sichtbar auf. nexus-shot bleibt beim Settlen (`NEXUS_JS_BUDGET_MS`, Default 8 s). Sobald `NEXUS_JS_BUDGET_MS` gesetzt ist, gilt es auch im Fenster.
- Timer-Verwaltung (prelude.js): Zaehler fuer Einmal-Timer und Aufraeumen abgebrochener Timer in `__nextTimer`.
- Diagnose: `NEXUS_JS_CONSOLE=1` zeigt "waiting X ms" (Schlafzeit der Schleife). Messung Suche "rick": 229 von 10 000 ms Warten → die VM ist rechenlimitiert (~14 M Ops/s), Netz spielt kaum eine Rolle. Der Sampling-Profiler zeigt Leerlauf als letzte Funktion (`__nextTimer`), nicht als echten Verbrauch.
- Fenster unter Linux testbar: `apt-get install libxkbcommon-x11-0`, dann `xvfb-run -a -s "-screen 0 1920x1040x24" skript` mit `import -window root x.png` (Beispiel /tmp/win.sh). Im Fenster ist das Logo schwarz (Variante `yt-ringo2`?), in nexus-shot rot: offen.

## Nachtrag 34: Fenster-App lieferte kein Skript-`fetch` (schwarzes Logo)
Ursache fuer schwarzes Logo, fehlende Icons und fehlende Seitenleiste im Fenster: `apps/nexus` setzte nur `set_module_fetch`, nicht `set_http_fetch` fuer die VM (nexus-shot schon). YouTubes Icon-Manager laedt SVG-Icons per `fetch`; schlaegt das fehl, faellt er auf die einfarbige Maske (`-webkit-mask` + `background-color: currentcolor`) zurueck → schwarzer Klotz. Jetzt gesetzt (`NEXUS_JS_CONSOLE=1` zeigt `load: GET ...`). Geprueft unter Xvfb: Logo rot, Seitenleiste, Haken rund.

## Nachtrag 35: Hasher + Benchmarks, Messbefunde zur Optimierung
- `FxHasher`/`FxMap`/`FxSet` (nexus-vm, exportiert) ersetzen SipHash in GC-Sets und in `vmhost` (`ST.wrappers`, `rects`). `examples/bench.rs` hat jetzt 8 Programme (fib 30 ≈ 300 ms, Schleife 10M ≈ 1,3 s, Closures 1M ≈ 200 ms).
- Versuch: Eigener-Property-Schnellpfad für `GetGlobal`/`SetGlobal` – kein messbarer Gewinn, verworfen. Der Index (`Object::find`) ist schon ein Fx-HashMap.
- Befund Code-Cache: Kompilieren des 9,5-MB-Bundles dauert nur ~0,4 s → Cache lohnt kaum. Die Zeit steckt im Interpretieren (~14 M Ops/s); echter Gewinn bräuchte Inline-Caches/kleineres Objektlayout (größerer Umbau).

## Nachtrag 36: Kürzerer Bytecode (Interpreter ~25 % schneller bei Schleifen)
- Befund: eine einfache Schleife brauchte 19 Ops/Durchlauf bei ~5 ns/Op. Die Op-Zahl war das Problem, nicht Property-Zugriffe (Inline-Caches würden hier kaum helfen).
- `compile.rs::expr_discard`: Ausdrucksanweisungen, For-Init und For-Update mit `x = …`, `x += …`, `x++`/`x--` auf einer Variable emittieren kein `Dup`/`Pop`/`ToNum` mehr.
- `FnCtx::emit` verschmilzt Vergleich + `JumpIfFalse` zu `JumpIfNotLt/Gt/Le/Ge/StrictEq/StrictNe`; `here()` setzt eine Barriere (`barrier`), damit kein Sprungziel zwischen den beiden Ops verloren geht (Test `fused_compare_jumps_keep_semantics`).
- `NEXUS_VM_DISASM=1` gibt den Bytecode jeder Funktion aus. Bench: loop-in-fn 10M 990 → ~725 ms, loop 10M 1240 → ~970 ms.
- Nicht gebracht (verworfen): Zahlen-Schnellpfade in `Add/Lt/…`, Global-Schnellpfad. Nächste Kandidaten: Frame-Zugriff aus der Dispatch-Schleife heben, Register-Bytecode.

## Nachtrag 37: Titelzeile zeigt die Skript-Engine
- Titel endet immer mit `Skript: Nexus-VM | Boa | aus` (vorher nur mit `NEXUS_MEM=1`). `NEXUS_JS_CONSOLE=1` loggt `click: node N (tag) js=…`. Unter Xvfb verifiziert: Klick auf einen Video-Titel löst die SPA-Navigation (`/browse`) aus.

## Nachtrag 38: Klicks auf fixed-Overlays (Cookie-Dialog)
- Ursache für „Klick auf Dialog-Button trifft den Backdrop": `hit_test_scrolled` prüfte `fixed`/`sticky`-Boxen strikt in umgekehrter Baumreihenfolge, ohne `z-index`. Jetzt nach `z-index` absteigend, bei Gleichstand spätere zuerst (`crates/nexus-paint/src/hit.rs`). Test `fixed_boxes_are_hit_by_z_index_not_by_tree_order`.
- Nicht auf dem echten EU-Dialog verifizierbar (keine EU-IP); Prüfung durch den Nutzer: Klick-Log `click: node … (tag)` sollte nicht mehr `tp-yt-iron-overlay-backdrop` zeigen, wenn auf den Dialog geklickt wird.

## Nachtrag 39: Treffertest folgt der Malreihenfolge (auch mit fixed-Boxen)
- Nachtrag 38 reichte nicht (Klick traf weiter `tp-yt-iron-overlay-backdrop`). `hit_test_scrolled` läuft jetzt in einem Durchgang in Malreihenfolge; eine verankerte (`fixed`/`sticky`) Box wird mit um ihren Anker verschobenem Punkt (`Task::SetY`) durchlaufen. Damit liegt eine positionierte Box mit höherem `z-index` auch über einem späteren `fixed`-Hintergrund. Test `a_positioned_box_above_a_fixed_backdrop_is_hit`.
- `NEXUS_JS_CONSOLE=1`: Klick-Log zeigt zusätzlich `chain:` (Elternkette mit id/class). Falls es weiter den Backdrop trifft: Kette und `NEXUS_DUMP_STYLES` auswerten (Positionen/z-index von Dialog und Backdrop).

## Nachtrag 40: Diagnose Cookie-Dialog (Stapelreihenfolge)
- Befund aus dem Nutzer-Log: Klick trifft `tp-yt-iron-overlay-backdrop` (Kind von `body`, Klasse `opened`); im Screenshot ist der Dialog grau, also vom Backdrop überdeckt → Mal- und Treffer-Reihenfolge stimmen überein, die z-Werte nicht (Verdacht: Dialog bekommt `z-index` nicht, iron-overlay-manager setzt ihn inline).
- `NEXUS_JS_CONSOLE=1`: Klick-Log druckt zusätzlich `positioned:`-Zeilen (alle positionierten Boxen am Punkt mit position, z-index, anchor, Rechteck). Test `numeric_z_index_is_written_to_the_style_attribute`.

## Nachtrag 41: getComputedStyle mit CSS-Anfangswerten (Cookie-Dialog zentrieren)
- Befund (Nutzer-Log, `positioned:`-Zeilen): Der `tp-yt-paper-dialog` war nicht positioniert (nicht in der Liste), Backdrop `fixed` z=2201, Drawer z=2030 → Dialog liegt im Fluss links oben unter dem Backdrop. Ursache: iron-fit prüft `getComputedStyle(el).top !== 'auto'`; unser Stub lieferte `undefined` → „schon positioniert" → `center()` lief nie (kein `position:fixed`, kein `style`-Attribut, kein z-index).
- `vmdom.js`: `getComputedStyle` liefert CSS-Anfangswerte (`top/left/right/bottom: auto`, `max-*: none`, `min-*: 0px`, Margins/Paddings `0px`, `z-index: auto` …), inline gesetzte Werte überschreiben; `getPropertyValue('max-width')` mit Bindestrich. Test `computed_style_reports_css_initial_values_and_inline_overrides`.
- Weiterhin Stub: Werte aus Stylesheets (Position/Größe echt) kommen nicht an; dafür müsste `style_snapshot` in die VM (Punkt 6 der Liste).

## Nachtrag 42: Klicks im Cookie-Dialog, Dialog-Zentrierung

- `nexus-paint/src/hit.rs`: `deferred()` sortiert verschachtelte positionierte Nachkommen (z>0) wie `build.rs` per `z_of` ein. Vorher traf der Klick den späteren Backdrop statt den Dialog, der unter `ytd-app` (absolute, z auto) hängt. Test `a_fixed_dialog_inside_a_positioned_parent_is_above_a_later_backdrop`.
- Layout-on-demand für Skripte: `vmhost::install_layouter` / `Js::with_layouter` (max. 8 Neuberechnungen pro Aufruf). `getBoundingClientRect`/`offsetWidth` nach einer DOM-Änderung lösen Restyle+Layout aus (iron-fit misst sonst Breite 0 und zentriert falsch). Test `measuring_after_a_change_asks_the_layouter`.
- `apps/nexus`: Helfer `with_js` (Timer, Klick, Tasten). Noch ohne Layouter: focus_change, input/change, run/eval.
- `nexus_engine` re-exportiert `Document`.

## Nachtrag 43: echtere Klick-Ereignisse
- Klick sendet jetzt pointerdown/mousedown/pointerup/mouseup/click mit `detail=1`, `which=1`, `buttons`, `screenX/Y` (Polymer-`tap` hält Klicks ohne `detail` für synthetisch). Hintergrund: im EU-Cookie-Dialog trafen Klicks die Buttons (js=true), lösten aber nichts aus. Ob das die Ursache war, ist ungeprüft (kein EU-Dialog unter Linux). `NEXUS_JS_CONSOLE` loggt zusätzlich `default prevented by script`.

## Nachtrag 44: Cookies und Navigation aus Skripten (VM)
- Ursache der wirkungslosen Cookie-Buttons: in der VM war `document.cookie` eine leere Eigenschaft (kein Cookie-Speicher) und `location.reload/assign/replace` taten nichts. YouTubes `saveConsentAction` setzt per Skript das SOCS-Cookie und lädt neu.
- `document.cookie` liest/schreibt jetzt den echten Cookie-Speicher (`bridge::cookie_read/cookie_write` über die vorhandenen Hooks, `__cookieGet/__cookieSet`).
- `location.href = …`, `assign`, `replace`, `reload` -> `__navigate`; nur nach `finish_loading` (Anfragen beim Laden werden verworfen). `Js::take_navigation` -> App `after_script` ruft `follow`; höchstens eine Skript-Navigation je 3 s (Schutz vor Reload-Schleifen); Log `script navigates to …` bei `NEXUS_JS_CONSOLE`.
- Weiterhin ungeklärt: der Aufruf `GET https://youtube.com/` nach dem Klick (Quelle unbekannt). Der Handler-Code für `saveConsentAction` steht weder im HTML noch im base.js, das ohne EU-Dialog geladen wird. Test `a_loaded_page_can_navigate_but_a_loading_one_cannot`.

## Nachtrag 45: Diagnose für Klicks ohne Wirkung
- Der Handler für den Cookie-Dialog liegt im nachgeladenen Modul `m=late,app` (nicht in base.js, nicht im HTML): `handleSaveConsent` -> `XJN`: setzt SOCS per `document.cookie`, `POST /upgrade_visitor_cookie?eom=1`, `POST savePreferenceUrl`, dann `location.reload()`. Im Nutzer-Log fehlt schon das erste POST: der Handler läuft nicht an (Klick -> yt-button-shape `onTap` -> `at(command)` -> `yt-action`).
- Neu: `NEXUS_JS_CONSOLE` druckt beim Klick `listeners:` (Listener entlang der Elternkette, `Js::listener_report`).

## Nachtrag 46: Diagnose Promise-Fehler und Cookies
- Listener-Bericht (Nutzer-Log): Button hat `click`, `ytd-button-renderer` `click`, `ytd-app` `yt-action`; der Handler läuft also an, es folgt aber kein `POST /upgrade_visitor_cookie`. Vermutung: eine Ausnahme im async `XJN`, von `handleSaveConsent(...).catch` still geschluckt.
- Neu (nur sichtbar mit `NEXUS_JS_CONSOLE`): `promise caught: <Fehler>` für jedes `.catch` mit Fehler, `cookie set: <Name>` für jeden `document.cookie`-Schreibzugriff.

## Nachtrag 47: Stand Cookie-Dialog (Übergabe an lokale Sitzung)
- Test auf dem PC mit `NEXUS_JS_CONSOLE=1`: Nach einem Klick auf "Alle akzeptieren" erscheint weder `cookie set: SOCS` noch ein `promise caught` noch ein Netzwerkaufruf. `handleSaveConsent`/`XJN` (siehe Nachtrag 45) läuft also gar nicht an. Der Bruch liegt zwischen dem Klick und `handleSaveConsent`.
- Kette laut `m=late,app` (8,8 MB, nicht im HTML; Linux liefert ohne EU-Dialog dieselbe Datei: `https://www.youtube.com/s/_/ytmainappweb/_/js/k=ytmainappweb.base_module_set.en_US.dzSTHEWgQDo.2021.O/am=AAAAAACAAAAABEBq/d=1/exm=base/ed=1/rs=AGKMywFNG-JAYM3xX2Kku50tsBfFZYc4fA/m=late,app`): Button `click` -> `UlV` ruft `onTap` -> `at(command,{form:{element,event}})` -> `yt-action` -> `actionMap {"yt-save-consent-action":"handleSaveConsent"}` des Elements `ytd-consent-bump-v2-lightbox` (`registerActionMap`).
- Nächster Schritt: in dieser Kette prüfen, wo es abbricht (Listener am Button/`ytd-button-renderer` sind vorhanden, `ytd-app` hört auf `yt-action`). Mit `NEXUS_JS_EVAL` + F9 kann beliebiges JS in der Seite laufen.
- Die Cookie-Entscheidung im Dialog trifft der Nutzer selbst; keine Einwilligung automatisch setzen.

## Nachtrag 48: Cookie-Dialog gelöst (lokal auf echtem YouTube geprüft)
- Ursache: Alle Knoten teilen sich `__NodeProto`, deshalb war `div instanceof DocumentFragment` wahr. YouTube ruft die Lebenszyklen seiner Elemente selbst auf (gepatchtes `appendChild`/`removeChild`); beim Verschieben des Dialogs unter `ytd-app` wurde das Element für ein Fragment gehalten, nur seine Kinder wieder angemeldet, und `yt-save-consent-action`/`yt-disable-personalization-action` hatten keinen Handler mehr (`app.actionRouter_.actionRoutingMap`, size 0).
- Fix: `Symbol.hasInstance` in `nexus-vm` (`instance_of`), je DOM-Schnittstelle eine Prüfung nach Knotenart in `vmdom.js`; `Element`/`HTMLElement` sind jetzt eine eigene Funktion (Prototyp weiter `__NodeProto`).
- Geprüft: „Alle ablehnen“ setzt SOCS, beide POSTs gehen durch, Dialog weg, bleibt nach Neustart weg; „Weitere Optionen“ öffnet consent.youtube.com. „Alle akzeptieren“ nicht angeklickt (nur Handler registriert).
- Neu: `NEXUS_DRIVE=<datei>` steuert das Fenster ohne Maus (`<sek> click x y` / `shot a.png` / `eval a.js` / `quit`, CSS-px im Seitenbereich), siehe `apps/nexus/src/drive.rs`. Für Versuche `APPDATA` auf einen Wegwerfordner setzen, damit das echte Profil unberührt bleibt.
- Die Seite ohne Fenster (`nexus-shot`) zeigt den Dialog nicht (`hidden`), Cookie-Fehler nur im Fenster prüfbar.

## Nachtrag 49: Fenster wartete ~5 s auf fertige Netzantworten
- Ursache: `VmScripting::next_timer_due` gab bei offenen Abrufen immer „jetzt + 2 ms" zurück. Die App führt Aufgaben nur aus, wenn der Zeitpunkt vorbei ist, also nie; fertige Antworten (u. a. das Modul `m=late,app`) lagen, bis ein YouTube-Timer (5000 ms) fällig war. Die Schleife wachte dabei alle 2 ms sinnlos auf.
- Fix (`vmhost.rs`): liegt eine Antwort in `HTTP_DONE`, ist sie sofort fällig. Test `crates/nexus-js/tests/vm_http_due.rs`.
- Messung (Windows, Startseite, `NEXUS_DRIVE`-Screenshots je Sekunde): Inhalt/Dialog nach ~4 s statt 8–9 s.
- Korrektur: Die frühere Annahme hier („bis ~2–3 s wird nichts gemalt“) war falsch. Die Lade-Skripte dauern nur ~0,15 s, die Platzhalter der Seite sind schon nach ~0,6 s (warm) bzw. ~1,7 s (kalt) zu sehen. Ein zusätzliches Zeichnen vor den Skripten wurde probiert und verworfen.

## Nachtrag 50: Wo die Ladezeit jetzt bleibt
- Warmer Cache: Platzhalter nach ~0,6 s (gemessen). Inhalt nach ~3 s ist nur geschätzt (ab da schreibt das Log nichts mehr, keine Screenshots je Sekunde), und in diesem Profil war die Cookie-Entscheidung schon gespeichert (kein Dialog).
- Vermutung: Die größte Lücke im Log (~0,8 s) ist das Übersetzen und Ausführen des großen nachgeladenen Moduls auf dem UI-Thread. Vor dem Optimieren mit `NEXUS_VM_PROF` belegen.
- Nachgeladene Skripte gehen jetzt durch den Plattencache (`Client::module_text`). Spart ~3 MB Übertragung je Besuch; schneller wurde es auf schneller Leitung nicht messbar. Der Cache wird nie aufgeräumt, er wächst mit jeder neuen YouTube-Version.

## Nachtrag 51: Anmeldeseite, Watch-Seite, Profiler
- Anmeldung: Google liefert die schlanke Seite (`WebLiteSignIn`, Formular per POST). Sie war weiß (`body{opacity:0}` in `<noscript>`), der Feldrahmen 12 px hoch (Prozenthöhe im absoluten Kasten). Beides behoben; Klick und Tippen ins Feld gehen. Das Abschicken ist ungeprüft (macht der Nutzer selbst mit seinem Konto); Google kann unbekannte Browser ablehnen.
- Watch-Seite: `matchMedia` war in der VM immer `false` (einspaltig, riesiger Player), `resize` ging ans Dokument. Jetzt zweispaltig mit Empfehlungen (`media.js`, nur headless geprüft). Videowiedergabe gibt es nicht, im Player steht YouTubes Fehlermeldung (282054944; auch ohne `base.js`).
- Startseite headless (`nexus-shot`) leer und ohne Cookie-Dialog (mit und ohne matchMedia-Fix gleich); im Fenster nachgeprüft in Ordnung (Dialog nach 4 s, Watch-Seite zweispaltig). Also eine Eigenheit von `nexus-shot`.
- Ferngesteuerte Fenster (`NEXUS_DRIVE`) nehmen keinen Fokus und ignorieren echte Maus und Tastatur, damit Eingaben des Nutzers nicht im Test landen.
- Verdacht für die Anmeldung: nach einem Klick ins Feld ist `document.activeElement` für die Skripte noch leer.
- Der VM-Profiler zählte Leerlauf der zuletzt gelaufenen Funktion zu (`__nextTimer` schien teuer). Jetzt behoben. Verbleibend: Übersetzen der großen Module (~0,5 s: 9,6 MB 321 ms, 3,3 MB 168 ms) und das Ausführen selbst. Ideen: Funktionsrümpfe erst beim ersten Aufruf übersetzen; übersetzte RegExps zwischenspeichern (~70 ms). An V8 (Brave) kommt ein Interpreter ohne JIT nicht heran.

## Nachtrag 52: Anmeldung von Google abgewiesen
- Nutzertest: nach „Weiter“ kommt `signin/rejected` („Browser unterstützt JavaScript nicht“).
- Ein echter Fehler davon ist behoben: Nexus löste vor dem Abschicken nie `submit` aus, `bgresponse` ging als `js_disabled` raus (`announce_submit`).
- Auch mit Ereignis liefert Googles Browser-Prüfung (BotGuard) in der VM nur einen Fehlerbericht (`FNL…NaN…[object Object]`). Diese Prüfung ist Googles Missbrauchsschutz; sie wird nicht nachgebaut oder ausgetrickst. OAuth meldet nicht auf youtube.com an (nur API-Zugriff). Stattdessen (vom Nutzer gewählt): `nexus --import-cookies <cookies.txt | cookies.json>` übernimmt den Export aus einem anderen Browser (`crates/nexus-net/src/import.rs`). Nexus muss dabei geschlossen sein, sonst überschreibt es `cookies.json` beim Beenden. Vom Nutzer bestätigt (18.12.2026): angemeldet, persönliche Startseite. Offen dabei: (behoben: CSS `fill` erreicht jetzt Inline-SVGs, vorher waren Icons im dunklen Design schwarz; nur das `fill` des `<svg>` selbst, Regeln auf Pfade darin wirken noch nicht. Dunkles Design headless testen: `NEXUS_COOKIES` mit `PREF=f6=400`); oben bleibt eine große leere Fläche (Videoanzeige, keine Videowiedergabe). Die echten Cookies des Nutzers liest man beim Testen nie.

## Nachtrag 53: Tempo im Fenster gemessen
- Suchseite, warmer Cache, bis zur ersten Videokachel (Median aus 5 Läufen): 2,84 s. Davon ~1,1 bis 2,2 s Netz und Start (schwankt), ~1,7 s Skripte: Übersetzen ~0,5 s (Parsen mit oxc ~0,28 s), Speicherbereinigung ~0,3 s, Rest Ausführen. Neu-Layouten nur ~50 ms.
- Übersetzte RegExps werden jetzt zwischengespeichert; in der Gesamtzeit nicht messbar (2,82 s).
- `NEXUS_GC_FLOOR=1200000` (spätere Bereinigung in den ersten 10 s): 2,63 s, Speicherspitze ~440 → ~670 MB. Noch nicht Standard: ob der Speicher das wert ist, entscheidet der Nutzer (Frage offen).
- Ideen: Funktionsrümpfe erst beim ersten Aufruf übersetzen (Schätzung: höchstens ~0,2 s); `arrayIter` kopiert je Iterator die Liste (~140.000 Aufrufe, im Schnitt 3 Einträge).
- Zwei einzelne Zeitscheiben dauern ~0,85 und ~0,65 s statt 12 ms, das Fenster reagiert dann nicht. Vermutlich Übersetzen der großen Module.
- Messen: Marke „erstes `ytd-video-renderer`" vorübergehend in `run_timers` setzen; `js_ms` von `nexus-shot` zeigt nur das Zeitbudget.

## Nachtrag 54: Skripte und CSS laden gleichzeitig; Stand V8 und Videoklick
- Klassische Skripte wurden einzeln nacheinander geholt, das CSS erst danach. Jetzt kündigt `Page::load` beides vorab an (`ResourceLoader::prefetch_page`), `NetLoader` holt beides gleichzeitig.
- Gemessen mit `nexus-shot`, YouTube-Suche, Median aus 5: Seite empfangen → Skripte, CSS, Schriften da: kalt 887 → 506 ms, warm 396 → 305 ms. Im Fenster nicht neu gemessen.
- Gleiche Rechenproben, ms (Node/V8 gegen Nexus-VM): Aufrufe 7/73, Objekte 24/123, Arrays 24/138, Texte 27/50. Echte Seiten hängen auch an DOM-Aufrufen und GC, der Abstand ist dort kleiner.
- V8 (`v8`-Crate 158.1.0) wäre eine dritte Engine hinter `NEXUS_ENGINE`; `vmdom.js` bleibt vermutlich, die nativen Funktionen aus `vmhost.rs` müssen portiert werden. Der Build lädt `rusty_v8_release_x86_64-pc-windows-msvc.lib.gz` (41,5 MB, github.com/denoland/rusty_v8): erst nach Ja des Nutzers.
- GPU liegt nicht auf dem Ladeweg (Relayout ~50 ms; Zeichnen nicht gemessen). Das Layout läuft in einem Thread, der nur für den größeren Stack da ist.
- Offen: Klick auf ein Video in der Trefferliste (ohne Anmeldung getestet) lässt die Seite leer: schwarzer Player-Kasten, `KeyframeEffect is not defined`; Platzhalter dafür reicht nicht. Direkter Aufruf der Watch-URL geht. Idee: bei Klick auf `/watch` ganz neu laden.

## Nachtrag 55: VM-Tempo aus der Cloud (18.12.2026, Linux) – Stand je Schritt
Alle Zahlen sind von Linux (Cloud, 4 Kerne), nicht von Windows. Auftrag: `docs/CLOUD-AUFTRAG.md`. Jeder Schritt hat einen Schalter, damit man vorher/nachher abwechselnd messen kann.

### Schritt 1: Code-Cache auf der Platte (fertig)
- `crates/nexus-vm/src/codecache.rs`. Der übersetzte Bytecode (alle `FuncProto` eines Skripts) wird im Cache-Ordner unter `code/` abgelegt, Schlüssel = 128-Bit-Hash des Skripttextes. Die Datei hat eine eigene Stringtabelle (die `StrId`s gelten nur in einer VM) und `Closure`-Ziele relativ zur ersten Funktion; beim Laden wird neu interniert und umgerechnet.
- Ordner: `nexus_js::set_code_cache_dir` (das Fenster nutzt `<AppData>\Nexus\cache`), sonst `NEXUS_CACHE_DIR` (so macht es `nexus-shot`). Ohne Ordner kein Cache. **Aus:** `NEXUS_CODE_CACHE=0`.
- Versionsstempel = Format-Nummer + Hash von `compile.rs`: ändert sich der Compiler, sind alte Dateien automatisch ungültig. Prüfsumme am Ende: kaputte, abgeschnittene oder fremde Dateien werden gelöscht und als Fehlgriff gezählt (Test `tests/codecache.rs`).
- Größe begrenzt: `NEXUS_CODE_CACHE_MB` (Standard 256); die ältesten Dateien fliegen zuerst (Treffer setzen die Zeit neu). Skripte unter 4 KB werden nie gespeichert.
- Große Skripte (≥ 512 KB) werden erst beim **zweiten** Mal gespeichert (`code/seen.idx`; `NEXUS_CODE_CACHE_SEEN=0` = sofort). Grund: YouTube ohne Cookies liefert das 9,8-MB-Bündel bei jedem Laden mit anderen Zufallstexten (gemessen: zwei Läufe unterscheiden sich in Zeichenketten und in `_F_toggles_initialize([...])`); es würde nur 7,4 MB Müll je Besuch schreiben.
- `NEXUS_JS_CONSOLE=1` zeigt je Skript `hit`/`miss` mit Kurzschlüssel, Dauer und (bei Treffern) wie lange das Übersetzen früher gedauert hat, und am Ende die Summe (`nexus-shot`).
- Messung (YouTube-Suche, `nexus-shot`, warm): das stabile 3,3-MB-Skript: Laden 29 ms statt Übersetzen 173 ms. Alle anderen stabilen Skripte zusammen: ~1 ms je 100 KB statt 3–5 ms. Das 9,8-MB-Bündel (341 ms) und zwei weitere (1,2 MB, 0,8 MB) wechselten **bei jedem Laden** ihren Text: ohne Cookies kein Treffer.
- **Offen, nur der Nutzer kann es prüfen:** Ob die Bündel für den angemeldeten Nutzer stabil sind. Prüfen (PowerShell, im Ordner `D:\ZMC\Nexus-rs`, Nexus vorher schließen; Fenster zweimal öffnen, jeweils nach dem Laden schließen):

```powershell
$env:NEXUS_ENGINE="vm"; $env:NEXUS_JS_CONSOLE="1"
```
```powershell
.\target\release\nexus.exe https://www.youtube.com 2> $env:TEMP\nx1.log
```
```powershell
.\target\release\nexus.exe https://www.youtube.com 2> $env:TEMP\nx2.log
```
```powershell
Select-String -Path $env:TEMP\nx2.log -Pattern "code cache" | Select-Object -ExpandProperty Line | Where-Object { $_ -match "[0-9]{3,} KB" }
```
  Steht bei den großen Skripten (über 1000 KB) in beiden Logs derselbe Kurzschlüssel (die 8 Zeichen hinter `hit`/`miss`), sind sie stabil und der Cache wirkt ab dem dritten Laden. Wechseln die Kurzschlüssel, bringt der Cache dort nichts. Die Logs enthalten nur Größen und Kurzschlüssel, keine Skriptinhalte.

### Schritt 2: Funktionen erst beim ersten Aufruf übersetzen (fertig, standardmäßig AN)
- `compile.rs`: Eine Funktion mit `function …`/Pfeil-Text ab 160 Byte in einem Skript ab 48 KB wird nur als Platzhalter (`FuncProto.lazy`) angelegt; ihr Rumpf wird beim ersten Aufruf übersetzt (`Vm::realize` in `make_frame`, der Platzhalter wird ersetzt). Dazu der Quelltext des Skripts (ein `Rc<str>` je Skript) und ein Schnappschuss der umgebenden Namensbereiche. Die Bereiche sind jetzt `Rc<HashMap>` (Kopie erst beim Ändern), ein benannter Funktionsausdruck legt seinen Namen in einen eigenen kleinen Bereich statt in den umgebenden zu schreiben.
- Beim Aufruf wird `(` + Funktionstext + `)` neu geparst und mit den eingefrorenen Bereichen übersetzt; `GetUp(Tiefe, Slot)` stimmt dadurch mit dem früheren Ergebnis überein. Eine Funktion, deren Text `arguments` enthält, wird sofort übersetzt (sie kann einen Slot in der Elternfunktion anlegen), ebenso solche mit Restparameter, Vorgabewerten oder Destrukturierung (gleiche Fehler wie vorher, sofort).
- **Schalter:** `NEXUS_LAZY=0` aus, `=1` an (ab 4 KB), `=2` immer (für Tests); `NEXUS_LAZY_MIN=<Byte>` Mindestgröße einer Funktion.
- **Zusammenspiel mit dem Cache:** Was gespeichert wird (kleine Skripte, große beim zweiten Mal) wird vollständig übersetzt, denn die Datei kann keine Platzhalter halten. Was nicht gespeichert wird (große Skripte beim ersten Sehen, Cache aus), wird lazy übersetzt. Treffer laden alles fertig.
- **Bekannter Unterschied:** Etwas, das der Compiler nicht kann (z. B. Template-Literal) in einer Funktion, die nie läuft, lässt das Skript nicht mehr beim Laden scheitern; es wirft erst beim Aufruf (`Error: unsupported …`). Echte Syntaxfehler findet weiterhin der Parser über das ganze Skript vor dem Start. Ein `break` außerhalb einer Schleife in einer Funktion kommt ebenfalls erst beim Aufruf.
- Tests: `tests/lazy.rs` (gleiche Programme eager und lazy, Closures, Schatten, benannte Ausdrücke, `this`/Pfeile/`arguments`, Schleifen, try, tiefe Verschachtelung, Fehler). Alle `nexus-vm`- und `nexus-js`-Tests laufen auch mit `NEXUS_LAZY=2 NEXUS_LAZY_MIN=0` grün.
- Messung (Linux, YouTube-Suche, `nexus-shot`, Netzcache warm, Code-Cache aus, abwechselnd je 10 Läufe; Marke = erstes `ytd-video-renderer`, neu: `NEXUS_MARK=<tag>` in `run_vm`, Zeit seit Skriptstart): Median 1320 ms (eager) gegen 1248 ms (lazy), bester Lauf 1188 gegen 1003 ms. Im Lauf werden ~2350 Funktionen übersetzt (~50 ms); höchster Speicher 802 → 737 MB. Gewinn also nur ~5 %, aber stabil. Die Seite ist gleich (Knoten 19931 / 19924, Boxen 2282 / 2285; die Schwankung kommt vom Netz).

### Schritt 3: Generationen-GC (fertig, standardmäßig AN)
- `vm.rs`: Der Objektspeicher ist jetzt `Heap` (Vec<Object> + Flags). Jeder `&mut`-Zugriff auf ein **altes** Objekt (`IndexMut`) merkt es sich (Schreibbarriere, `remembered`); so gibt es keine Stelle, an der ein Schreibzugriff die Barriere vergessen kann. Umgebungen (`Env`) tragen `old`/`dirty`: `SetUp` auf eine alte Umgebung merkt sie (`dirty_envs`); `SetLocal` braucht keine Barriere (die Umgebung des laufenden Aufrufs ist jung; wiederverwendete Pool-Umgebungen setzen die Flags zurück). Strings haben `sflags`; interned Strings sind von Anfang an alt.
- `collect_young`: markiert ab Wurzeln + gemerkten alten Objekten/Umgebungen nur Junges, gibt Unmarkiertes frei, **alle Überlebenden werden alt** (keine Alterung, deshalb ist die Merkliste danach leer). `collect_full` ist das alte Mark & Sweep, setzt alle Überlebenden auf alt. `collect()` wählt: voll, wenn alte lebende Objekte über der Schwelle liegen (wie vorher: max(150 000, 2 × lebend)), sonst jung. Jung wird fällig bei > 40 000 neuen Objekten (`NEXUS_VM_YOUNG`) oder > 80 000 neuen Strings. Wurzelregeln (Nachtrag 27) unverändert: nur die Host-Wurzeln aus `collect_garbage`, GC nur wenn kein Skript läuft.
- **Schalter:** `NEXUS_VM_GEN=0` (immer voll wie früher), `NEXUS_VM_GCLOG=1` (jetzt mit „young/full“ und Summen), `NEXUS_VM_GCVERIFY=1` (vor jedem jungen Sweep wird alles voll durchsucht; Panik, wenn etwas Erreichbares freigegeben würde). `NEXUS_GC_FLOOR` (Nachtrag 53) schiebt auch die jungen Sammlungen auf.
- Tests: `tests/gc.rs`: dasselbe Zufallsprogramm (500 Schritte, alte Objekte/Arrays/Closure-Umgebungen/Accessors/gebundene Funktionen/Strings werden mit jungen Werten beschrieben) mit und ohne Sammlungen, mit Prüfer; Mutationstest: ohne Barriere schlägt er sofort an (beide Barrieren einzeln geprüft). Auf echtem YouTube mit `NEXUS_VM_GCVERIFY=1` und `NEXUS_VM_YOUNG=8000`: 39 junge + 2 volle Sammlungen ohne Befund.
- Messung (Linux, YouTube-Suche, `nexus-shot`, 8 s Budget, Netzcache warm, Median aus 3–8 Läufen, abwechselnd): Zeit der Sammlungen insgesamt 540 → 260 ms (jung 27 × ~10 ms + voll 2 × ~55 ms statt 7 × ~77 ms); **höchster Speicher 789 → 602 MB**. Zeit bis zum ersten Videokachel unverändert (1262 → 1284 ms, Rauschen; die erste Sammlung kommt erst danach). Kerne in `examples/bench.rs` (Median aus 9, vorher/nachher): Schleife, Aufrufe, Objekte, Closures, Props, Arrays ±3 % (Rauschen), `string 200k` 27,4 → 30,8 ms (+12 %, Liste der neuen Strings). Keine Sammlung läuft in diesen Kernen, gemessen ist also nur der Preis der Barriere.
- Ungeprüft: Windows, und das Fenster (`apps/nexus`) nur über denselben Code (`collect_garbage` in `vmhost.rs` ruft `collect`).

### Schritt 4: Inline-Caches für Property-Zugriffe (gebaut, standardmäßig AUS)
- **Keine echten Shapes (Hidden Classes).** Das hätte `Object.props` und alle Stellen in `builtins.rs`/`vmhost.rs` umgebaut; Nachtrag 35/36 und der Profiler sprechen dagegen: `GetProp` + `GetMethod` zusammen sind nur ~11 % der Zeit (`NEXUS_VM_PROF=1` auf der YouTube-Suche: Call 39 %, GetProp 7,9 %, GetLocal 7,3 %, GetElem 3,7 %, GetMethod 2,9 %), selbst ein perfekter Cache brächte hier wenige Prozent. Stattdessen **Positionshinweis je Op** (`vm.rs`: `ic_get`, `ic_set`, `ic_fill_*`): Jede Funktion hat (beim ersten Lauf eines Property-Ops angelegt, 2 Byte je Op) einen Hinweis, an welcher Stelle in `props` der Schlüssel zuletzt stand, für den Eigenschaft des Objekts selbst oder des direkten Prototyps (dann nach Beweis, dass das Objekt sie nicht selbst hat). Treffer wird durch Vergleich des Schlüssels an dieser Stelle geprüft, falsche Hinweise sind also unschädlich. Nur Datenproperties, nie `length`/`prototype`; ein Op, das 15-mal neu gefüllt werden musste, gibt auf.
- Schalter: `NEXUS_IC=1` an (Standard AUS), `Vm::set_inline_caches` für Tests. `tests/ic.rs` vergleicht Programme mit/ohne (Positionswechsel, `delete`, Prototyp-Wechsel, Schatten durch eigene Property, Accessor statt Daten, Setter am Prototyp, Arrays, Funktionen); alle `nexus-vm`/`nexus-js`-Tests laufen auch mit `NEXUS_IC=1` grün.
- Messung (Linux, Median aus 9 bzw. 12 Läufen, abwechselnd): `props 1M` 155,8 → 146,1 ms (−6 %); alle anderen Kerne in `examples/bench.rs` ±1,5 % (Rauschen); YouTube-Suche bis zur ersten Videokachel 1329 → 1294 ms (−2,6 %, innerhalb des Rauschens, Streuung 1190–2070 ms). **Das ist kein belegter Gewinn, deshalb aus.** Wer es trotzdem will: `$env:NEXUS_IC="1"`.

### Schritt 5: Cranelift-JIT (fertig, standardmäßig AUS)
- `crates/nexus-vm/src/jit.rs`. Heiße Funktionen werden mit Cranelift zu Maschinencode übersetzt, Schalter `NEXUS_JIT=1`. Aufbau: der Operandenstack liegt im Stackslot des Maschinencodes (16 Byte je `Value`, das dafür `#[repr(u8)]` ist; Test `value_layout_is_what_the_native_code_assumes` hält das Layout fest), Locals liegen weiter im `Env`. Zahlen haben Schnellwege im Code (`+ - * /`, Vergleiche, verschmolzene Vergleichssprünge, `& | ^ << >> >>>` für ganze Zahlen im `i32`-Bereich, Wahrheitswert von Bool), alles andere (Properties, Aufrufe, Strings, Globals, Closures, `NewObject/NewArray`) geht über `extern "C"`-Helfer, die denselben Code wie der Interpreter benutzen.
- **Rückfall auf den Interpreter:** Eine Funktion mit einem Op ohne Übersetzung (`try/catch`, `throw`, `in`, `instanceof`, `delete`, `for-in`, `typeof x` für unbekannte Namen, Getter/Setter im Literal, RegExp, `**`, `InitElem`, `DeclareGlobal`) wird gar nicht übersetzt und bleibt im Interpreter (`JitSlot::Never`). Ausnahmen: ein Helfer meldet Status 1 (`vm.jit_exc` hält den Wert), der Maschinencode kehrt sofort zurück, der aufrufende Interpreter-Rahmen findet seinen Handler. GC läuft nie, während Skripte laufen, deshalb brauchen Werte im Maschinencode keine Wurzeln. Native Rekursion ist auf 48 Ebenen begrenzt (`JIT_MAX_DEPTH`), tiefer übernimmt der Interpreter (dort bleibt `MAX_FRAMES` 9000 / RangeError wie vorher).
- Auslöser: ab `NEXUS_JIT_THRESHOLD` Aufrufen (Standard 500), Funktionen mit Schleife ab `NEXUS_JIT_LOOP_CALLS` Aufrufen (Standard 10). **Kein OSR:** eine Funktion, die nur einmal mit einer sehr langen Schleife läuft, wird nicht schneller (und Top-Level-Schleifen auch nicht, sie laufen über Globals). `NEXUS_JIT_LOG=1` zeigt je Funktion Bau-/Übersetzungszeit, `nexus-shot` mit `NEXUS_JS_CONSOLE=1` die Summe (`jit: N functions compiled`).
- Tests: `tests/jit.rs` (11 Tests, gleiche Programme im Interpreter und mit Übersetzung beim ersten Aufruf: Arithmetik, NaN/gemischte Typen, alle Bit-Operatoren auf Grenzwerten, Schleifen, Logik, Rekursion, `this`/`new`/`bind`/`call`/`apply`, Closures über mehrere Ebenen, Properties/Arrays/Strings, Ausnahmen aus Helfern durch mehrere Ebenen, tiefe Rekursion bis RangeError, Schwellen). Alle `nexus-vm`-, `nexus-js`-, `nexus-engine`- und `nexus`-Tests laufen auch mit `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1` grün (bis auf den bekannten Linux-Fehlschlag). Dabei gefunden und behoben: `NaN <= 1` und `NaN >= 1` waren im Interpreter `true` (`less` gab bei zwei Zahlen nie „unbestimmt“); jetzt wie in JavaScript `false`.
- Messung (Linux, `examples/bench.rs`, je 5 Läufe abwechselnd, Median; Loop-Kern mit `NEXUS_JIT_LOOP_CALLS=1`): `fib(30)` 204 → 104 ms (−49 %), `loop-in-fn 10M` 621 → 115 ms (−81 %), `closures 1M` 120 → 109 ms, `forEach/map` 79 → 57 ms; `objects`, `props`, `string`, `array` ±5 % (Rauschen, dort rechnen die Helfer, nicht der Maschinencode); `loop 10M` (Top-Level, Globals) unverändert 800 ms.
- **Auf der Seite bringt es nichts:** YouTube-Suche bis zur ersten Videokachel (`NEXUS_MARK`, Linux, Code-Cache aus): ohne JIT 1215–1380 ms. Mit JIT (Schwelle 30, Schleifen beim ersten Aufruf): 2270 ms, weil ~1040 Funktionen übersetzt wurden (~0,85 ms je Funktion, Cranelift braucht ~10 µs je Op und das ist unabhängig von `opt_level`). Mit Standard-Schwellen (500/10): 292 Funktionen, 112 ms Übersetzung, Seite 1323–1387 ms; mit Schwelle 2000: 82 Funktionen, 33 ms, 1094–1427 ms. Also kein belegter Gewinn; Seitencode besteht aus kurzen Funktionen, die meist Helfer/DOM aufrufen. **Deshalb aus.** Wer rechenlastigen Code laufen lässt: `$env:NEXUS_JIT="1"`.
- Windows: `cargo check --target x86_64-pc-windows-msvc -p nexus-vm` baut durch (Cranelift ist reines Rust; die Signaturen nehmen die Aufrufkonvention der Ziel-ISA, also Win64 dort, wie `extern "C"`). **Nicht gelaufen**, nur gebaut. Das Fenster hat auf Windows 1 MB Stack im Hauptthread: 48 native Ebenen sind kleiner als die bestehenden 160 verschachtelten Interpreter-Läufe, aber ungeprüft.

### Zusammenfassung Nachtrag 55 (alles Linux-Zahlen, nichts auf Windows gelaufen)
| Schritt | Schalter zum Abschalten | Standard | Gemessen (Linux) |
|---|---|---|---|
| 1 Code-Cache | `NEXUS_CODE_CACHE=0` | an | stabiles 3,3-MB-Skript: Laden 29 ms statt 173 ms; YouTubes große Bündel ändern sich bei jedem Laden (ohne Anmeldung), Treffer dort offen |
| 2 Lazy | `NEXUS_LAZY=0` | an | erste Videokachel 1320 → 1248 ms, Speicher 802 → 737 MB |
| 3 Generationen-GC | `NEXUS_VM_GEN=0` | an | GC-Zeit 540 → 260 ms, Spitzenspeicher 789 → 602 MB |
| 4 Inline-Caches | `NEXUS_IC=1` schaltet ein | aus | −6 % nur bei `props`, Seite im Rauschen |
| 5 JIT | `NEXUS_JIT=1` schaltet ein | aus | `fib` −49 %, Schleife in Funktion −81 %, Seite kein Gewinn |
- Ungeprüft auf Windows und im Fenster: alles. Das Fenster nutzt denselben Code (`Vm::new` liest die Schalter, `browser_client` setzt den Cache-Ordner).

## Nachtrag 56: Wohin die Ladezeit wirklich geht + kleine Gewinne (19.12.2026, Linux)
Auftrag des Nutzers: „mit Brave mithalten“. Zuerst gemessen, wo die Zeit hingeht (YouTube-Suche, `nexus-shot`, Zeitstempel je Zeile, Linux, Cloud):

| Phase | ungefähr | Anmerkung |
|---|---|---|
| HTML + CSS + Skripte holen | 0,9 s | das HTML kommt ~0,7 s lang über die Leitung (Server baut es beim Senden); Skripte/CSS werden erst geholt, wenn das HTML ganz da ist |
| Skript-Umgebung starten, stylen, layouten | 0,1 s | `VmScripting::new` übersetzt vmdom.js/media.js (mit Code-Cache billiger) |
| erste Skripte laufen | 0,1 s | |
| **großes Modul (`m=late,app`, 9,5 MB) laden** | **0,55 s** | `import()` holt es **blockierend** (`set_module_fetch`); YouTubes Server braucht ~0,65 s bis zum ersten Byte (curl: ttfb 0,64 s, 2 MB über die Leitung). Die URL (`am=`/`rs=`) steht nicht im HTML, ein Vorabholen ist ohne Ausführung nicht möglich |
| Übersetzen + Ausführen des Moduls | 0,3–0,4 s | Parsen 144 ms, Übersetzen ~90 ms |
| Rest bis zur ersten Videokachel (Promises, Polymer, Icons per Netz) | 0,6 s | Icons (SVG) einzeln je ~200 ms Netz |

Ergebnis: **über die Hälfte der Zeit ist Netz/Server, nicht Rechnen.** Ein schnellerer JS-Kern (JIT, Inline-Caches) kann daran wenig ändern; deshalb brachten Schritt 4 und 5 auf der Seite nichts.

Gebaut (alle mit Test, kleiner Gewinn):
- **Große Regexps erst bei Gebrauch übersetzen** (`LazyRegex`, ab 1000 Byte Muster; kleine weiter sofort, damit Syntaxfehler am Literal fliegen). Die HTML-Entity-Regexp (18 KB) brauchte 90 ms zum Übersetzen und wird auf der Seite nie benutzt. Aus: `NEXUS_REGEX_LAZY=0`. Test `tests/regexp_lazy.rs`.
- **Große Skripte vorab parsen** (`nexus_vm::preparse`, aufgerufen im Download-Thread von `__httpStart`): der 9,5-MB-Baum wird neben dem Skript-Thread geparst und beim Übersetzen übernommen („parsed … (ahead of time)“ mit `NEXUS_VM_PROF=1`). Der Schlüssel ist der Hash des Textes (wie beim Code-Cache), ein Baum für anderen Text wird nie benutzt; Syntaxfehler meldet weiter der normale Weg. Aus: `NEXUS_PREPARSE=0`. Test `tests/preparse.rs`.
- **HTTP-Ergebnis in zwei Teilen** (`__httpTake` liefert `[id, head, body]` statt eines zusammengeklebten Strings, den das Skript wieder zerschneiden musste): spart zwei Kopien/UTF-16-Umwandlungen je 10-MB-Skript.
- **`Array.prototype.slice/indexOf/lastIndexOf/includes` kopieren nicht mehr das ganze Array** (nur den Bereich bzw. gar nicht).
- Profiler (`NEXUS_VM_PROF=1`) zeigte nach Schritt 2 falsche Namen (Platzhalter wurden freigegeben); jetzt eigene Namenstabelle. Er listet 30 Natives. `NEXUS_MARK` druckt jetzt auch die Wartezeit. Fehler beseitigt: `is_stored` im Code-Cache suchte im falschen Ordner (nur Vorabparsen betroffen).
- Messung (abwechselnd je 10 Läufe, Zeit bis zur ersten Videokachel, `NEXUS_PREPARSE=0 NEXUS_REGEX_LAZY=0` gegen Standard): Median **1634 → 1568 ms (−4 %)**. Die Maschine schwankt stark (derselbe Test gab an anderen Tagen 1200–1400 ms, die Streuung allein ist ±150 ms), also nur ein kleiner Gewinn.

**Was als Nächstes wirklich etwas brächte (nicht gebaut, geschätzt):**
1. HTML **streamen** und Skripte/CSS schon beim Eintreffen des `<head>` laden (~150–250 ms).
2. `import()` **nicht blockierend** machen (Download im Hintergrund-Thread, Ereignisschleife läuft weiter); ob die Seite in den 0,55 s etwas Nützliches tun kann, ist ungeprüft.
3. Icons (SVG) bündeln/vorladen/cachen, mehr parallele Verbindungen, HTTP-Cache mit Validierung (zweiter Besuch).
4. Start der Skript-Umgebung (`VmScripting::new`) als vorbereiteter Zustand statt jedes Mal zu übersetzen.

## Nachtrag 57: Bauliste „wie Brave/Chrome“ (Wunsch des Nutzers, 19.12.2026) – Stand je Punkt
Der Nutzer will diese acht Punkte der Reihe nach eingebaut haben. Jeder Punkt: eigener Commit, Schalter zum Abschalten, Test, Messung (abwechselnd, Median), ehrlich melden wenn es nichts bringt. **Diese Liste nicht verlieren; Stand hier eintragen.**

| # | Punkt | Stand |
|---|---|---|
| 1 | HTML streamen + Preload-Scanner (Skripte/CSS/Fonts/Bilder starten, sobald der `<head>` da ist; früh zeichnen) | **Teil gebaut:** Scanner für Skripte + CSS, schaltbar mit `NEXUS_PRELOAD=0`; gemessen Gesamtzeit der YouTube-Suche 3058 → 2749 ms (−10 %, Median aus 8, Linux). Fonts/Bilder vorab und frühes Zeichnen (Seite schon vor dem Ende des HTML bauen) sind noch offen |
| 2 | HTTP/2 (und /3), Verbindungen wiederverwenden, mehr parallele Anfragen, TLS-Wiederaufnahme | **HTTP/2 gebaut** (`NEXUS_H2=0` schaltet ab): Gesamtzeit YouTube-Suche 2896 → 2588 ms (−11 %, Median aus 8 abwechselnden Läufen, Linux, über den Sandbox-Proxy). HTTP/3 und TLS-Wiederaufnahme-Messung offen (rustls nimmt Sitzungen von sich aus wieder auf, nicht einzeln belegt) |
| 3 | Skripte schon beim Herunterladen auf Hintergrund-Threads parsen/übersetzen; `import()` nicht blockierend | **Nichts Neues gebaut, nach Messung:** das Vorab-Parsen (≥100 KB, `NEXUS_PREPARSE=0`) aus Nachtrag 56 läuft schon beim Herunterladen. Das große Bündel (`m=late,app`) wird erst beim `import()` aus dem Skript heraus angefordert; die URL steht (mit unserer Nutzerkennung) nirgends im HTML, ein Vorabholen ist also nicht möglich. Das Übersetzen selbst ist lazy (Funktionen erst beim ersten Aufruf) |
| 4 | Code-Cache nach Ressource (URL + ETag/Version) statt nur nach Text-Hash | **Nicht gebaut, bringt nichts:** die großen YouTube-Bündel wechseln ohne Anmeldung bei jedem Laden ihren Text (Nachtrag 55), ein Schlüssel nach URL/ETag würde dort veralteten oder falschen Code liefern; die stabilen Skripte treffen schon über den Text-Hash (Hash von 10 MB ≈ ms). Offen nur, falls der Nutzer eingeloggt stabile Bündel misst (Nachtrag 55, Schritt 1) |
| 5 | Warmer Zustand: Disk-Cache mit Validierung (ETag/Last-Modified), Cache-Control, Service-Worker/IndexedDB prüfen | **Teil gebaut:** der Disk-Cache gilt jetzt auch für kleine Bilder (≤512 KB) und einfache GETs von Skripten (`fetch`/XHR, z. B. die YouTube-Icon-SVGs), nur bei `max-age` ≥ 1 h, nicht bei `private`/`no-store`/`no-cache`/`Set-Cookie`/`Vary` ≠ Accept-Encoding/Origin; Größenbegrenzung 600 MB (bei Überschreiten fliegen die ältesten bis 450 MB raus). Schalter `NEXUS_WEB_CACHE=0` (aus) / `basic` (wie vorher: nur Skripte+CSS). Gemessen warm: 2924 → 2738 ms (−6 %, Median aus 8, Rauschen ±150 ms). Noch offen: Revalidierung mit ETag/Last-Modified (alle gesehenen YouTube-Dateien haben `max-age` 1 Jahr, deshalb bringt es dort nichts), Service Worker/IndexedDB |
| 6 | Vorausschauen: DNS/TLS vorab (`preconnect`), bekannte Seiten vorladen | **Teil gebaut:** `<link rel=preconnect/dns-prefetch>` (https, je Herkunft einmal) im Preload-Scanner → `Client::preconnect` öffnet die HTTP/2-Verbindung im Hintergrund; Tests in `load.rs` (scanner_tests) und `nexus-net/tests/h2.rs`. Schalter: `NEXUS_PRELOAD=0` oder `NEXUS_H2=0`. **Kein messbarer Gewinn auf YouTube**: mit unserer Nutzerkennung liefert YouTube keine preconnect-Hinweise (mit Chrome-Kennung schon, `i.ytimg.com`). Bekannte Seiten vorladen: offen |
| 7 | Arbeit auf mehrere Kerne verteilen (Bilddekodierung, Netz, Raster, Layout-Teile) | **Nicht gebaut, bringt nichts:** gemessen auf der YouTube-Suche: Bilder 44 ms, Raster 7 ms, Layout 1,5 ms, Stil 18 ms, CSS 96 ms (zusammen unter 5 % der 2,6 s). Netz läuft schon parallel (Preload-Scanner, HTTP/2). Der Rest ist JS-Ausführung auf einem Thread (~1,5 s) |
| 8 | JS-Engine: vorbereiteter Start-Zustand (Snapshot der Prelude), weitere Stufen | **Snapshot nicht gebaut, bringt nichts:** Start der VM samt Prelude kostet warm (Code-Cache) nur ~5 ms (leere Seite mit einem Skript: `js_ms` 5 ms; ohne Skript 0,1 ms), nicht die früher geschätzten 100 ms. Weitere Stufen (IC, Cranelift-JIT) sind gebaut, bringen auf der Seite nichts und bleiben aus (Nachtrag 55) |

Voller Testlauf nach Punkt 6 (`cargo test --release --no-fail-fast -p nexus-vm -p nexus-js -p nexus-engine -p nexus -p nexus-net`): 47 Ergebnisse ok, einziger Fehler der bekannte Linux-Test `existing_relative_path_on_the_command_line_opens_the_file`. `cargo check --target x86_64-pc-windows-msvc` für `nexus-net` ging hier nicht (ring braucht den MSVC-Compiler), also Windows-Bau der neuen Teile (h2, tokio-rustls) **ungeprüft**.

**Gesamt Punkte 1+2+5+6 zusammen** (alles aus: `NEXUS_PRELOAD=0 NEXUS_H2=0 NEXUS_WEB_CACHE=basic` gegen Standard, YouTube-Suche, Gesamtzeit, warm, abwechselnd, Median aus 8, Linux): 3407 → 2901 ms (**−15 %**). Der Rest (~1,5 s) ist JS-Ausführung auf einem Thread; dafür wurde keine weitere Stufe gefunden, die auf der Seite etwas bringt. Alle Zahlen Linux/Sandbox (Proxy!), **nichts davon auf Windows getestet**.

Zusatz (nur wenn der Nutzer es ausdrücklich will): Werbe-/Tracker-Filter wie Brave Shields. BotGuard/Stream-Schutz weiter nicht nachbauen oder umgehen.

### Punkt 2 im Detail (HTTP/2)
- `ureq` 3.5.2 kann nur HTTP/1.1 (jede parallele Anfrage = eigene TLS-Verbindung). Vorversuch mit `curl` (8 kleine SVG-Icons von fonts.gstatic.com): HTTP/1.1 ~180 ms, HTTP/2 ~46 ms.
- Neu `crates/nexus-net/src/h2.rs`: `H2Pool` (eigene kleine tokio-Runtime mit 2 Threads, `h2` + `tokio-rustls` mit ring, gleiche Wurzelzertifikate wie `ureq` inkl. `NEXUS_CA_BUNDLE`/`SSL_CERT_FILE`). Pro Herkunft (`host:port`) EINE TLS-Verbindung mit ALPN `h2`; Fenster 2 MB je Strom, 16 MB gesamt. Antworten gzip/br werden entpackt.
- Nur `https`. `Client::call` (Cookies, Redirects, Cache bleiben unverändert in `lib.rs`) fragt erst den Pool (`run_once`); bei `None` → altes `ureq`: Server ohne `h2` (wird je Herkunft gemerkt), Verbindung nicht herstellbar (wird nicht gemerkt), Verbindung bricht vor der Antwort ab (nur GET/HEAD wird wiederholt), Proxy mit Passwort/anderem Schema.
- Proxy: `HTTPS_PROXY`/`ALL_PROXY` als einfacher `http://host:port` wird per `CONNECT` benutzt (so lief die Messung hier). `NO_PROXY` wird im h2-Weg nicht ausgewertet.
- Test `crates/nexus-net/tests/h2.rs`: lokaler TLS-Server (rcgen, nur h2): Körper, gzip, 3 MB, 12 parallele Anfragen = 1 Verbindung, Cookies; mit `NEXUS_H2=0` kommt keine h2-Sitzung zustande.
- **Windows nicht getestet** (Windows-Zertifikatsspeicher wird wie bei `ureq` nicht benutzt: eingebaute webpki-Wurzeln). Wenn eine Firmen-/Antivirus-Software TLS aufbricht und ein eigenes Zertifikat vorschaltet, `NEXUS_CA_BUNDLE` setzen oder `NEXUS_H2=0`.

### Punkt 1 im Detail (Preload-Scanner)
- `nexus-net`: `Client::fetch_streaming(url, Kind::Document, &mut |final_url, body_so_far| …)` liest das Dokument in 32-KB-Stücken und meldet den bisherigen Körper.
- `nexus-engine/src/load.rs`: `PreloadScanner` (wie Chromiums Preload-Scanner) sucht in dem bisher Angekommenen `<script src>` (klassisch, ohne `nomodule`; Player- und Animations-Polyfill-Skripte wie im Lader ausgelassen) und `<link rel=stylesheet>` (nicht `alternate`, nicht `media=print`), überspringt Text in Kommentaren, Inline-`<script>`, `<style>`, `<noscript>`, und meldet jede URL einmal; Tests: gleiches Ergebnis bei jeder Schnittgröße (1 Byte bis ganz).
- `NetLoader` hat jetzt Slots mit Wartemöglichkeit (`Slot` + `Condvar`): ein früh gestarteter Abruf (`start_early`, höchstens 8 gleichzeitig, eigener Thread) wird später vom normalen Weg abgewartet statt neu geholt. Ein Thread, der abstürzt, füllt den Slot mit „fehlgeschlagen“ (`FillOnDrop`), niemand bleibt hängen.
- Gilt für `nexus-shot` und das Fenster (beide laufen über `load_target` → `load_url`). `POST`-Seiten und `file:` nehmen den alten Weg.


## Nachtrag 58: Engine-Optimierung nach Profil (Wunsch des Nutzers, 19.12.2026)
Auslöser: Nutzer fragte nach QuickJS/V8; Messung vorab (gleiche YouTube-Skripte, ohne DOM, `yt_shim.js`): `base.js` Nexus-VM 66–81 ms / V8 (node 22) 59–92 ms; `late,app` 433–540 ms / 354–401 ms; `fib(30)` 305 ms / 10 ms. Beim Seitenstart (Code läuft einmal, kalt) ist V8 nur ~20–30 % schneller, bei Dauerläufern ~30×. Entscheidung des Nutzers: erst die eigene Engine weiter optimieren (V8 als zweiten Motor evtl. später).

**Profil mit Symbolen (Rezept):** `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=false cargo build --release -p nexus-shot --target-dir /tmp/tprof`, dann `NEXUS_ENGINE=vm NEXUS_CACHE_DIR=<warmer Netzcache> NEXUS_MARK=ytd-video-renderer NEXUS_CODE_CACHE=0 valgrind --tool=callgrind --callgrind-out-file=cg.out /tmp/tprof/release/nexus-shot <url> --settle 8` und `callgrind_annotate [--inclusive=yes|--tree=caller] cg.out`. Unter valgrind läuft die Seite nur bis zum Anfang (Zeitgrenzen), das Profil gilt also für den Start. (Sampling-Profiler der VM: `NEXUS_VM_PROF=1`, ohne `NEXUS_MARK`, druckt alle 3 s.)

**Was das Profil zeigt (Start der YouTube-Suche, Anteile an allen Befehlen):** JS-Parser (oxc) ~35 %, Compiler (`Compiler::expr`) ~29 % einschließlich Parser-Aufrufe, `String::from_utf8_lossy` ~5 %, SipHash ~5 %, CSS-Namenssuche (`LonghandId::from_name`, linear) ~5 %, `getenv` 0,6 %. Der Interpreter selbst (`exec_frames`) taucht im Start-Profil kaum auf; im Sampling-Profil der laufenden Seite ist die Verteilung flach (`go` 6–12 %, `hc_` 4–5 %, danach unter 3 %), 37–42 % der Samples liegen auf `Call`.

**Gebaut (alles klein, Tests grün):**
- `nexus-css`: `LonghandId::from_name` / `ShorthandId::from_name` per Hash-Tabelle statt linearer Suche (7,4 Mio. Namensvergleiche im Start); Test `name_lookup_tests`.
- `nexus-css/cascade.rs`: Regelindex mit schnellem Hash (`NameHasher`) statt SipHash, kein Allokieren je Eintrag.
- `nexus-net`: `text_of` / `text_of_slice` (gültiges UTF-8 wird nur geprüft und übernommen, statt `from_utf8_lossy`), benutzt für Skripte, Module, CSS; Test.
- `getenv` aus heißen Wegen (Compiler `disasm_on`/`trace_on`, GC-Schalter) zwischengespeichert.
- **Wirkung: nicht messbar** (abwechselnd 8 Läufe, alt gegen neu: gesamt 2896 → 2863 ms, JS-Marke 1672 → 1708 ms, innerhalb des Rauschens von ±150 ms). Die Befehlszahl sinkt, aber diese Arbeit läuft auf Nebenthreads oder wird vom Warten auf das Netz verdeckt.

**Befund für spätere Arbeit:** Der Text der großen YouTube-Bündel (`m=late,app`) wechselt zwischen Ladungen nur an einer Stelle (Farbtabelle mit anderer Reihenfolge, 200 B–4 KB; bei anderem `am=` ein 4-MB-Mittelstück), der Rest (≥ 8,4 MB) ist gleich. Ein Code-Cache je Funktion (Schlüssel = Hash des Funktionstextes + Prüfung der aufgelösten freien Namen) würde dort treffen; er spart nur das Übersetzen (~50–120 ms), das Parsen (~145 ms, schon auf Nebenthread) bleibt. Ein echter Hebel wäre nur ein schnellerer Interpreterkern (Aufrufe, Eigenschaftszugriff); Inline-Caches und Cranelift brachten dort nichts (Nachtrag 55).

## Nachtrag 59 – Interpreterkern (Nexus-VM), erste Runde

Auftrag des Nutzers: eigene Engine schneller machen (Interpreterkern), V8 nur später als Schalter.

| Schritt | Messung |
|---|---|
| `exec`-Puffer (Frame-/Wertestapel) aus Pool statt neu pro Aufruf (`exec1`/`exec_frames`) | Callgrind 440,7 M → 416,7 M Instruktionen (−5,4 %) |
| Zahlen-Schnellpfade (`Add/Sub/Mul/Div/Mod`, `Lt/Gt/Le/Ge`, `Inc/Dec`, `JumpIfFalse` mit Bool) | 416,7 M → 392,9 M (gesamt −10,8 %) |
| `for…in`: `enumerable_keys` prüfte Duplikate mit `Vec::contains` (quadratisch) → `HashSet` | Mikro-Test 50 000 Schlüssel: 492 → 42 ms |
| Map/Set: Schlüssel per native `__key` statt interpretiertem `keyOf` | Map-Schleife (100 k Durchläufe) Median 746 → 523 ms (−30 %) |

Gesamt auf der YouTube-Suche (nexus-shot, abwechselnd, Median aus 4): Wandzeit 3141 → 2989 ms (−5 %), bis `ytd-video-renderer` 2012 → 1840 ms (−8,5 %). Wirkung auf echten Seiten ist klein, weil das Profil flach ist; die Mikro-Tests (fib, Methoden, Objekte) bewegen sich im Rauschen (Zeit), nur die Instruktionszahl sinkt.

Tests: `cargo test --release -p nexus-vm -p nexus-js` grün (158), `nexus-vm` auch mit `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1` und `NEXUS_LAZY=2 NEXUS_LAZY_MIN=0 NEXUS_IC=1` (je 61).

Offen (nächste Hebel, nach Callgrind): `make_frame` (~143 Instr./Aufruf), `GetGlobal`-Lookup (~68/Aufruf), unchecked Slot-/Stack-Zugriff (RefCell + Bounds), `objects`-Benchmark (Objekterzeugung) ist mit ~240 ms der größte Mikro-Posten.

## Nachtrag 60 – Reihenfolge der nächsten Engine-Arbeit (Wunsch des Nutzers)

Der Nutzer will Nexus-VM so nah an V8 bringen wie möglich: Maschinencode und Threads, in Rust (Cranelift). Festgelegte Reihenfolge:

1. **JIT ausbauen (zuerst, das Größte):** `crates/nexus-vm/src/jit*` kann bisher nur einfache Zahlenfunktionen. Ziel: Objekte, Properties, Aufrufe, Strings, Arrays, damit echter Seitencode (nicht nur `fib`) als Maschinencode läuft. Standardmäßig aus lassen, bis Messung (Instruktionen + abwechselnde Wandzeit auf YouTube) und alle Tests (auch `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1`) einen Gewinn zeigen. Fallback in den Interpreter muss immer möglich bleiben.
2. **Hintergrund-Threads:** Skripte schon beim Download parsen und zu Bytecode kompilieren (andere Threads), Bilder in anderen Threads dekodieren, später paralleler Müllsammler. JS selbst bleibt single-threaded (wie bei V8).
3. **Lokale Variablen aus dem Heap holen, billigere Aufrufe** (`make_frame` ~143 Instr., `GetGlobal`-Cache, unchecked Slot-Zugriff; Runde 2 des Interpreterkerns).

Eigene Engine bleibt erhalten; V8 höchstens später als zusätzlicher Schalter.

## Nachtrag 61 – JIT, Runde 1 (Priorität 1 aus Nachtrag 60)

- **Mehr Opcodes im JIT:** `try/catch/finally` (Handler als Cranelift-Blöcke, statisch aus `TryStart`/`TryEnd` abgeleitet, Ausnahme per `h_misc(M_TAKEEXC)` auf den Stack), `throw`, `in`, `instanceof`, `delete`, for-in-`Keys`, `typeof name`, `**`, RegExp-Literale, berechnete Objekt-Schlüssel. Noch nicht: `InitAccessor`, `DeclareGlobal`. Tests: `tests/jit.rs` (13), alle auch mit `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1` grün (63 in nexus-vm).
- **Befund:** Cranelift-Übersetzung kostet auf YouTube ~0,75 ms je Funktion (1873 Funktionen bei Schwelle 20 = 1,4 s; 911 bei Schwelle 500). Auf dem Hauptthread war der JIT deshalb **langsamer** (+480 ms).
- **Lösung:** Übersetzen im Hintergrund-Thread (`nexus-jit`), `JitSlot::Pending`, Ergebnis wird beim nächsten Aufruf abgeholt (`Engine::poll`). Standard bei `NEXUS_JIT=1`; `NEXUS_JIT_BG=0` übersetzt sofort (Tests über `set_jit` tun das).
- **Messung (YouTube-Suche, abwechselnd, Median aus 4):** JIT aus 3011 ms → JIT an (Schwelle 500) 2900 ms (−4 %); Schwelle 50 ≈ Schwelle 500. Reicht nicht, um ihn Standard zu machen: bleibt **aus**.
- **Warum so wenig:** Der Baseline-JIT ruft für Properties, Aufrufe, Globals weiter Helfer auf, Operanden-Stack und Locals liegen im Speicher (Heap-`Env`). Aufrufe (~40 % der Ops) laufen über `h_call` → Interpreter-`exec` und zurück.
- **Nächste JIT-Schritte (Reihenfolge):** (1) Inline-Cache für `GetProp`/`SetProp`/`GetMethod` im Maschinencode (Form/Index prüfen, direkt laden), (2) native→native Aufrufe ohne `exec`, (3) Locals/Operanden in Cranelift-Variablen (Register) statt Speicher, (4) `GetGlobal`-Cache.

## Nachtrag 62 – Global-Cache und Zahl→Text

Profil (Callgrind, JIT an) zeigte: nicht die Property-Zugriffe im JIT, sondern (1) `lookup` für globale Variablen im Top-Level-Code (68 Instr./Zugriff, kein Shape-System, keine Hidden Classes) und (2) `num_to_string` über `format!("{n:.0}")` (exakte Float-Bignum-Formatierung für jede Ganzzahl, z. B. `'n'+i`, Array-Indizes als Schlüssel).

- `Vm::global_slot`/`global_lookup`: direkt abgebildeter Cache (512 Einträge) Name → Position im globalen Objekt, bei jedem Zugriff gegen `props[i].key` geprüft. Gilt für `GetGlobal`, `SetGlobal`, `jit_get_global`. Interpreter-Instruktionen im Mikro-Test 393 M → 370 M.
- `num_to_string`: Ganzzahlen < 2^53 über `i64::to_string`. Objekt-Benchmark 226 → 150 ms, Instruktionen 214 M → 150 M.
- Messung YouTube (nexus-shot, abwechselnd, Median aus 4): 2953 → 2796 ms Wandzeit (−5 %), bis erstes Video-Kärtchen 1923 → 1639 ms (−15 %). Seit Beginn der Interpreterkern-Arbeit (Nachtrag 59): 3141 → 2796 ms (−11 %), Kärtchen 2012 → 1639 ms (−19 %).
- Tests: nexus-vm + nexus-js 160 grün.

**Erkenntnis für den JIT:** Ohne Shapes (Hidden Classes) gibt es keinen billigen Inline-Cache für Property-Zugriffe; Objekte sind `Vec<Prop>` mit Schlüssel pro Eintrag. Der große strukturelle Schritt Richtung V8 ist daher: `Object` auf Shapes + Wertevektor umstellen (Übergänge, Shape-ID-Vergleich im Maschinencode). Das berührt `vm.rs`/`builtins.rs` überall und ist der nächste große JIT-Baustein, danach native Aufrufe und Register-Variablen.

## Nachtrag 63 – Shapes (Hidden Classes) und Caches im JIT

- **Shapes:** `Object.shape` (u32) = Nummer der geordneten Schlüsselliste. Globaler Übergangsbaum (`shape_add`, thread-local, vorgeschalteter 128er-Direktcache). `Object::push` wechselt die Shape, `Object::remove` und mehr als 32 Eigenschaften setzen `SHAPE_DICT` (nicht verfolgt, trifft nie einen Cache). Werte und `enumerable` sind nicht Teil der Shape.
- **Inline-Caches (`Ic`)** vergleichen jetzt die Shape (Eigenschaft eigen: ein Vergleich; geerbt: Shape des Empfängers + Shape des Prototyps) statt zu scannen. `IC_EMPTY` darf nie `SHAPE_DICT` sein (Fehler im ersten Wurf, vom Test `shapes_follow_the_order_and_set_of_names` gefangen). Aus bleibt: `length`, `prototype`, Indexschlüssel, Accessoren.
- **JIT:** `JitFn` bekommt als 5. Parameter die Cache-Zellen der Funktion (`Vm::ic_cells`); `GetProp`/`GetMethod`/`SetProp` rufen `h_getprop_ic`/`h_setprop_ic`.
- **Messung:** Interpreter-Instruktionen (Mikro-Test) 343 M → 323 M mit `NEXUS_IC=1`; JIT + IC 293 M. Mikro-Zeiten: `method` 134 → ~112 ms. Objekterzeugung durch `shape_add` +~0 ms nach Direktcache. YouTube (abwechselnd, Median aus 8): JIT+IC+Schwelle 200 = 2924 ms gegen 3055 ms aus (−4 %). Shapes allein (IC aus) kosten +1,6 % (Rauschniveau). Beides bleibt standardmäßig **aus** (`NEXUS_IC=1`, `NEXUS_JIT=1`), weil der Gewinn klein ist.
- Tests: nexus-vm 64 grün, auch mit `NEXUS_IC=1` und `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1 NEXUS_JIT_BG=0`.

**Nächste Schritte:** Cache-Treffer direkt im Maschinencode statt über Helfer (Layout von `Object` fest definieren), Aufrufe ohne `make_frame`/`Rc`-Klone, Locals in Registern. Der große Rest der YouTube-Zeit ist nicht JS-Rechnen, sondern viel kleiner Code, der einmal läuft (Parsen/Kompilieren, DOM-Aufrufe): dafür kommen die Hintergrund-Threads (Punkt 2 der Reihenfolge).

## Nachtrag 64 – Fahrplan des Nutzers (nach Windows-Test: „geht so von der Ladegeschwindigkeit“)

Windows-Build (rustc 1.100) mit allen neuen Teilen ging durch; Ladegeschwindigkeit „geht so“ (JIT-/IC-Schalter auf Windows noch nicht gemeldet).

Reihenfolge laut Nutzer:
1. **Die 7 offenen JIT-Punkte** (Liste aus der Antwort zu Nachtrag 63):
   1. Cache-Treffer direkt im Maschinencode (statt Rust-Helfer)
   2. schnelle Aufrufe (ohne `make_frame`/Rc-Klone/Heap-Env)
   3. Locals und Operanden-Stack in Registern (Cranelift-Variablen)
   4. Zahlen ohne Umweg (Typ-Spezialisierung)
   5. `InitAccessor`, `DeclareGlobal` im JIT
   6. Top-Level-Schleifen (On-Stack-Replacement)
   7. zweite, optimierende Stufe
   Jeder Punkt: eigener Commit, Test (auch `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1 NEXUS_JIT_BG=0`), Messung (Callgrind + abwechselnde Wandzeit), ehrlich melden, wenn er nichts bringt.
2. **Dann V8** für den Rest (zweite Engine als Schalter, eigene Engine bleibt als Backup), danach **Schritt für Schritt Teile von V8 durch die eigene Engine ersetzen**.
3. **Danach:** Nutzer testet mehr Webseiten; dann **Installer + Update-Prüfung über GitHub** (Freunde sollen die App benutzen können).

## Nachtrag 65 – Die 7 JIT-Punkte, Stand

| # | Punkt | Stand |
|---|---|---|
| 5 | `InitAccessor`, `DeclareGlobal` im JIT | **gebaut** (jetzt übersetzt der JIT jeden Opcode); Test `getters_setters_and_global_declarations_are_compiled` |
| 2 | schnelle Aufrufe | **gebaut:** `Vm::jit_fast_call` (kein `Frame`, kein generischer Aufrufweg, Env aus dem Pool): fib(24) 101 M → 80 M Instruktionen (−21 %), fib(27) mit JIT 35 ms gegen 61–73 ms im Interpreter |
| 1 | Cache-Treffer im Maschinencode | **nicht gebaut, Begründung:** `Object`/`Vec<Prop>` haben kein festes Speicherlayout (Rust-`repr`), ein Inline-Zugriff bräuchte `repr(C)`-Umbau oder Spiegeltabellen für ~2–3 % Gewinn; der Helfer-Treffer kostet ~40–60 Instruktionen |
| 3 | Locals/Stack in Registern | offen: braucht Escape-Analyse (welche Locals fangen innere Funktionen ein; innere Funktionen sind lazy und beim Übersetzen evtl. noch nicht vorhanden) |
| 4 | Zahlen-Spezialisierung | offen: braucht Typ-Feedback + Entoptimierung |
| 6 | Top-Level-Schleifen (OSR) | offen: Wechsel Interpreter → Maschinencode mitten in einer Schleife |
| 7 | optimierende zweite Stufe | offen: SSA-Compiler mit Typ-Feedback, Inlining |

**Messung auf der YouTube-Suche** (nexus-shot, abwechselnd, Median aus 8): JIT+IC (Schwelle 100) 2481 ms gegen 2536 ms aus (−2 %). Die Seite rechnet kaum; Punkte 3, 4, 6, 7 helfen Rechenlast (Benchmarks, Spiele, WebAssembly-nahe Schleifen), nicht dem YouTube-Start. Empfehlung: V8 als zweite Engine jetzt, weil V8 diese Stufen fertig hat; eigene Engine bleibt als Rückfall.

## Nachtrag 66 – JIT: Funktionen ohne Closure laufen ohne Env-Objekt

- `Compiler::compile_inner`: Funktion ohne `Op::Closure` und ohne `arguments` → `JitSlot::Code(fn, true)`; Aufruf mit Slots auf einem festen Werte-Stack (`Vm::jit_stack`, 128 K Werte, nie umgelegt, Überlauf → normaler Weg) und der *umgebenden* Env (`GetUp(d)` zählt dann ab `d-1`). `jit_set_up` setzt die Schreibsperre jetzt auch bei Tiefe 0 (die umgebende Env kann alt sein; Test `collecting_never_changes_results` hat das gefangen).
- Messung: fib(24) 80 M → 71 M Instruktionen; fib(27) 62 → 22 ms (2,8× schneller als der Interpreter); YouTube-Suche (abwechselnd, Median aus 8) JIT+IC Schwelle 100: 2499 ms gegen 2655 ms aus (**−6 %**).
- Nicht gebaut (bringt auf Seiten nichts, V8 hat es): 4 Typ-Spezialisierung, 6 OSR, 7 optimierende Stufe. 1 (Inline-Treffer) siehe Nachtrag 65.
- Tests: nexus-vm 65 grün, auch mit `NEXUS_JIT=1 NEXUS_JIT_THRESHOLD=1 NEXUS_JIT_BG=0 --test-threads=1`. Standard bleibt aus (`NEXUS_IC=1 NEXUS_JIT=1`), bis der Nutzer unter Windows bestätigt, dass der JIT dort läuft.

## Nachtrag 67 – V8 als zweite JS-Engine (Schalter `NEXUS_ENGINE=v8`)

Nutzer-Plan (Nachtrag 64): V8 für den Rest, eigene Engine bleibt als Backup und wird Schritt für Schritt wieder an die Stelle von V8-Teilen gesetzt.

**Aufbau**
- Neues Crate `crates/nexus-v8`: dünner Wrapper (`v8 = 158.1`, vorgebautes `librusty_v8`, kein eigener V8-Build nötig), `init()` + `pub use v8`.
- `crates/nexus-js/src/v8host.rs` (Feature `v8` von `nexus-js`, **standardmäßig aus**): die DOM-Natives von `vmhost.rs` (Knoten-Getter/-Methoden, Cookies, Navigation, HTTP-Thread, Layout-Rechtecke, URL-Helfer) gegen die V8-API. Knoten-Wrapper = V8-Objekt mit zwei Internal Fields (Arena-Index + Marker). `vmdom.js` und `media.js` laufen **unverändert** darauf; `v8boot.js` hängt die Natives an den Knoten-Prototyp und liefert, was V8 pur nicht hat (Timer, `queueMicrotask`, `performance`).
- `VmScripting` (öffentliche API unverändert) ist jetzt ein Enum: `Inner::Nexus(VmRealm)` (der alte Code, nur umbenannt) oder `Inner::V8`. `NEXUS_ENGINE=v8` wählt V8; ohne Feature fällt es mit einer Warnung auf die eigene Engine zurück. `uses_vm()` gilt für `vm` und `v8`, also laufen Fenster-App, `nexus-shot`, Layout-Rückfragen, Timer, Events, Cookies, Navigation unverändert.
- V8: Mikrotask-Policy `Explicit` (Host ruft nach jeder Aufgabe `perform_microtask_checkpoint`), `__runJobs` ruft ihn auch zwischen Timern.
- Diagnose-Schalter: `NEXUS_V8_PRELUDE=<datei>` (eigenes Skript vor den Seiten-Skripten), `NEXUS_VMDOM_JS=<datei>` (vmdom.js ohne Neubau ersetzen), unbehandelte Promise-Fehler erscheinen in der Konsole (`NEXUS_JS_CONSOLE=1`).

**Bauen/Starten** (Windows und Linux): `cargo build --release -p nexus --features v8`, dann `NEXUS_ENGINE=v8` setzen (PowerShell: `$env:NEXUS_ENGINE="v8"`). Ohne `--features v8` bleibt alles wie bisher.

**Tests:** `NEXUS_ENGINE=v8 cargo test -p nexus-js --features v8` – die 20 DOM-Tests (`vm_dom.rs`) laufen mit V8 grün, dazu `tests/v8_engine.rs` (Klassen, Spread, Destructuring, echte Typed Arrays, `WebAssembly` – was die eigene Engine nicht kann).

**Befund beim ersten YouTube-Lauf:** V8 ist strenger als die eigene Engine. `Array.from(document.scripts)` wirft bei `undefined` (die eigene Engine lieferte still `[]`); `document.scripts/images/forms/links/anchors/embeds` fehlten im DOM und stehen jetzt in `vmdom.js` (gilt für beide Engines).

**Messung (Linux, YouTube-Suche, nexus-shot, abwechselnd, Median aus 5):** V8 2390 ms gegen eigene Engine 2577 ms Wandzeit (−7 %); erstes Videokarten-Element nach 1122 ms statt 1582 ms. Das Bild ist mit V8 vollständiger (Seitenleisten-Symbole und „Anmelden“-Knopf werden gezeichnet; mit der eigenen Engine fehlen sie noch, weil dort ein Teil der Polymer-Seite nicht durchläuft).

**Offen / nächste Schritte:** Nutzer testet unter Windows (Download des vorgebauten V8 beim ersten Bauen, Link-Zeit länger); danach Teile von V8 Schritt für Schritt durch die eigene Engine ersetzen (z. B. Timer/Promise-Warteschlange, `fetch`, Strukturen die V8 gegenüber der VM schneller macht prüfen); BotGuard/Stream-Schutz von Google wird weiterhin nicht nachgebaut; echte Cookies/Profil nur vom Nutzer.

## Nachtrag 68 – V8: Absturz beim Seitenwechsel (Windows-Test)

- Windows-Test: `OwnedIsolate instances must be dropped in the reverse order of creation`. Ursache: eine neue Seite baut ihr Realm, bevor das alte fallengelassen wird; V8 betritt ein Isolate beim Anlegen und verlangt umgekehrte Freigabe-Reihenfolge.
- Fix (`v8host.rs`): **ein Isolate pro Thread** (einmal angelegt, nie freigegeben), jedes Realm ist nur ein eigener Context darin. Der Host-Zustand (`V`) gehört dem jüngsten Realm (`owner`); ein altes Realm räumt ihn beim Drop nicht mehr ab. Test `realms_may_be_dropped_in_any_order`.
- Der Fenstertitel zeigt jetzt „Skript: V8“ oder „Skript: Nexus-VM“ (vorher stand immer Nexus-VM, auch mit V8).
- Offen (nur im Fenster beobachtet, hier nicht nachstellbar): Bilder laden beim Weiterscrollen nicht mehr, Watch-Seite sieht falsch aus. Zu klären: passiert es mit `NEXUS_ENGINE=vm` genauso (dann liegt es am DOM/Layout, nicht an V8)?

## Nachtrag 69 – Nacht-Auftrag: Seiten wie in Chromium (automatischer Vergleich) und Ruckeln

Auftrag des Nutzers (schläft): „alle Websites sollen aussehen wie bei Brave, ich will nicht jede Seite durchgehen und dir sagen was falsch ist“, dazu Ruckeln. Vorgehen: **Chromium (Playwright) gegen nexus-shot**, Unterschiede automatisch suchen, Ursachen in DOM/Web-APIs/Layout/CSS beheben (beide Engines, Tests dazu).

**Werkzeug (neu, im Repo):** `tools/sites.txt` (30 Seiten), `tools/chrome-shot.js` (Chromium 1280×800), `tools/compare.py` (unscharfer Grauvergleich + Tintenanteil + Bild nebeneinander), `tools/compare-sites.sh [liste] [ausgabeordner]` → Rangliste `Unterschied% Tinte(chrome) Tinte(nexus) URL`. Braucht node+playwright und einen **Release-Build von nexus-shot mit `--features v8`** (ohne das Feature überschreibt `cargo build -p nexus-shot` die Datei mit einer Version ohne V8!). Das Skript startet nexus-shot mit `--settle 6`.

**Gefunden und behoben (alles mit Tests):**
- `nexus-shot` behielt bei `vm`/`v8` das Skript-Realm nicht: `--settle` und die `load`-Ereignisse der Bilder liefen nie. Jetzt wird mit `--settle` das Realm wie im Fenster gehalten (`run_scripts_live`, `Js::run_due_timers`). **Das war auch die Ursache für graue Bilder auf BBC**: React entfernt den Platzhalter erst nach dem `load` des echten Bildes.
- `img.complete` / `naturalWidth` / `naturalHeight` folgen jetzt dem `load`/`error` des Hosts (vmdom.js, beide Engines); vorher `undefined`.
- `<style>.sheet` und `document.styleSheets` (CSSOM-Regeln lesen, `insertRule`/`deleteRule` schreiben den Text zurück) – styled-components (BBC) brach sonst beim Start ab („Route did not complete loading: /_error“).
- `document.currentScript` zeigt beim Ausführen auf das `<script>`-Element (Next.js/Turbopack „chunk path empty“).
- Fensterfunktionen ohne Empfänger (`addEventListener('x', f)` im strikten Modus) arbeiten auf dem Fenster (Cloudflare-Seiten warfen `__l`).
- `screen.orientation` hat `addEventListener` usw. (Twitch brach ab).
- CSS: `place-items`, `place-self`, `place-content` fehlten; Grid: `height:100%` eines Elements in einer einzeiligen Grid-Zeile mit fester Höhe, `margin: 0 auto` zentriert Grid-Elemente (BBC „NEWS“ war riesig und nicht mittig); Flex-Spalten-Element schrumpft nicht unter seinen Inhalt (rust-lang.org).
- Schriften: Gibt es „Arial“/„Times New Roman“/„Segoe UI“ nicht (Linux), nahm die Auswahl die *erste Schrift der Datenbank* (eine Fett-Kursiv-Variante). Jetzt gibt es Ersatzlisten (Liberation/DejaVu/Inter …). Unter Windows ändert sich nichts, da dort die echten Schriften da sind.
- Custom Elements mit ES2015-`class` (Reflect.construct), vollständige `console` (heise.de), IntersectionObserver prüft bei Scroll/Resize neu (YouTube-Vorschaubilder beim Weiterscrollen), `getBoundingClientRect` relativ zum Fenster.
- `NEXUS_USER_AGENT=<text>`: anderer `User-Agent` zum Ausprobieren (Standard unverändert).

**Nicht unsere Fehler (bei Auswertung der Rangliste ignorieren):** Spiegel/Wikipedia/…: Chromium zeigt Einwilligungs-/Spendenfenster, wir nicht. stackoverflow/medium: Cloudflare-Prüfseite (wird bewusst nicht umgangen). github im Sandbox-Proxy: 403. Asiatische Schriftzeichen als Kästchen: auf dem Linux-Rechner fehlt die Schrift.

**Nachtrag 69, zweiter Teil (gleiche Nacht):**
- **CSS-Verschachtelung** (`.a { & .b {…} .c {…} &:hover {…} @media (…) {…} }`) wird beim Parsen in einzelne Regeln mit vollem Selektor aufgelöst (`stylesheet.rs`: `split_nested`, `nest_css`). Vorher wurden verschachtelte Regeln still verworfen (Steam, viele neue Seiten).
- **Logische Eigenschaften** (`margin-inline(-start/-end)`, `padding-block`, `inset-inline-start`, `inline-size`, `border-inline-*` …) werden für waagerechten Text von links nach rechts auf die physischen abgebildet (`declarations.rs`: `logical`). Steam-Menü, MDN usw.
- `content: "x" / "Alternativtext"` (Alternativtext zeichnet nicht), `<button>` mit eigenem `display:flex` ist eine Zeile (die Standard-Spalte zum Zentrieren gilt nur ohne Autoren-`display`), Float-Passung mit 0,01 px Toleranz.
- DOM: `MessageChannel`/`BroadcastChannel` mit `addEventListener`, `window.opener`, `visualViewport`, `navigator.serviceWorker` (register lehnt ab), `navigator.connection`, `IDBKeyRange.only/bound/…` – Pinterest war leer, jetzt rendert es.
- Rangliste nach diesen Änderungen (Linux, V8): github (Sandbox-Proxy 403), spiegel (Einwilligungsfenster in Chromium), heise (dito), twitch, youtube-Suche (andere Serverantwort als bei Chromium, beide vollständig), ikea, mdn, steam 12 % (vorher 36), bbc 11 % (vorher 17), pinterest nicht mehr leer.
- **Offen:** apple.com (Navigation: unmaßstäbliche SVG-Größen und Schrift, Hero-Text über dem Bild – Ursache noch nicht gefunden, die Seite nutzt viel `calc`/`var`/`clamp`), twitch (mit Chrome-User-Agent `NEXUS_USER_AGENT=…` kommt die Desktop-Seite, die einen `Worker` für den Player braucht; mit unserem Standard-UA kommt die Mobilseite), IKEA-Startseite (Karussell größer als in Chromium), MDN (Seitenleiste zeigt aufgeklappt statt eingeklappt).

**Ruckeln – Stand der Untersuchung:** Das Fenster fasst Skript-Änderungen schon zusammen (höchstens alle 3 Frame-Zeiten, mindestens 120 ms ein Relayout) und lässt Timer nur 12 ms pro Frame laufen; Seitenladen und Bilddekodierung laufen schon auf Hintergrund-Threads. Was bleibt (zu groß für eine Nacht ohne Fenster zum Messen): das Skript-Realm läuft auf dem UI-Thread (ein langer Callback blockiert), Rasterisierung auf der CPU (tiny-skia), jede Knotenabfrage geht über die V8↔Rust-Brücke. Nächste Schritte in dieser Reihenfolge: (1) Realm in eigenen Thread, (2) Raster auf GPU, (3) DOM-Zugriffe im Stapel statt einzeln.

**Was der Nutzer unter Windows zuerst prüfen soll:** `git pull`, `cargo build --release -p nexus --features v8`, `$env:NEXUS_ENGINE="v8"; .\target\release\nexus.exe` (Titel „Skript: V8“): YouTube-Startseite weiter scrollen (Vorschaubilder), Watch-Seite, BBC News (Bilder), heise, rust-lang.org.

**Nachtrag 69, dritter Teil:**
- `document.URL/documentURI/baseURI` (beachtet `<base href>`), `domain`, `referrer`, `characterSet`, `contentType`, `compatMode` waren vorher `undefined` (vmdom.js, Test `document_address_properties_follow_the_location`).
- **YouTube-Watch-Seite im Sandbox-Rechner:** Der Server liefert dort `playabilityStatus: LOGIN_REQUIRED – „Sign in to confirm you’re not a bot“` (Rechenzentrums-IP). Chromium zeigt dann die Hinweisseite samt Empfehlungen, wir nur die Gerüst-Platzhalter (vm und v8 gleich). Das ist die Bot-Prüfung der Seite, sie wird nicht umgangen. Ob die Watch-Seite auf dem Heim-Rechner (normale Antwort) richtig rendert, muss der Nutzer unter Windows prüfen; falls nicht: `NEXUS_JS_CONSOLE=1 nexus.exe` starten und die Ausgabe schicken. Im Skriptlauf bricht nur ein `new URL('/s/player/…/base.js', undefined)` der Bot-Prüfung ab; `base.js` des Players wird absichtlich nicht geladen (`NEXUS_PLAYER=1` schaltet es ein).

**Nachtrag 69, vierter Teil (Aussehen fertigstellen):**
- **Event-Handler-Eigenschaften** fehlten komplett (`el.onclick = f`, `img.onload`, `window.onload`, auch `'onload' in img` war falsch – Preact wählt daran den Ereignisnamen): jetzt in vmdom.js (`install(NP)`/`install(g)`, ein Listener pro Eigenschaft, Platz der ersten Zuweisung). Nicht gemacht: Inline-Attribute `onclick="…"`.
- **`document.implementation.createHTMLDocument()`** gab das echte Dokument zurück; jQuerys Test (`body.innerHTML = '<form></form><form></form>'`) leerte damit die Seite (Wikipedia-Artikel mit V8 leer, sichtbar geworden durch `document.baseURI`). Jetzt eigenes, abgetrenntes Dokument.
- **`getComputedStyle` für vm/v8** kannte nur Inline-Stile + Anfangswerte. Jetzt liefert das Fenster/der Shot den Schnappschuss (`Page::style_snapshot`, `__computedAll`), erweitert um `content`, `z-index`, `top/right/bottom/left`, `min-width/-height`, `box-sizing`, `line-height`. Netflix las `getComputedStyle(el).content.replace(…)` und zeigte „Something went wrong“. Grenze: der Schnappschuss entsteht nach dem Layout; vorher gelten Anfangswerte (`content: normal`).
- **Layout:** `<svg width height>`-Attribute sind die natürliche Größe (apple.com-Navigation war 300×150 pro Eintrag); `min-height` an einem Flex-Container mit `auto`-Höhe begrenzt die Zeilenhöhe, gestreckte Spalten-Items mit `justify-content:flex-end` werden neu gelegt (apple.com-Hero-Text unten).
- **Paint:** `z-index` gilt auch für Flex-/Grid-Items ohne `position` (apple.com „Shop gifts“).
- **CSS:** Zahlen dürfen `calc/min/max/clamp` sein (`font-weight: clamp(400, var(--w), 700)` bei IKEA → Überschriften waren dünn), auch `opacity`, `line-height`, `flex-grow/shrink`.
- **Nexus-VM:** Ersatzfunktion für nicht kompilierbare Lazy-Funktionen hatte zu wenige Slots → Panic `index out of bounds` auf apple.com (jetzt wirft sie eine Exception). Nexus-VM kann weiterhin keine Destructuring/Rest-Parameter: apple.com-Skripte laufen dort nicht, nur mit V8.
- **Formularelemente** hatten in vm/v8 fast keine Eigenschaften: jetzt `select.options/selectedIndex/selectedOptions/value`, `option.selected/text/value`, `checked`, `disabled`, `readOnly`, `required`, `multiple`, `form`, `textarea.value` (die Eigenschaften lesen/schreiben die Attribute, weil das Fenster die Steuerelemente aus den Attributen zeichnet). Netflix (React: `select.options.length`) rendert damit die Startseite statt „Something went wrong“. **Achtung V8:** `define()` in vmdom.js ist nicht konfigurierbar – eine Eigenschaft doppelt zu definieren wirft unter V8 `Cannot redefine property` (Nexus-VM ist toleranter); nach jeder vmdom.js-Änderung auch `NEXUS_ENGINE=v8 cargo test -p nexus-js --features v8` laufen lassen.
- Rangliste Linux/V8 danach (Abweichung %): spiegel/heise (Einwilligungsfenster nur in Chromium), twitch 27 (Worker fehlt), wikipedia-Artikel 28 (nur Spendenbanner in Chromium), youtube-Suche 21 (andere Serverantwort), steam 11 (Chromium englisch, wir deutsch + Menü fehlt), ikea 10, netflix (Fehlerseite → siehe oben), mdn 7 (Lit-Webkomponenten mit Shadow-DOM fehlen), apple 4, bbc 4.
- **Offen:** IKEA: die Kategorie-Bilder bleiben unsichtbar (`…--loading img {visibility:hidden}`, die Preact-Insel wird nicht hydratisiert: `hydrated="false"`), Kopfzeile zeigt Hamburger + Desktop-Menü; Steam-Menüleiste (Browse/Recommendations) fehlt; MDN: Shadow-DOM (`attachShadow` gibt nur ein Fragment zurück); twitch: `Worker`.

## Nachtrag 70 – YouTube-Watch-Seite: Fehler und Ruckeln (Windows, V8)

Ursachen erst gemessen/belegt, dann behoben (noch nicht committet):
- **Graues Gerüst:** relatives `script.src` ließ `new URL` werfen. Jetzt absolute `src`/`href`.
- **Titel/Kanal leer:** YouTubes Sanitizer lehnt Bindungen an Namen ab, die jedes Element hatte (`text`, `value`, `content` …). Jetzt Prototypen pro Tag (`__tagProto` in vm und V8).
- **`__dataHost`:** Elemente in `<template>`-Inhalten wurden aufgewertet und schrieben in die Vorlage. Aufgewertet wird nur noch, was im Dokument oder Shadow-Root landet (dazu `importNode`).
- **Maus über der Seite:** jeder `:hover`-Wechsel prüfte alle Zustandsregeln gegen alle Kandidaten (gemessen 140–600 ms, 0 Elemente geändert). `state_changed_nodes` wirft jetzt Regeln weg, die zu den betroffenen Elementen nicht passen können, und prüft den Rest nur nach id/Klasse/Tag. Beim Gleiten wird `:hover` erst am Ende nachgezogen.
- **Zeichnen:** weiche Box-Schatten über zwei 1D-Profile (Einwilligungsdialog 60 → 13 ms); ein dekodiertes Bild malt nur noch seine Zeilen neu (`Frame::image_arrived`) statt das ganze Fenster.
- **Gemessen** (Wegwerf-Profil, 1280×730, Dialog aus dem DOM entfernt, Maus über der Seite): Frame Median 8,5 ms, p90 11,7, max 44; Maus-Wechsel Median 6,5 ms.
- **Volles Neuzeichnen bei 1920×939** (nach jeder Skript-Änderung): Median 81 → 18 ms, max 204 → 58. Ursachen: Gruppen mit CSS-Effekt rechneten ab dem linken Dokumentrand (jetzt auf das Element beschnitten), unbewegte Matrizen bekamen eine eigene Ebene, ganzzahlige Verschiebungen wurden gefiltert abgetastet, runde Ausschnitte prüften jedes Pixel auf Ecken.
- **Messen:** `NEXUS_PERF=1`; `NEXUS_DRIVE` kann jetzt `move x y` und `scroll dy`; `NEXUS_JS_PRELUDE=datei.js` läuft vor den Seitenskripten.
- **Offen:** Jede DOM-Änderung durch Skripte baut Stile, Layout und Bild ganz neu (bis ~400 ms beim Laden); Videowiedergabe fehlt; Beschreibungstext doppelt/verschoben.
- **Vorschaubilder nach dem Scrollen leer (behoben):** Die App meldet Scrollen über `__dispatchEx`, das die `IntersectionObserver` nicht neu prüfen ließ und `window` nicht erreichte. Jetzt beides (`viewportEvent` in vmdom.js, Test `scrolling_the_page_reaches_observers_and_window_listeners`).
- **Skripte warten beim Gleiten:** Seiten-Timer laufen erst, wenn die Seite steht (`next_timer`), weil YouTube pro Bild die ganze Seite neu rechnen lässt. Gemessen (gleiche Scrollfolge): beim Scrollen Median 9,3 → 4,6 ms, max 112 → 10 ms. Nach dem Stehenbleiben noch einzelne Bilder bis 100 ms.
- **Folge davon:** Wer sehr schnell an etwas vorbeiscrollt (z. B. am Kommentar-Anfang), lädt es erst, wenn er dort kurz stehen bleibt.

## Nachtrag 71 – Texte und Bilder schneller zeigen (Windows, V8)

Wunsch nach Nachtrag 70: ruckelt nicht mehr, aber Inhalte sollen schneller erscheinen. Gemessen: ein volles Neuberechnen der Watch-Seite kostet bis 75 ms Stile + 30 ms Layout und lief oft doppelt. Behoben (noch nicht committet):
- **Unsichtbare Änderungen zählen nicht mehr:** Änderungen an Knoten außerhalb des Dokuments (`Document::is_connected`), derselbe Attribut-/Textwert, Entfernen eines fehlenden Attributs (vm und V8). Test `only_changes_the_page_shows_count_as_changes`.
- **Layout vom Ausmessen wird wiederverwendet:** hat ein Skript nach der letzten Änderung gemessen (Zwangs-Layout), baut `flush_script` Stile und Layout nicht noch einmal (`measured_layout_is_current`).
- **CSS-Regelverzeichnis bleibt erhalten:** `RuleIndex` wurde bei jedem Neuberechnen neu gebaut (~12 ms). Jetzt hält die Seite ihn, bis sich Stylesheets oder Viewport ändern (`StyleRule.selectors` ist dafür ein `Arc`).
- **Gemessen** (Watch-Seite, 1280×730, gleiche Scrollfolge 34 s, je zwei Läufe): Stile 8,0 → 5,4 s, Layout 3,1 → 2,4 s, „update after scripts“ 3,8 → 2,1 s, Zeichnen 6,4 → 4,9 s; Summe etwa −27 %. Zwei Bildschirmfotos sehen richtig aus. Nicht gemessen: die Zeit, bis ein bestimmtes Bild sichtbar ist.
- **Tests:** css, engine, js, nexus, paint 726 grün; js mit `--features v8` 116 grün.
- **Schneller bauen zum Messen/Testen:** `CARGO_TARGET_DIR=target/measure CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_INCREMENTAL=true` (auch nötig, solange eine laufende `nexus.exe` die normale sperrt).
- **Offen, größte Posten:** Regel-Abgleich und Kaskade laufen weiter über alle ~2200 Elemente auf einem Kern (~35 ms); möglich wären nur die geänderten Teilbäume oder mehrere Kerne.

## Nachtrag 72 – Bilder erscheinen früher (Watch-Seite, V8)

Gemessen pro Bild (Zeit der Fenster-Ausgabe, `src` gesetzt → Anfrage → geholt → dekodiert → angewendet): Holen ~50–100 ms und Dekodieren ~1 ms waren schnell; die Zeit ging in der Hauptschleife verloren. Ein Timer-Block des Seitenskripts dauert bis 750 ms (viele Zwangs-Layouts, je Stile ~55–100 ms + Layout ~30 ms) und blockiert alles. Behoben (noch nicht committet):
- **Bildanfrage schon im Zwangs-Layout:** der Layouter in `with_js` stellt `page.image_requests(..)` gleich an den Dienst; Holen läuft während des Blocks weiter.
- **Fertige Bilder vor dem nächsten Block anwenden:** Ergebnisse des Bilddienstes liegen in `App::inbox`; `new_events` nimmt sie und zeichnet, bevor `run_timers` läuft (vorher wurde zuerst der ganze Timer-Block ausgeführt und die Warteschlange erst danach gelesen).
- **Gemessen** (Wegwerf-Profil, maximiert, gleiche Scrollfolge, Bau ohne LTO): `src` → Bitmap angewendet Median 1,00 s → 0,27 s, max 1,68 → 0,44 s (22–27 Bilder je Lauf, 1 Lauf vorher, 2 nachher). Tests nexus + nexus-engine 223 grün; zwei Bildschirmfotos sehen richtig aus.
- **Offen:** Ein Zwangs-Layout rechnet noch alle Stile neu (inkrementelles Neuberechnen nach Änderungsliste wäre der nächste große Schritt); Zeit bis zum ersten Inhalt beim Laden (~7,8 s, davon ~5 s Skripte) nicht angefasst.

## Nachtrag 73 – Stile nur für Geändertes neu berechnen (Watch-Seite, V8)

Die Messung nach Nachtrag 72 zeigte: Ruckeln beim Scrollen ist weg, die Aussetzer kommen aus Skript-Blöcken, in denen jedes Zwangs-Layout alle Stile neu rechnet (55–90 ms). Behoben (noch nicht committet):
- **Änderungsliste im DOM:** `Document::track_changes` / `take_changes` (`Change::Attr(Knoten, Name)`, `Added`, `Removed{parent,next}`, `Text`). Nur Änderungen an Knoten im Dokument werden notiert; Rohzugriff (`node_mut` auf einen verbundenen Knoten) oder mehr als 2048 Einträge → „unbekannt“ → volles Neuberechnen. Die Hosts (vm/V8) setzen Text jetzt über `set_text_data`.
- **Betroffene Elemente:** `dirty_for_changes` (nexus-css) nimmt das geänderte Element; mit Unterbaum und Folge-Geschwistern nur, wenn Regeln so etwas abfragen (`Reach` aus dem `RuleIndex`: Attributnamen auf Nicht-Subjekt-Elementen, `+`/`~`, `:nth-*`, `:last-child`, `:empty`). Tabellen-Attribute `cellpadding`/`border` wirken immer auf den Unterbaum. Laufende Übergänge/Animationen werden immer frisch gerechnet (der Animator braucht die Werte der Kaskade, nicht die schon eingeschriebenen).
- **Volles Neuberechnen bleibt**, wenn sich Stylesheets, Viewport oder Hover/Fokus-Zustand seit dem letzten Mal geändert haben, die Seite Zähler (`counter-*`) nutzt oder die Liste unbekannt ist.
- **Nebenbei gefunden:** `ComputedStyle::eq` verglich die eigenen CSS-Variablen in Hash-Reihenfolge, gleiche Stile waren deshalb oft „ungleich“ (YouTube hat ~1500 Variablen je Element). Jetzt reihenfolgeunabhängig (`CustomProps::same_as`), mit Zwischenspeicher je Variablensatz.
- **Prüfen:** `NEXUS_RESTYLE_CHECK=1` rechnet nach jedem Teil-Neuberechnen alles zusätzlich voll und meldet Unterschiede; `NEXUS_FULL_RESTYLE=1` erzwingt das alte Verhalten. Auf der echten Watch-Seite (87 Prüfläufe, V8, 1920 breit): 0 Unterschiede.
- **Gemessen** (Wegwerf-Profil, maximiert, gleiche Scrollfolge, Bau ohne LTO, je ein Lauf): Stile gesamt 8,3 s → 3,4 s (längster Einzelwert 138 → 84 ms); Timer-Blöcke über 100 ms 55 → 33, Summe 14,6 → 11,3 s. Bildschirmfotos nicht neu angesehen.
- **Tests:** 780 grün (dom, css, engine, js mit `--features v8`, nexus, paint); neu `crates/nexus-css/tests/incremental.rs` (18 Vergleiche Teil gegen voll) und ein Seiten-Test in `crates/nexus-engine/tests/page.rs`.
- **Offen:** Layout (~4 s gesamt) und Boxbau (~1,5 s) laufen weiter ganz; die längsten Blöcke beim Laden sind Skriptzeit (bis 750 ms am Stück).

## Nachtrag 74 – Layout: gleiche Anfrage nicht noch einmal rechnen (Watch-Seite, V8)

Gemessen: bei ~3600 Boxen ruft ein Layout `layout_box` ~26 000 Mal auf (Flex/Grid messen jedes Kind mehrfach, verschachtelt ergibt das ×7 je Box); ~88 % der Aufrufe hatten genau dieselben Eingaben wie ein früherer, ~75 % dieselben wie der letzte Aufruf derselben Box. Behoben (noch nicht committet):
- **Wiederverwendung:** `Layouter::layout_box` merkt sich je Box Eingabe (`BoxKey`: Breite/Höhe, `Fit`, erzwungene Maße, Zentrierung, Ursprung) und `Flow`. Dieselbe Anfrage gleich danach nimmt die Geometrie, die schon im Baum liegt. Nur für Boxen, die ein eigenes Formatierungs-Umfeld bilden (`is_bfc_root`) und ohne `absolute`/`fixed`-Box darunter (die werden gegen Boxen weiter oben platziert). Wird eine Box wirklich neu gelegt, verlieren sie und alle Eltern ihren Eintrag (Elternliste aus `prepare`).
- **Prüfen:** `NEXUS_LAYOUT_CHECK=1` legt nach jedem Layout einen zweiten Baum ohne Wiederverwendung an und meldet Unterschiede (Geometrie aller Boxen, Zeilen und Fragmente); `NEXUS_LAYOUT_REUSE=0` schaltet die Wiederverwendung aus. Auf der echten Watch-Seite: 205 Prüfläufe, 0 Unterschiede.
- **Gemessen** (Wegwerf-Profil, maximiert, V8, 1920 breit, gleiche Scrollfolge, ein Lauf je Seite, Bau ohne LTO): Layout je Aufruf Median 21 → 11 ms (p90 25 → 16), gesamt 3,4 → 2,0 s; Stile/Boxbau/Frames im Rauschen (Frames 6,4 → 6,2 s). Bildschirmfotos nicht neu angesehen.
- **Tests:** 1178 grün; neu `crates/nexus-layout/tests/reuse.rs` (verschachtelte Flex-Boxen mit Text, Grid/Tabelle/Floats, absolute Boxen: mit und ohne Wiederverwendung gleich, zwei Breiten). Ein Test schlägt fehl: `nexus-net` `h2_multiplexes_decodes_and_keeps_cookies` („connection opened by preconnect“, 1 statt 2); `nexus-net` hängt von keiner geänderten Kiste ab und ist unverändert; nicht untersucht.
- **Offen:** Boxbau (~1,3 s gesamt, ~5 ms je Aufruf) baut den Baum jedes Mal neu; Blöcke ohne eigenes Formatierungs-Umfeld werden weiter jedes Mal gelegt; Zeichnen (~3,5 s) und Skriptzeit sind die größten Posten.

## Nachtrag 75 – Mauszeiger überall „Hand“, doppelte Hashtags in der Beschreibung (Watch-Seite)

Zwei Fehler aus dem Nutzerlauf (V8). Behoben (noch nicht committet):
- **Mauszeiger:** `main.rs` hielt jedes Element mit einem JS-`click`-Listener in der Vorfahrenkette für klickbar. YouTube hängt Klick-Listener an `ytd-app`, `ytd-watch-flexy`, `html` und `document` – also überall Hand. `clickable_under_mouse` ist weg; `update_cursor` nimmt nur noch CSS-`cursor` oder „Hand über Link“ (`page_cursor(cursor_under_mouse(), link_under_mouse().is_some())`). Die Einheitstests von `page_cursor` decken das ab; im echten Lauf nicht mit dem Zeiger geprüft (Zeigerform ist im Treiber nicht sichtbar).
- **Beschreibung:** Oberste Zeile zeigte Hashtags, Zahl/Datum und Hashtags doppelt. Ursache: `classList` in `vmdom.js` war kein Array-artiges Objekt (`classList[0]` und `Array.from(classList)` ergaben `undefined`/`null`). YouTubes Scope-Suche (`Ro`: `Array.from(classList).indexOf("style-scope")`) fand nie `style-scope`; dadurch sah `getRoot().firstChild` im `yt-formatted-string` keine Kinder, `clearContents_`/`updateText_` entfernten die alten Knoten nicht, und die zweite Befüllung hängte neue an.
- **Fix:** `classList` ist jetzt iterierbar (`Symbol.iterator`, `keys/values/entries`) und per Index lesbar (V8: `Proxy`; VM ohne `Proxy`: Index-Eigenschaften werden beim Zugriff nachgeführt). Test `class_list_reads_like_an_array` in `crates/nexus-js/tests/vm_dom.rs`.
- **Geprüft:** Watch-Seite im Wegwerf-Profil (V8): `#info` hat nur noch Aufrufe, Datum und drei Hashtags einmal; Bildschirmfoto zeigt „1,8 Mrd. Aufrufe vor 17 Jahren #RickAstley #NeverGonnaGiveYouUp #OfficialMusicVideo“. Tests: alles grün außer dem bekannten `nexus-net`-Test `h2_multiplexes_decodes_and_keeps_cookies`.
- **Offen:** Links neben der Zeile bleibt ein ~84 px Versatz (zwei leere Flex-Boxen `#view-count`/`#date-text` mit je 28 px); Klick auf die Beschreibung wirft weiter `KeyframeEffect is not defined`; außerdem `CSS`, `Range.selectNode`, lottie-`getContext` fehlen; das Video selbst gibt es weiter nicht.

## Nachtrag 76 – `<video>` und `<audio>` für normale Dateien (mp4/webm), ohne YouTube

Echte Medienelemente für gewöhnliche Dateien. **Nicht** gebaut: `MediaSource`/adaptives Streaming (YouTube, googlevideo), BotGuard/Stream-Schutz bleiben unberührt. Noch nicht committet.

- **Neue Kiste `crates/nexus-media`** (reines Rust, eigener Decode-Thread je `Player`; der Fensterthread ruft nur `poll()`/`snapshot()`):
  - Container: `symphonia 0.6.1` (MPL-2.0; mp4, webm/mkv, ogg, wav, flac). Audio: AAC-LC, MP3, Vorbis, FLAC, PCM.
  - Video: H.264 über `rusty_h264-decoder/-common 0.19` (BSD-2; Constrained Baseline/Main/High, Umordnen über POC) und VP8 über `vp8-decoder 0.1.3` ((MIT OR Apache-2.0) AND BSD-3). **Beide H.264-Kisten ohne Feature `global-alloc`** – sonst setzen sie einen eigenen `#[global_allocator]` und kollidieren mit mimalloc der App.
  - Ton: `cpal 0.18.2` (Apache-2.0) nur unter Windows/macOS; sonst läuft das Video stumm. Audio-Takt ist Master (Gerätewarteschlange), ohne Gerät die Systemuhr.
  - **Nicht abgedeckt:** VP9, AV1, HEVC, Opus, DRM, MSE. `canPlayType` sagt dafür ehrlich `""` (`avc1.*`, `vp8`, `mp4a.40.2`, `mp3`, `vorbis`, `flac`, `pcm` → `probably`/`maybe`); `MediaSource.isTypeSupported` bleibt `false`. VP9 wird mit `MediaError` 4 abgelehnt.
  - Die ganze Datei wird vor dem Abspielen geholt (max. 512 MiB, kein Range-Streaming); Seek = neues Lesen ab Schlüsselbild davor; `playbackRate` wird gespeichert, wirkt aber nicht auf den Ton.
- **Skripte** (`vmdom.js`, VM und V8): ein einziger nativer Eintrag `__media(element, op, arg)` (`media_host.rs`, `vmhost.rs`, `v8host.rs`), im Fensterthread an den `MediaHub` der Seite gebunden (`Page::media_install()`, auch in `with_js`). Elemente haben `src/currentSrc/paused/ended/seeking/duration/readyState/networkState/videoWidth/videoHeight/error/buffered/seekable/currentTime/volume/muted/loop/autoplay/controls/playbackRate/…`, `play()` (Promise), `pause()`, `load()`, `canPlayType()`, `new Audio(url)`. Ereignisse: `loadstart, durationchange, loadedmetadata, loadeddata, canplay, canplaythrough, play, playing, timeupdate (250 ms), seeking, seeked, pause, ended, volumechange, ratechange, error`. **Boa** (Standard-Engine, `web.js`) hat weiter nur die alten Attrappen.
- **Engine** (`crates/nexus-engine/src/media.rs`): `MediaHub` je `Page` (`page.media`), `scan()` startet `<video src>`/`<source>`-Elemente auch ohne Skript (gedrosselt auf 250 ms; Autoplay nur mit `muted`), `tick()` liefert neue Bilder, Ereignisse, „Relayout“ (Größe bekannt) und „Repaint“ (Leiste, höchstens ~5 Hz). Quellen wie bei Bildern (`ImageSource`: `file:` nur bei Datei-Seiten, Corpus, sonst `Client::fetch_media`).
- **Layout/Paint:** `video` nimmt die Bildgröße (sonst 300×150, Seitenverhältnis des Bildes, `width`/`height` bleiben gültig); `audio controls` 300×54, ohne `controls` `display:none` (`ua.css`). `nexus-paint`: schwarzer Grund, `Item::Image` mit `object-fit`/`object-position`, Steuerleiste (`nexus-paint/src/media.rs`: Play/Pause, Zeit in Punktschrift – echte Glyphen bräuchten Textobjekte –, Fortschritt, Stumm). Das Bild geht je Frame direkt in den `DecodedCache` + `frame.image_arrived` (nur die Zeilen des Videos werden neu gemalt).
- **App (`main.rs`):** `media_work()` je Frame (Bilder, Ereignisse an `js.dispatch`, Relayout/Repaint über `pending`), 16-ms-Takt solange etwas läuft (`redraw_due`), Klick auf die Leiste (Play/Pause, Fortschritt = Seek, Stumm; Klick aufs Bild schaltet Play/Pause, nur mit `controls`) nach dem JS-`click`, wenn nicht abgebrochen.
- **Tests:** `crates/nexus-media` (7 Einheits- + 7 Integrationstests mit selbst erzeugten Dateien `tests/data/test_h264_aac.mp4`, `test_vp8_vorbis.webm`, `test_vp9.webm`; ffmpeg `testsrc2` + Sinus, lizenzfrei: Abspielen bis Ende, Seek vor/zurück, Schleife, Lautstärke, VP9/Müll/Netzfehler → Fehler), `nexus-js/tests/media.rs` (7, Attrappen-Host), `nexus-engine/tests/media.rs` (4), `nexus-layout/tests/atomic.rs` (3 neu).
- **Gesehen (Wegwerf-`APPDATA`, `NEXUS_DRIVE`, VM und V8):** Testseite `crates/nexus-media/tests/data/video.html` – mp4 im Fluss mit Leiste (480 px, Bild 320×180 skaliert), webm mit `object-fit:cover` 240×240 und `<source type>`, leeres Video 200×150. `play()` per Skript und Klick auf Play spielen (Zähler im Testbild läuft), Klick auf den Fortschritt springt, Klick auf Stumm schaltet; nach dem Ende zeigt die Leiste Play und volle Leiste; Ereignisfolge `loadedmetadata, canplay, play, pause, ended` mit richtigen Werten. Ton nicht gehört (kein Hörtest möglich), nur dass `AudioShared` im Test den Takt liefert.
- **Offen / Grenzen:** leeres `<video width=200>` wird 200×150 (Chrome: 200×100); Leiste ohne echte Schrift und ohne Lautstärkeregler/Vollbild/Untertitel; Wiedergabe hängt an `redraw_due` (16 ms), nicht an der Bildwiederholrate; `poster` wird nicht gezeigt; Datei-URL-Video nur bei Datei-Seiten; Beim Tabwechsel/Neuladen wird die Seite verworfen und mit ihr die Wiedergabe (kein Weiterlaufen im Hintergrund, aber auch kein Merken der Position); YouTube bleibt wegen `MediaSource`/Stream-Schutz unerreichbar.
- **Gesamtlauf:** `cargo test --release --workspace --exclude nexus-vm --features nexus-js/v8`: 1210+ grün, außer dem bekannten `nexus-net` `h2_multiplexes_decodes_and_keeps_cookies` (unverändert). Ein erster Lauf zeigte `images_report_load_and_media_fetches_fail_fast` rot: mein `isMedia(el)` in `vmdom.js` überschrieb das gleichnamige `isMedia(url)` (Funktionsdeklarationen im selben Gültigkeitsbereich) – umbenannt zu `isMediaEl`.

## Nachtrag 77 – MediaSource, erste Stufe (Grundlage, noch nicht YouTube)

Aufbauend auf Nachtrag 76. Nicht committet. Ziel: `MediaSource`/`SourceBuffer` mit selbst erzeugten Stücken (fMP4 H.264/AAC, webm VP8/Vorbis) abspielen, ohne Schutzschicht (BotGuard/PO-Token/googlevideo bleiben unberührt, also weiter kein YouTube).
- **Skripte (`vmdom.js`):** `MediaSource` (`readyState`, `sourceBuffers`, `duration`, `addSourceBuffer`, `removeSourceBuffer`, `endOfStream`, `isTypeSupported` ehrlich über `canPlayType`), `SourceBuffer` (`appendBuffer`, `updating`, `buffered`, `abort`, `remove` ohne Wirkung, Ereignisse `updatestart/update/updateend`), `URL.createObjectURL(mediaSource)` → `blob:nexus-mse/<id>`; `sourceopen` kommt, sobald ein Element die URL lädt; `sourceended` nach `endOfStream`. Bytes gehen als String mit Zeichen 0–255 an `__media(null, 'mse_append', id\tbytes)`.
- **Host (`media.rs`):** `MseData` je `MediaSource` sammelt alle angehängten Bytes; der Player eines `blob:nexus-mse/`-Elements wartet in seinem Fetch auf die ersten zwei Appends (Init + erstes Segment) oder `endOfStream`, dann startet er auf allem bisher Angehängten. Läuft er bis ans Ende der Daten und es kam mehr an, wird er neu auf allen Daten gestartet, springt auf die Zeit und spielt weiter (eigene Ereignisse dabei werden 600 ms unterdrückt; „ended/pause“ erst, wenn `endOfStream` kam).
- **Grenzen:** Wiedergabe ruckelt/knackt an den Nahtstellen (Neustart des Players, Ton setzt neu an); kein Ausdünnen/`remove`; kein Zeitversatz (`timestampOffset`), keine Lücken, kein Wechsel der Qualität; alle Daten bleiben im Speicher (max. 512 MiB). Nur eine echte Pufferkette pro Element: mehrere `SourceBuffer` (Audio getrennt von Video, wie bei YouTube/DASH) werden einfach in dieselbe Byte-Folge geschrieben und **funktionieren so nicht** – das ist der nächste Schritt (je Spur ein Puffer und getrennte Demuxer).
- **Nexus-VM:** läuft, aber sehr langsam (das `atob`/Byte-Umkopieren der Testseite dauert dort Sekunden); typed arrays sind dort einfache Arrays (kein `.buffer`). V8 ist das Ziel.
- **Gesehen:** `crates/nexus-media/tests/data/mse.html` (Segmente als base64, mit V8): `sourceopen`, drei Appends, `play` ab Segment 2, Neustart auf allen Daten, Ende bei 2,10 s, `ended` einmal. Tests: `nexus-engine/tests/media.rs::a_media_source_plays_what_is_appended_to_it`, `nexus-media/tests/play.rs::fragmented_mp4_plays_to_the_end` (leeres `moov` hat keine Dauer: Dauer jetzt aus den Paketen).
- **Für YouTube fehlt weiterhin:** getrennte Audio-/Video-Puffer, VP9/AV1/Opus, Range-Abrufe/UMP, Signatur/`n`-Parameter und das Token der Schutzschicht (bewusst nicht gebaut).

## Nachtrag 78 – YouTube spielt (V8, anonymes Profil): getrennte Audio-/Video-Puffer, XHR mit Binärdaten

Aufbauend auf 76/77. Nicht committet. Ergebnis: Mit `NEXUS_ENGINE=v8 NEXUS_PLAYER=1` läuft die Watch-Seite von `dQw4w9WgXcQ` in einem Wegwerf-Profil (Cookie-Dialog „Alle ablehnen“): `video.currentTime` läuft in Echtzeit (31,8 s → 37,8 s), 854×480, `readyState 4`, Bild im Bildschirmfoto zu sehen. **Ton nicht gehört.**
- **Wichtig:** `base.js` des Players wird weiter standardmäßig übersprungen (Nachtrag 4x: Wiedergabe war kein Ziel); ohne `NEXUS_PLAYER=1` gibt es kein Video. Nicht zum Standard gemacht (kostet ~2 s Ladezeit, nicht geprüft was sonst).
- **Was der Player tut (gemessen mit `NEXUS_V8_PRELUDE`):** wählt H.264+AAC (`avc1.4D401E`, `mp4a.40.2`; VP9/AV1/Opus lehnt `isTypeSupported` ab), legt zwei `SourceBuffer` an, holt Daten per **XHR POST** (`/videoplayback`, ~1,4–3,3 KB Protobuf-Body, `responseType=arraybuffer`) im UMP-Format und hängt Init- und Mediensegmente (0,7 KB; 80–720 KB) an.
- **Änderungen:**
  - `vmdom.js`/`vmhost.rs`/`v8host.rs`: asynchrones XHR liefert bei `responseType='arraybuffer'` echte Bytes (Methode `…#bin` → Body Zeichen 0–255, `toBuffer`); `addEventListener` am XHR kennt jetzt mehrere Hörer je Ereignis (vorher überschrieb der zweite den ersten) und `loadend`/`readystatechange`; `googlevideo.com/videoplayback?…` wird asynchron nicht mehr sofort abgelehnt (synchron weiter ja, wegen Blockieren; `doubleclick` weiter).
  - `MediaSource`: ein Datenstrom je `SourceBuffer` (`mse_buf`, `mse_append id\tNr\tBytes`); der Player bekommt Bild- und Tondatei getrennt (`Player::start_tracks`, `Demux::open_pair`: zwei Leser, Pakete nach Zeit gemischt, Seek auf beiden); die Seite hängt den gleichen Datenstrom erst an, wenn jeder Puffer Init + erstes Segment hat.
  - Tests: `nexus-engine/tests/media.rs::separate_video_and_audio_buffers_play_together` (getrennte fMP4-Dateien `test_frag_v.mp4`/`test_frag_a.mp4`).
- **Nicht von mir gebaut/umgangen:** BotGuard, PO-Token, Stream-Schutz. Der Player lief mit seinem eigenen Skript in unserer Engine, der Server hat geantwortet (ob er für andere Videos, mit anderer IP oder auf Dauer so antwortet, ist offen; im Sandbox-Rechner kam früher `LOGIN_REQUIRED`).
- **Offen:** Ton ungehört; Nähte (Neustart des Players bei neuen Segmenten – bei YouTube ständig: ruckelt/knackt vermutlich), Seek im Video geht über Neuaufbau, keine Qualitätswahl über 480p geprüft, VP9/AV1/Opus fehlen (längere/neuere Videos liefern evtl. nur diese), Autoplay/Mute-Verhalten, Player-Layout füllt das ganze Fenster (altes Layout-Problem „riesiger Player“, Steuerleiste von YouTube verdeckt Teile), Lautstärke/Pause über YouTubes Leiste ungeprüft. Wegwerf-Profil unter dem Scratchpad (`run2/appdata`), echtes Profil nicht angefasst.

## Nachtrag 79 – YouTube-Layout behoben; Ruckeln: Plan (noch nicht gebaut)

Nicht committet. **Layout:** Der Player (`#movie_player`) entsteht in `#player-api` ganz oben im Body und sollte von YouTubes Polymer-Code in `ytd-player` umgehängt werden (`dJt`, hängt an `pageReadyOrDataAvailable`; `ytd-player.polymerController.player_` bleibt `null`, der Schritt läuft bei uns nie). Folge: Player füllte das Fenster. Behelf am Ende von `vmdom.js`: nur auf `*.youtube.com`, bis zu 120 Versuche (500 ms/2 s), hängt `#movie_player` in `polymerController.playerContainer_`. Geprüft per Bildschirmfoto (V8, `NEXUS_PLAYER=1`): Player sitzt links neben den Empfehlungen, Titel darunter, Werbung spielt mit Bild. Echte Ursache (warum Polymer nicht fertig wird; ~99 `unhandled rejection: undefined`) offen.
**Ruckeln – Ursache:** `crates/nexus-engine/src/media.rs` (`tick`): Wenn der Player das Ende der bisherigen Daten erreicht und neue Segmente kamen, wird er komplett neu gebaut (alle Bytes neu geparst, Audiogerät neu, Seek). Das ruckelt/knackt und wird mit der Länge quadratisch teurer.
**Plan (durchgehender Datenstrom):**
1. `nexus-media/demux.rs`: `Live` (Arc<Mutex>): `push(bytes)` zerlegt fMP4 in Init (ftyp+moov) und Fragmente (…moof+mdat), Reste über Aufrufe puffern; `end/close/set_duration`. `Demux::open_live(live)` öffnet `init+frag0`; am Ende eines Fragments (`next_raw`) wird mit `init+frag[n]` neu geprobt; fehlt Nachschub → neues `Packet::Wait` (statt `None`), nach `end` → `None`. Paar (Video+Audio): `next_pair` gibt Wait, wenn eine Seite wartet. Seek im Live-Modus immer über Scan ab Fragment 0 (Schlüsselbilder neu, `scanning`-Flag lässt Wait zu End werden).
2. `player.rs`: `run` in „Demux öffnen“ und „abspielen“ teilen; `Player::start_with(open: Box<dyn FnOnce()->Result<Demux,String>+Send>, …)`; `step` schläft kurz bei `Wait`, `finish` nicht aufrufen.
3. Hub (`media.rs`): `MseBuf{live: Arc<Live>, video}`, kein `fetched/snapshot/mse_fetch`, keine Neubau-Logik (`quiet/resume/settle_until` entfallen); `mse_append` ruft `live.push`, `mse_end` `live.end`, `Mse::drop` `live.close`; Öffner wartet bis jeder Puffer Init+1 Fragment hat. JS: `MediaSource.duration`-Setter per neuem Op `mse_duration` an `Live::set_duration`.
4. Tests: bestehende MSE-Tests (`a_media_source_plays…`, `separate_video_and_audio_buffers…`) bleiben; neu: Segmente einzeln nach dem Start anhängen und prüfen, dass kein Neustart (`loadedmetadata` nur einmal) und Zeit durchläuft.
**Offen sonst:** Ton nicht gehört, VP9/AV1/Opus, Qualität >480p, Seek/Pause über YouTubes Leiste, `NEXUS_PLAYER=1` noch nicht Standard.

## Nachtrag 80 – MediaSource als durchgehender Datenstrom (Ruckeln an den Segmentnähten)

Nicht committet (Stand 21.12.2026). Plan aus Nachtrag 79 gebaut:
- `nexus-media/src/live.rs` (neu): `Live` zerlegt fMP4 in Fragmente, liest `tfdt`/`trun` selbst (symphonia ignoriert `tfdt`), behält höchstens 96 MiB je Puffer; webm wird erst nach `endOfStream` geöffnet.
- `demux.rs`: `open_live`, `Packet::Wait`/`Config` (Qualitätswechsel), Seek je Fragment. `player.rs`: `start_with`, die Uhr steht, solange der Strom leer ist (`starved`).
- `nexus-engine/src/media.rs`: kein Neubau des Players mehr; `mse_buffered` kommt aus den Fragmentzeiten, neuer Op `mse_duration`.
- Test neu: `segments_appended_while_playing_go_on_without_a_restart`.
- **Tests:** `cargo test --release -p nexus-media -p nexus-engine`: 206 grün, 0 rot. **Offen:** auf der echten Watch-Seite prüfen (`NEXUS_ENGINE=v8 NEXUS_PLAYER=1`) – dort noch nicht gelaufen. Ganz alte, verworfene Abschnitte werden beim Zurückspulen nicht neu geladen.

## Nachtrag 81 – Nachtlauf 21.12.: MediaSource geprüft, Video und Seite schneller

Alles auf `main-m5rm6p-wmbmvh-ym60l2` committet und gepusht. Gemessen in der Cloud (Linux, 4 Kerne, Xvfb, V8, Bau ohne LTO), vorher/nachher abwechselnd, Median aus je 3 Läufen. **YouTube selbst nicht gemessen:** Aus der Sandbox kam die Sperrseite („ungewöhnlicher Datenverkehr“). Das habe ich nicht umgangen; gemessen wurde mit lokalen Testvideos und selbst gebauten Seiten (Watch-ähnlich: ~40 Empfehlungen, 30 Kommentare, 3500 CSS-Regeln, Player-Leiste per `setInterval` 250 ms). Auf Windows ist nichts davon geprüft.

### 1. MediaSource (Nachtrag 80) geprüft und repariert
- Fragmente nach Zeit statt Anhänge-Reihenfolge; Seek in noch nicht Geladenes wartet und läuft dann dort; Lücken warten.
- `abort()` verwirft halbe Segmente (vorher hing der Strom danach); `remove()`, `timestampOffset`, `changeType`; `buffered` je Puffer.
- Daten nach `endOfStream` werden wieder gelesen; `duration` vor `addSourceBuffer` bleibt erhalten.
- Qualitätswechsel: Decoder wird vorher geleert, `resize`-Ereignis, neue Ton-Konfiguration.
- `waiting`/`playing` beim Leerlaufen (auch wenn der Sprung vor dem ersten Bild kommt – vorher fehlte `waiting` dann in etwa jedem zweiten Testlauf); die alte `MediaSource` wird freigegeben. Speicher: höchstens 96 MiB je Puffer.
- Neue Tests: `crates/nexus-media/tests/live.rs`, dazu Fälle in den Engine- und JS-Medientests.

### 2. Video-Wiedergabe
| Posten | vorher | nachher |
|---|---|---|
| Zeichnen 480p auf 1200 px | 16 ms | 4 ms |
| Zeichnen in abgerundetem Player-Rahmen | 27 ms, 11–26 Bilder verworfen | 12 ms, 0 verworfen |
| YUV→RGBA 480p / 720p | 1,25 / 2,3 ms | 0,5 / 0,85 ms |
| Verspätung der Bilder (Median) | ~6 ms | 0 ms |
| Frames in 9 s bei 30-fps-Video | 551 | 299 |

- Dekodieren (`rusty_h264`, fremde Kiste) bleibt: ~2,3 ms (480p), ~4,2 ms (720p). Nicht optimiert.
- **`setInterval` lief im Fenster nie**, wenn kein einmaliger Timer mehr offen war (Fortschrittsbalken und Uhren standen). Behoben.

### 3. Seite allgemein
- **Skript-Änderungen ohne neues Layout:** Ändern sich nur `class/style/id/data-*/aria-*/role/tabindex/title` (außerhalb von `<svg>`) und nur Mal-Eigenschaften oder `translate`, werden die Boxen gepatcht. Neu gezeichnet werden nur die geänderten Zeilen. Watch-Testseite: 95 % der Frames 21 → 13 ms; pausiert mittlerer Frame 21 → 7 ms. Nebenbei behoben: `:hover { transform: translate(..) }` verschob nichts. Test: `crates/nexus-engine/tests/restyle_paint.rs` (Kurzweg und volles Layout müssen dieselbe Anzeigeliste geben).
- **Inline-SVG-Icons** wurden nach jeder Änderung neu kodiert. Bei 400 Icons: Neu-Berechnung 6,6 → 1,6 ms, Frame 18,5 → 13 ms.
- **`appendBuffer` (V8):** Bytes direkt statt als Zeichenkette: 20–27 ms → unter 1 ms je 2 MB (das war ein Ruckler je Videosegment).
- **Eigene Engine:** `appendBuffer` kam dort nur mit Nullen an (`new Uint8Array(puffer, offset, länge)` sieht den Puffer nicht). Umgangen in `toBinary`; der Fehler in der VM selbst besteht noch.

### Verworfen
- Vektorisierte Fensterkopie: im Mikrotest schneller, in der App beim Scrollen langsamer (3,35 → 3,7 ms). Zurückgenommen.
- Scrollen: mittleres Bild schon ~3,4 ms (p95 ~4,5 ms) auf den Testseiten; nichts geändert. Ladezeit (Stile, Boxbau, Layout) ebenfalls nicht verändert.
- Binärer XHR direkt als `ArrayBuffer`: die längste Pause ist ~12 ms je 2 MB; der Umbau lohnt vorerst nicht.

### Offen
- `fetch(..).arrayBuffer()` lieferte immer einen leeren Puffer (behoben, Nachtrag 82).
- Boxbau wird bei echten Layout-Änderungen weiter komplett neu gemacht (Nachtrag 74).
- `NEXUS_PLAYER=1` ist weiter nicht Standard; VP9/AV1/Opus fehlen; Ton nie gehört.
- **Tests (ganzer Workspace, `--features nexus/v8,nexus-js/v8`):** 1267 grün (nach Nachtrag 82: 1272), nur der bekannte `existing_relative_path_on_the_command_line_opens_the_file` rot.

## Nachtrag 82 – Weitergemacht, während du weg warst (22.12.)

- **Windows-Bau geprüft:** `cargo check --target x86_64-pc-windows-gnu -p nexus -p nexus-shot` läuft durch, samt Ton-Code (`cpal`), der unter Linux nie übersetzt wird. Ohne V8 (über Kreuz nicht baubar); der V8-Teil hat keine Windows-Sonderfälle. Kein Test unter echtem Windows.
- **`fetch().arrayBuffer()`** liefert jetzt die Bytes (vorher immer leer); `new Response(bytes)` behält sie. Test: `crates/nexus-js/tests/vm_fetch_body.rs`. Es fehlen weiter `Response.body` (Streams) und `blob()`.
- **Nach einem Layout bleibt das Fensterbild**, nur geänderte Zeilen werden gemalt. Pausierte Watch-Testseite: komplette Neuzeichnungen 10 → 1, Zeichenzeit ~100 → ~37 ms in 9 s.
- **Große Flächen auf bis zu 4 Kerne** (`crates/nexus-paint/src/bands.rs`), pixelgleich geprüft (`tests/bands.rs`). Im Fenster 1920×1040: ganze Fläche Median 8,7–11 → 6,5–7,8 ms. Kleine Flächen (Scrollen) wie vorher. Abschalten: `NEXUS_PAINT_THREADS=1`.
- **`backdrop-filter`:** wird wieder komplett und in einem Stück gezeichnet (Teilstücke geben Nähte). Beim Scrollen (nur neuer Streifen) besteht die Naht-Möglichkeit wie schon früher.
- Für spätere Tests: fertige HTTP-Antworten liegen in einer Schlange für alle Skript-Umgebungen; parallele Tests nehmen sie sich gegenseitig weg (in der App läuft immer nur eine).

### Was als Nächstes lohnen könnte
1. **Ausgabe von deinem Windows-Rechner** (`NEXUS_PERF=1`, YouTube laden, Video ansehen, scrollen): ohne sie ist offen, was dort wirklich bremst.
2. Boxbau nur für Geändertes (Nachtrag 74): größter eigener Posten beim Neu-Layout, aber großer Umbau mit Fehlerrisiko.
3. `NEXUS_PLAYER=1` zum Standard machen, wenn dein Test gut ist (kostet ~2 s Ladezeit).
4. `Response.body`/`blob()`, falls Seiten daran scheitern.

## Nachtrag 83 – Windows-Test auf GitHub, Video und Seite flüssiger (22.12.)

**Windows wird jetzt wirklich getestet.** `.github/workflows/windows.yml` (nur Branch `main-m5rm6p-wmbmvh-ym60l2`) baut mit V8 auf einem Windows-Rechner von GitHub, spielt lokale Videoseiten im echten Fenster (`tools/smoke/`, Full HD, kein Netz) und lässt alle Tests laufen. Ergebnis: in GitHub unter „Actions“ → Lauf → Hinweise (`pace:` = Bildabstände, `stutters` = Bilder, die mehr als 1,5 Bildlängen auf sich warten ließen). Dort gibt es keinen Grafikchip und keinen echten Monitor, und die Rechner schwanken von Lauf zu Lauf bis zum Doppelten.

- **Fehler behoben:** Textfarbe unter der Maus (`:hover` bei Links) wurde nicht gezeichnet (älter als diese Woche). Gefunden vom Zufallstest `crates/nexus-engine/tests/restyle_fuzz.rs` (`NEXUS_FUZZ_SEEDS=3000` für lange Läufe).
- **Fehler behoben:** Hängte eine Seite nach dem Videoende Daten an und beendete sofort wieder, wurden sie nie gelesen.
- **Zeitanzeige ohne Seitenaufbau:** Ändern sich nur Ziffern gleicher Breite, werden nur die Zeichen getauscht. Testseite: Seitenaufbauten beim Abspielen 16 → 5.
- **Tonuhr geglättet:** Windows holt den Ton in ~10-ms-Blöcken, die Bilduhr sprang genauso (`audio.rs`).
- **Fenster kopiert nur noch geänderte Zeilen.** Linux, je 3 Läufe abwechselnd: Fensterfaden 12 % weniger Rechenzeit bei 60 Bildern, 16 % bei 30 Bildern mit Ton.
- **Geformter Text wird gemerkt** (`nexus-text/src/shape.rs`): Bei jedem neuen Layout wurde jeder Text neu geformt (~86 % des Kasten-Aufbaus). Testseite mit 2500 Kästen: Kasten-Aufbau 19 → 4 ms, ganzer Neuaufbau 34 → 21 ms; in der App beim Nachladen von Kommentaren 22 → 14 ms je Änderung.
- **Seiten-Zugriffe aus Skripten (V8, Testseite mit 10 000 Knoten):** `contains` 47 → 0,2 µs (durchsuchte den Unterbaum), `children.length` 20 → 0,5 µs und `childNodes[i]` 19 → 0,2 µs (Liste wurde jedes Mal neu gebaut; jetzt bis zur nächsten Baum-Änderung dieselbe), `querySelector('#id')` 174 → 59 µs, andere `querySelector` ~20 % schneller.
- **Windows-Messwerte (letzter Lauf, ohne Grafikchip):** 720p/1080p mit 30 und 60 Bildern/s ohne Ruckler (außer 1 Aussetzer beim allerersten Start); 1080p60: 0 ausgelassene Bilder auf einem schnellen Testrechner, etwa 5 % auf einem langsameren. Kopieren ins Fenster je Videobild 3,4 → 1,8 ms.

### Ausprobiert und wieder entfernt
- **H.264-Dekoder von Windows (Media Foundation):** nur beim reinen Dekodieren schneller (8 statt 14 ms je 1080p-Bild); im Programm bei 1080p60 105 statt 35 Bilder ausgelassen und mehr Rechenzeit. Steht in der Historie (Commit `06790bf`).
- **Bilder im Takt des Monitors holen:** mal weniger, mal mehr unruhige Bilder, also kein Beleg (Commit `a253a4b`). Die scheinbar dreimal kleinere Rechenzeit war ein Zählfehler von Windows.

### Offen / was du auf deinem PC prüfen kannst
1. YouTube-Video ansehen (am besten 1080p60): ruckelt es, stimmt Ton zu Bild? Bei Problemen mit `NEXUS_PERF=1` starten und die Ausgabe schicken.
2. Lange Skripte von YouTube halten weiter auch das Video an (alles in einem Faden). Abhilfe wäre, das Video aus einem eigenen Faden anzuzeigen: großer Umbau.
3. Erster Start nach dem Hochfahren kann beim ersten Fensterbild 1–4 s hängen (auf dem Testrechner gesehen; Ursache noch nicht eingegrenzt).

## Nachtrag 84 – Test auf dem Windows-PC, YouTube-Bilder, Speedometer (22.12.)

- **Bilder:** bis zu 24 gleichzeitig über HTTP/2, Neuestes zuerst; Grenze je Seite 20.000. Bilder mit fester Größe kommen ohne neues Layout ins Bild. Jedes `<img>` hört jetzt `load`/`error`, auch wenn das Bild schon bekannt war. `IntersectionObserver` schaut nach jedem Layout und vor den Zeitgebern der Seite. Watch-Seite: 60 statt 9 von 81 Profilbildern geladen.
- **Module auf V8** (`crates/nexus-js/src/v8modules.rs`): statische und dynamische Importe, eingefügte Modul-Skripte.
- **Behoben:** Maß ein Skript die Seite aus, wurden seine Änderungen angeordnet, aber nie gemalt (`Page::unpainted`). Suchte ein Klick das Element unter der Maus, galten veraltete Kästen als aktuell.
- **Speedometer 3.1** startet jetzt sichtbar und bleibt dann stehen: `<iframe>` hat keine eigene Seite und keine Skripte.
- **Windows-Lauf auf GitHub** startet jetzt auch bei Pushes auf `claude/**`.

### Offen: andere Webseiten (mit V8 auf dem PC gesehen)
1. `duckduckgo.com/?q=…` bleibt weiß: `TypeError: Cannot set property code of Error which has only a getter` in `new DOMException` (`vmdom.js`, `this.code = 0`; das Hilfsskript der Seite legt `code` als Getter auf den Prototyp). Danach fehlt `syncWithLegacyHistory`. Der Klick auf einen Treffer (weiße Seite laut Nutzer) ist noch nicht nachgestellt.
2. heise.de: `Cannot read properties of null (reading 'consent')`, `… undefined (reading 'duration')`.
3. de.wikipedia.org: `ext.math.mathjax failed to load`, `… undefined (reading 'includes')`.
4. github.com: `… undefined (reading 'aborted')`, `tool-tip.connectedCallback: … undefined (reading 'call')`.
5. YouTube: `KeyframeEffect`, `CSS` und canvas `getContext` fehlen.

## Nachtrag 85 – Gewöhnliche Webseiten (22./23.12.)

Ziel: normale Seiten mit JavaScript sehen richtig aus und funktionieren, nicht nur YouTube. Alles unten gilt für V8 (`--features v8`, `NEXUS_ENGINE=v8`). Keine Sonderfälle für einzelne Seiten; die alten YouTube-Anpassungen in `vmdom.js` blieben.

### Vorher / nachher
Textmenge der Seite und Zahl verschiedener Skriptfehler, leeres Profil, etwa 10 s nach dem Öffnen. „Vorher“ = `0eea33b` unter Linux, „nachher“ = Windows-Lauf auf GitHub (Lauf 51250864408, Commit `2493fdc`; Tests dort: 1634 bestanden, 0 rot, 3 ausgelassen). Ein Teil des Textzuwachses kommt daher, dass Text in Inline-Elementen jetzt mitgemessen wird; ob eine Seite leer ist oder nicht, ändert das nicht.

| Seite | vorher Text / Fehler | nachher Text / Fehler |
|---|---|---|
| duckduckgo (Suche) | 0 / 2, weiß | 6574 / 0 |
| … Klick auf Treffer | ging nicht | Wikipedia-Seite, 46638 / 0 |
| heise.de | 20363 / 1 | 30481 / 0 |
| de.wikipedia.org | 146 / 0 (Wikipedia: „Too many requests“) | 46638 / 0 |
| github.com | keine Seite (von Linux aus gesperrt) | 6480 / 0 |
| tagesschau.de | 11236 / 1 | 13097 / 0 |
| spiegel.de | 10103 / 4 | 30707 / 0 |
| bbc.com | 7585 / 6 | 9195 / 2 |
| MDN | 4774 / 16 | 6497 / 0 |
| YouTube-Suche | 785 / 3 | 8578 / 1 (kein ServiceWorker) |
| twitch.tv | 40 / 0 | 6649 / 0 |
| ebay.de | keine Seite | nur Fehlerseite von eBay |
| amazon.de | 0 / 3 | 0 / 1, leer (Bot-Prüfung) |
| reddit.com | 0 / 1 | Windows-Lauf: keine Seite; von Linux aus 14619 / 0 |
| npmjs.com | Bot-Prüfung | Bot-Prüfung |
| Steam | 7514 / 0 | 9241 / 0 |
| ikea.com | 7872 / 5 | 10103 / 0 |
| w3schools.com | 4337 / 3 | 5433 / 2 |
| bing.com | 1720 / 1 | 4211 / 0 |

Manche Seiten weisen den Rechner ab, von dem die Anfrage kommt: ebay überall, reddit nur auf dem GitHub-Rechner, github nur hier unter Linux. Der Lauf nennt das und wird davon nicht rot. Die Fehlerseite von ebay zählt er als „ok“, sie ist aber keine. DuckDuckGo zeigte dem Linux-Rechner nach vielen Aufrufen auch einmal eine Bot-Prüfung; in den Windows-Läufen kam sie nicht. amazon (AWS WAF) und npmjs (Cloudflare) prüfen auf Bots; das wird **nicht umgangen**.

### Windows-Lauf für echte Seiten
`tools/smoke/sites.py` mit `tools/smoke/sites.txt`: jede Seite mit leerem Wegwerf-`APPDATA`, Zeitlimit, Textmenge, Bildfüllung, Skriptfehlern; Ergebnis als Hinweise am Lauf, Bilder als Artefakt. `tap <css>` klickt wie die Maus (Suche → Treffer). Neu für `NEXUS_DRIVE`: `tap`, `type <text>`, `key <Name>`.

### Was neu ist
- **`webstd.js`** (nur V8): Browser-Funktionen nach Standard – `DOMException`, Listen, Formulare, URL, Streams, `fetch`, Speicher, Verlauf, `Range`, Parser, Krypto, Animationen, Beobachter. Gleiche-Herkunft-Regel und CORS, Speicher je Herkunft, `async`/`defer`-Reihenfolge, `load`/`error`.
- **Eigene Rahmen** (`<iframe>`), siehe unten.
- **Shadow DOM** mit eigenen Bäumen in Dokument, Kaskade, Layout und Ereignissen; `:has()`, `:scope`, `:lang()`, `:defined`.
- **`getComputedStyle`** antwortet für den jetzigen Stand; Skripte dürfen messen, so oft es in 1 s passt (vorher 8-mal, danach kamen Nullen).
- **Stildateien, die Skripte einhängen**, werden geladen; CSSOM-Regeln les- und änderbar.
- **Canvas 2D** (`canvas.js`, `nexus-paint/src/canvas.rs`), mit Chromium verglichen.
- **Formularfelder** mit den Maßen von Chrome, Text mittig; Knöpfe sind `inline-block`; Text allein in Flex/Grid ist ein eigenes Element; gestreckte Elemente ordnen ihren Inhalt neu an.
- **Farben** (`nexus-css/src/color.rs`): `oklch`, `oklab`, `lab`, `lch`, `hwb`, `color()`, `color-mix`, `light-dark` (immer hell), `rgb(from …)`, Systemfarben; dazu `env()`, `cqw` & Co. (nach Fenstergröße), neuere Schlüsselwörter.
- **`style.x = wert`** wird als CSS gelesen: Offenes wird geschlossen, Ungültiges ändert nichts (heise setzt `calc(100% - 0px` ohne Klammer).
- **Tastatur:** Seiten bekommen richtige `keyCode`, `code`, `charCode`, `repeat` (vorher `keyCode` 0). Enter/Leertaste drücken den Knopf oder das Häkchen mit dem Fokus.
- **Absturz behoben:** Tabelle mit leerer Zeilengruppe; ein Panic im Layout beendet das Fenster nicht mehr.

### `<iframe>`s
Jeder Rahmen hat eine eigene `Page` und einen eigenen V8-Kontext.
- `crates/nexus-js/src/v8frames.rs`: Bereiche. Ruft ein Skript über die Grenze, wird der Zustand für diesen Aufruf getauscht. Ohne Rahmen kostet das eine Abfrage.
- `crates/nexus-engine/src/frames.rs`: Laden, Größe, Bild (Kind zuerst, als verschobene Teilliste), Maus, Tastatur, Formulare, Auswahllisten, Rollen.
- **Trennung:** Nur gleiche Herkunft kommt hinüber, das entscheidet Rust. Fremde Rahmen sehen `postMessage`, `location =`, `closed`, `length`, `parent`, `top`. `sandbox`, `X-Frame-Options`, `frame-ancestors` gelten. Fremde Rahmen bekommen keine Cookies.
- **Bremsen:** höchstens 40 Rahmen je Seite, 4 Ebenen; geladen nach der Hauptseite; ohne Skripte kein Bereich.
- **Speedometer 3.1:** alle 31 Teile laufen einzeln bis zum Ende (Linux). Keine Gesamtzahl gemessen.
- **Offen:** Video im Rahmen; Tab springt nicht von der Hauptseite in einen Rahmen hinein; `transferable` Knoten/Blobs.

### Module erst laden, wenn sie gebraucht werden (nach Nachtrag-Stand `e48b172`)
- **Ursache (Steam blieb im Windows-Lauf 51230530859 leer):** Vor dem ersten Bild wurden auch alle Module geholt, die nur in `import("…")` stehen, bei Steam 846 Dateien.
- **Jetzt (nur V8):** Vorab kommen nur die festen Importe (`static_imports`). `import()` holt den Rest im Hintergrund, jede Datei einmal, alle nebeneinander (`__moduleGraph` in `webstd.js`, `is_missing`/`module_needs` in `v8modules.rs`). Steam: erstes Bild nach 1,2 statt 4,3 s (Linux, erster Aufruf). Test: `nexus-js/tests/module_graph.rs`.
- **Zwei alte Fehler dabei gefunden:** Ein ladender Rahmen löschte die Module und die `importmap` der Hauptseite (`set_modules` wechselte den Bereich nicht), und `import()` konnte im falschen Bereich laufen. Tests in `nexus-engine/tests/frames.rs`.

### Geschwindigkeit YouTube
Suchseite, Linux, alt (`0eea33b`) gegen neu, Reihenfolge gemischt, Median:

| | alt | neu |
|---|---|---|
| Zeit bis 5 Treffer stehen, 24 Läufe | 2749 ms | 2674 ms |
| dieselbe Messung, letzter Stand, 14 Läufe | 2838 ms | 2928 ms |
| Rechenzeit Hauptfaden nach 3,9 s, 24 Läufe | 2445 ms | 2485 ms |
| Rechenzeit Hauptfaden nach 8,3 s, 11 Läufe | 2940 ms | 3500 ms |
| dieselbe Messung, letzter Stand, 10 Läufe | 3080 ms | 4215 ms |

- **Bis zu den Treffern** liegt der Unterschied in der Streuung (einzelne Läufe 2,2–4,5 s).
- **Danach rechnet der neue Stand mehr**, je nach Messreihe 20–35 %. Hauptgrund laut Profil: YouTube richtet jetzt auf der Suchseite seinen Player ein (`initPlayer_`, im alten Stand kam das nicht vor) und fragt dabei oft nach Größen; jede Frage nach einer Änderung kostet ein Layout der ganzen Seite (~7 ms). **Nächster Schritt wäre ein Layout nur für den geänderten Teil.**
- **Schon beschleunigt:** Stildateien werden nur neu gelesen, wenn sich eine geändert haben kann (`Document::sheets_version`); vergebliche globale Namen durchsuchen nicht mehr das Dokument (`Document::ever_named`); kleine Stiländerungen kosten in der Kaskade ~0,5 ms (`Filters` in `cascade.rs`); Größen-Beobachter erzwingen kein eigenes Layout mehr (`nexus-js/tests/watched_sizes.rs`).
- Geprüft mit `NEXUS_RESTYLE_CHECK=1` auf sechs Seiten: 354 von 357 Teilberechnungen gleich der vollen. Die 3 übrigen betreffen einen bewegten Knopf bei IKEA; dieselbe Abweichung gab es schon vor der Beschleunigung.

### Geänderte Tests (Erwartung war falsch oder überholt, geprüft gegen Chromium)
- `document.all` zählt als falsch (`vm_dom.rs`); Kindlisten sind lebendig, `before.length` 2 → 1 (`v8_engine.rs`); `:has()` (`selectors.rs`); deklarative Schattenwurzeln (`parse.rs`).
- `oklch(…)` stand in vier Tests als Beispiel für „ungültig“ (`cascade.rs`, `properties.rs`, `stylesheet.rs`, `values.rs`); dort steht jetzt `rgb(1 2, 3)` bzw. `oklch(0.5 0.1)`.
- Maße und Art von Formularfeldern (`ua.rs`, `atomic.rs`), Text allein in Flex/Grid (`box_tree.rs`).

### Schon vorher rot
- Mit `NEXUS_ENGINE=v8` oder `vm`: 7 Tests in `nexus-engine/tests/modules.rs` und `page.rs a_click_handler_changes_the_style_after_restyle` (sie verlangen Boa). Ohne die Variable grün.
- `existing_relative_path_on_the_command_line_opens_the_file`: nur unter Linux rot.
- `image_service the_latest_requests_come_first…` hängt von der Zeit ab und kann unter Last ausfallen.

### Werkzeuge
`NEXUS_VMDOM_JS`, `NEXUS_WEBSTD_JS`, `NEXUS_CANVAS_JS` (Skriptdatei ohne Neubau tauschen), `NEXUS_V8_PRELUDE=<datei>` (läuft in jedem Bereich, auch in fremden Rahmen), `NEXUS_V8_FLAGS`, `NEXUS_JS_SAMPLE`, `NEXUS_RESTYLE_CHECK=1`, `NEXUS_FULL_RESTYLE=1`.

### Bekannte Lücken
- **Seiten:** bbc: Adressen mit `&amp;` im Skript; bing: `AcfBase` fehlt; amazon: `importKey`-Verfahren; w3schools: `qobjects`, XPath.
- **Netz/Speicher:** CSP (außer `frame-ancestors`), SameSite/Sec-Fetch, ServiceWorker und `caches`, IndexedDB (schlägt ordentlich fehl).
- **CSS:** `@font-face` in später geladenen Stildateien, `subgrid`, `round()`, `filter`/`clip-path: url()`, `clip-path: path()`, `exportparts`, `linear()` nur ungefähr, `baseline` wie `start`, `getBoundingClientRect` ohne Drehung/Skalierung.
- **Canvas:** kein WebGL, kein `filter`, keine Videobilder, `captureStream`.
- **Formulare:** `<select multiple>`/`size` erscheint als Aufklappliste, Dateiauswahl nur als Text, `<button is=…>`.
- Farbige Emoji unter Linux als Kästchen; Windows nicht geprüft.

## Nachtrag 86 – Nur Geändertes neu anordnen, Darstellung echter Seiten, Dunkelmodus (23.12.)

Gemessen auf dem Windows-PC des Nutzers, V8, Zweig `claude/windows-incremental-layout`.

### Neu anordnen nur, wo sich etwas geändert hat
- **`crates/nexus-layout/src/carry.rs`**: Nach einer Änderung übernimmt das Layout alle Kästen, deren Inhalt, Stil und Platz gleich blieben, aus dem vorigen Baum. Das Ergebnis muss genau dasselbe sein wie ein volles Layout.
- **Stile gezielter** (`selectors.rs`, `cascade.rs`: `Reach`, `Places`): Regeln mit Geschwistern, Stelle (`:nth-child`) und Leere (`:empty`) rechnen nur noch die betroffenen Elemente neu.
- **Fenster**: nur geänderte Zeilen werden kopiert (`frame.rs`, `merge()`), 22 → 3,5 ms je Bild.
- **`isConnected`/`getRootNode`** über eine eigene Funktion (`__root`) statt über die Elternkette in JavaScript.
- Je YouTube-Suche: Layout 758 → 162 ms, Stile 1259 → 834 ms (Summen eines Laufs).
- **Beweis der Gleichheit:** `tests/carry.rs` baut Zufallsseiten, ändert sie und vergleicht Teil- mit Voll-Layout; über 30.000 Seiten ohne Unterschied. Auf acht echten Seiten 275 Layouts verglichen, 0 verschieden.

### YouTube-Suche alt gegen neu
Alter Stand `0eea33b` gegen diesen, abwechselnd, leeres Profil, je 10 Läufe, Median:

| | alt | neu | paarweise |
|---|---|---|---|
| 5 Treffer sichtbar | 2042 ms | 2000 ms | −3,8 % |
| Rechenzeit Hauptfaden nach 4 s | 2656 ms | 2641 ms | +1,1 % |
| Rechenzeit Hauptfaden nach 8,3 s | 4211 ms | 4312 ms | +4,0 % |
| Rechenzeit ganzer Prozess nach 8,3 s | 7250 ms | 7664 ms | +3,5 % |

Die Läufe streuen stark (1783 bis 3921 ms bis zu den Treffern). Ein früherer Vergleich am selben Tag (14 Läufe, vor den letzten Korrekturen) gab −12,4 % bis zu den Treffern und +7,7 % Prozess. Also: Treffer etwas früher, insgesamt etwas mehr Arbeit. Die Mehrarbeit entsteht nach den Treffern, wenn YouTube seinen Player vorbereitet.

### Dunkelmodus und Suche
- **`prefers-color-scheme`** folgt der Windows-Einstellung (`Device::dark`; für Skripte `nexus_js::set_prefers_dark`), auch beim Umschalten im Betrieb. Vorher immer hell.
- **`color-scheme`** und `<meta name="color-scheme">`, `light-dark()`, Systemfarben, Felder und Knöpfe haben eine dunkle Fassung; Werte aus Edge gelesen. Nur Seiten, die es selbst anbieten, werden dunkel. Eine helle Seite in einem Rahmen einer dunklen bekommt weißen Grund.
- Die dunklen Farben der Felder stehen jetzt in `ua.css` (`light-dark(…)`). `dark_control`, das Browserfarben am Farbwert erkannte, ist weg: Es hätte auch Knöpfe verdunkelt, die eine Seite selbst weiß macht.
- **Leiste** dunkel oder hell wie Windows.
- **Suche** geht an `duckduckgo.com` (vorher die einfache Fassung `html.duckduckgo.com`). Start ohne Adresse und neuer Tab zeigen dessen Startseite (`nav.rs`: `HOME`); der Fokus bleibt in der Leiste, die Adresse ist markiert.
- **YouTube bleibt hell:** Sein Server führt Nexus nach dem Namen als alten Browser (`kevlar_legacy_browsers`) und fragt dann nicht nach dem Wunsch. Von Hand im Menü geht es. Der Name wird nicht gefälscht.

### Darstellung (jeweils mit Edge verglichen, mit Test)
- Tabellen: Spaltenbreiten nach CSS Tables 3, fehlende Zeilen/Zellen werden ergänzt, zusammengelegte Ränder vor dem Messen.
- Flex: `flex: 1` in einer Spalte ohne Höhe (Basis `0%` = Inhalt), `min-height`/`max-height` einer Spalte werden verteilt, `align-content` mit einer Zeile, `flex: 300px`.
- Grid: `min-height` streckt die Zeilen. Floats mitten in der Zeile bleiben neben dem Text.
- `calc()`, `min()`, `max()`, `clamp()` auch, wo nur eine Länge erlaubt ist; `overflow-wrap` mit `nowrap`; `clip: rect(…)`; Weichzeichner am Bildrand.
- DOM: Attribute von SVG behalten ihre Schreibweise (`viewBox`; Pfeile bei Reddit), `template.innerHTML` liest und ersetzt den Inhalt.

### Geänderte Tests
- `nexus-layout/tests/float.rs`, `float_anchored_mid_paragraph`: Float bei y 0 statt 10, wie Edge.
- `nexus-engine/tests/page.rs`, `password_shows_bullets_and_dark_scheme_darkens_the_field`: Rand `#858585` statt `#626262`, Text weiß statt `#e8e8e8`, wie Edge.
- `nexus-engine/tests/nav.rs`: neue Adresse der Suche (Wunsch des Nutzers).
- `nexus-css/tests/colors.rs`: liest die helle Fassung einer Farbe ausdrücklich; Werte unverändert.

### Tests und Diagnose
- `cargo test --release --workspace --features nexus/v8,nexus-js/v8`: 1494 bestanden, 0 rot.
- `NEXUS_ENGINE=v8 … -p nexus-js -p nexus-engine --features nexus-js/v8`: 412 bestanden, 8 rot; das sind die schon vorher roten (7 in `modules.rs`, `a_click_handler_changes_the_style_after_restyle`).
- `import_fetches_a_graph_without_stopping_the_page` hat eine Grenze von 50 ms und wurde unter Last zweimal rot (63 ms), sonst grün.
- Neu: `NEXUS_LAYOUT_CHECK=1` (jedes Teil-Layout mit dem vollen vergleichen), `NEXUS_LAYOUT_REUSE=0` (aus), `NEXUS_FUZZ_SEEDS`/`NEXUS_FUZZ_FIRST` (Zahl und Anfang der Zufallsseiten), `NEXUS_THEME=dark|light`.

### Offen
- Regeln der Seite für `fill` an Formen **in** einem `<svg>` wirken nicht (nur am `<svg>` selbst): Das MDN-Logo ist dunkel auf dunkel.
- `ch` ist fest 0,5 em statt der Breite der „0“.
- Bing-Logo braucht `content: url(…)` an Elementen. `getComputedStyle` ist unter `display: none` leer. `getBoundingClientRect` in einem Rahmen gibt von außen Nullen. `height: 100%` eines Grid-Elements mit Rändern ist zu klein.
- `NEXUS_RESTYLE_CHECK` meldet Elemente in einer laufenden Animation als verschieden; das kennt die Prüfung nicht.
- ebay (Fehlerseite), amazon und npmjs (Bot-Prüfung) laden weiter nicht; wird nicht umgangen.
- Der Ton von Videos wurde nicht gehört.

## Nachtrag 87 – Logos, `ch`/`ex`, weniger eigene Arbeit, Vergleich mit Brave (23.12.)

Gemessen auf dem Windows-PC des Nutzers, V8, Zweig `claude/windows-incremental-layout`. Die Leiste gestaltet der Nutzer selbst; sie wird nicht umgebaut.

### Behoben (je mit Test, Werte aus Edge)
- **MDN-Logo**: Regeln der Seite wirken jetzt auch auf Teile **in** einem `<svg>` (`fill`, `color`, `display: none`). `images.rs`: `svg_style()` schreibt sie in das Markup, aus dem das Bild entsteht.
- **Überschrift bei DuckDuckGo**: `ch` und `ex` sind Maße der Schrift statt fest 0,5 em. Stile kennen keine Schriften, deshalb merkt sich `font_units.rs`, wonach gefragt wurde; `learn_font_units()` misst und rechnet die Stile noch einmal.
- **Bing-Logo**: `content: url(…)` an `::before`/`::after`, in natürlicher Größe.

### Weniger eigene Arbeit
- Ein Layout-Faden je Hauptfaden bleibt bestehen (`layout.rs`: `Worker`), statt je Layout einen zu starten.
- Inline-SVGs werden nur neu geschrieben, wenn eine Änderung sie erreicht (`touched_svgs`) oder sich ihr geerbter Stil ändert.
- Gelesene Selektoren werden behalten (`v8host.rs`), Schriftgruppen je `font-family` nur einmal gesucht (`StyleFonts`), der Animator überspringt unveränderte Stile.
- Nicht gemacht: den Regelindex nur zu ergänzen. YouTube fügt neue Stylesheets vor dem letzten ein, nicht am Ende; der Neubau kostet je Mal 7 bis 10 ms.

### YouTube-Suche, je 12 Läufe abwechselnd, Median
| | alt `0eea33b` | `970ce52` | jetzt | jetzt gegen alt, paarweise |
|---|---|---|---|---|
| 5 Treffer sichtbar | 1991 ms | 2000 ms | 1930 ms | −5,9 % |
| Hauptfaden nach 8,3 s | 3969 ms | 4383 ms | 4320 ms | +8,0 % |
| Ganzer Prozess nach 8,3 s | 6812 ms | 7359 ms | 7406 ms | +9,7 % |

- Ein Lauf des alten Stands lud die Seite nicht (594 ms Rechenzeit) und ist mitgezählt.
- **Die Treffer kommen früher, die Rechenzeit danach ist nicht gesunken.** Gegen `970ce52` liegt sie im Rauschen. Über 18 s (5 Läufe): Hauptfaden +4,1 %, Prozess +2,4 %.
- Eigene Arbeit nach `NEXUS_PERF`, 3 Läufe, alt → jetzt: Layout 354 → 105 ms, Bilder 956 → 755 ms, Stile 810 → 631 ms.
- Der Rest steckt also in Skripten. Vermutung, nicht einzeln belegt: `webstd.js` und die Rahmen kamen erst nach `0eea33b` dazu. In den Stichproben sticht keine Stelle heraus.

### Nexus gegen Brave
Brave 159.1.101.68, beide mit leerem Profil, je 3 Läufe, Median. „Inhalt“: der Hauptinhalt steht im Dokument, plus zwei Bilder (`requestAnimationFrame`). Rechenzeit und Speicher über alle Prozesse.

| Seite | Inhalt Nexus | Inhalt Brave | Rechenzeit Nexus | Rechenzeit Brave | Speicher Nexus | Speicher Brave |
|---|---|---|---|---|---|---|
| YouTube-Suche | 2017 ms | 2449 ms | 7,6 s | 13,9 s | 401 MB | 559 MB |
| DuckDuckGo | 978 ms | 1026 ms | 2,5 s | 6,9 s | 169 MB | 251 MB |
| MDN | 260 ms | 261 ms | 1,4 s | 5,1 s | 69 MB | 177 MB |
| Reddit | 817 ms | 774 ms | 5,3 s | 10,3 s | 380 MB | 405 MB |
| GitHub | 1091 ms | 684 ms | 4,4 s | 7,3 s | 179 MB | 255 MB |
| Wikipedia (Berlin) | 1060 ms | 473 ms | 4,5 s | 8,8 s | 310 MB | 262 MB |
| heise | 1219 ms | 432 ms | 3,2 s | 5,7 s | 148 MB | 218 MB |

- Nicht ganz gleich: Brave lief schon mit leerer Seite, seine Rechenzeit enthält den eigenen Start mit vielen Prozessen, und es blockt Werbung ab Werk.
- **Warum Wikipedia, GitHub und heise langsamer sind:** Nexus zeigt das erste Bild erst nach allen Skripten der Seite. Bei heise kommen zwei volle Stilberechnungen (95 und 104 ms) davor. Brave malt schon während des Ladens. Belegt nur für heise.

### Geänderte Tests
- `nexus-css/tests/properties.rs`, `content_strings_and_attr`: `content: url(a.png)` galt als ungültig, jetzt ein Bild, wie Edge.
- `nexus-css/tests/cascade.rs` liest den neuen Typ über `part_text`; `values.rs` und `raster.rs` geben `ch`/`ex` an. Werte unverändert.

### Tests
- `cargo test --release --workspace --features nexus/v8,nexus-js/v8`: 1499 bestanden, 0 rot.
- `NEXUS_ENGINE=v8 … -p nexus-js -p nexus-engine --features nexus-js/v8`: 417 bestanden, 8 rot, dieselben wie vorher.
- 4200 Zufallsseiten ohne Unterschied. Sechs echte Seiten: 205 Layouts, 0 verschieden; 166 Stilprüfungen, 3 gemeldet, immer das pulsierende Herz bei GitHub (laufende Animation).

### Offen
- Erstes Bild schon vor den Skripten zeigen (siehe Vergleich).
- Neben Brave gesehen: Fettes fehlt auf MDN und teils auf GitHub; bei Wikipedia ist die Auswahl unter „Erscheinungsbild“ leer; DuckDuckGo kürzt lange Texte unter den Treffern nicht; heise zeigt den Hinweis auf Englisch; bei MDN fehlt der Text einer Anzeige.
- Aus Nachtrag 86 sind MDN-Logo, `ch` und Bing-Logo erledigt, die übrigen Punkte gelten weiter.

## Nachtrag 88 – YouTube-Startseite, Milchglas schneller, Neu laden, Menü und Updates (23.12.)

### YouTube-Startseite blieb leer
- YouTube holt sich `replaceState` aus einem versteckten Rahmen und ruft es auf der `history` des Hauptfensters auf. Nexus nahm das Fenster, aus dem die Funktion stammt, und warf `SecurityError`; die Seite brach ab.
- Jetzt liegen die Funktionen auf `History.prototype` und wirken auf die `history`, auf der sie aufgerufen werden (`webstd.js`). Test in `frames.rs`, Erwartung aus Edge.

### Scrollen auf YouTube
- Die Kopfleiste hat `backdrop-filter: blur(48px)`. Sie kostete 19 ms je Bild: Rundherum wurde ein gespiegelter Rand von dreimal der Unschärfe angelegt und mitgerechnet, bei 56 px Höhe rund das Sechsfache.
- `effects::blur_mirrored` spiegelt beim Lesen und braucht keinen Rand. Die Pixel sind dieselben (Test gegen den alten Weg).
- Je 2 Läufe abwechselnd, 165-Hz-Monitor: Abstand der Bilder im Median 27 → 12 bis 13 ms.
- Offen: Kopie ins Fenster 3,3 ms, kein Gleichtakt mit dem Monitor, harter Anfang des Gleitens, Skripte und Malen auf einem Faden (Aussetzer bis 0,3 s in einem von zwei Läufen).

### Leiste
- Links neben der Adresse: Neu laden und drei Punkte. F5 und Strg+R laden ebenfalls neu, eine Seite kann das mit `preventDefault` verhindern. `Session::reload` behält Platz im Verlauf, Scrollstand und `#Teil`.
- Das Menü (`menu.rs`) wird nach der Seite in den Fensterpuffer gelegt. Solange es offen ist, wird das ganze Fenster kopiert.

### Updates
- **Nur ein Versions-Tag macht einen Commit zum Update**, gewöhnliche Commits nie: `git tag v0.2.0 <commit>`, dann `git push origin v0.2.0`. `release.yml` baut, prüft und veröffentlicht erst ganz am Ende. Der Commit muss `release.yml` schon enthalten.
- Die Version kommt aus dem Tag (`NEXUS_VERSION` beim Bauen), nicht aus `Cargo.toml`. So ein Bau (`cfg(released)`) hat kein Konsolenfenster und nimmt von selbst V8 und `NEXUS_PLAYER`.
- `update.rs` fragt nur auf Klick, ohne Cookies: `update.txt` (Version, SHA-256) und `Nexus-Setup.exe` aus dem neuesten Release. Nie zurück auf eine ältere Version. Danach startet der Installer still und Nexus endet.
- Als installiert gilt Nexus, wenn `unins000.exe` daneben liegt. Sonst ist der Punkt im Menü ausgegraut.
- Die Prüfsumme schützt vor beschädigten Dateien, nicht vor einem übernommenen GitHub-Konto. Der Installer ist nicht signiert; Windows warnt beim ersten Start.
- Installer: `tools/installer` (Inno Setup, nur für den angemeldeten Nutzer, ohne Administrator). `check.ps1` installiert, aktualisiert ein laufendes Nexus und entfernt es wieder; läuft bei jedem Windows-Lauf.
- `NEXUS_UPDATE_URL` ersetzt die Adresse zum Ausprobieren.

### Geänderte Tests
- `bar.rs`: Das Adressfeld beginnt bei 144 statt 80 px, die Zahlen sind entsprechend verschoben.

### Tests
- `cargo test --release --workspace --features nexus/v8,nexus-js/v8`: 1512 bestanden, 0 rot.
- `NEXUS_ENGINE=v8 … -p nexus-js -p nexus-engine --features nexus-js/v8`: 418 bestanden, 9 rot: die 8 bekannten und `import_fetches_a_graph_without_stopping_the_page` (Grenze 50 ms). Im ersten Durchlauf war auch `an_interval_alone_still_wakes_the_window` rot. Beide hängen an der Uhr, und auf dem Rechner bauten zwei andere Projekte. Einzeln, abwechselnd mit dem Stand `3368b3d` unter Last: 44 und 102 Läufe, bei beiden Ständen 0 rot.
- 4200 Zufallsseiten und sechs echte Seiten (Layout und Stile): keine Unterschiede.
- Ein ganzes Update gegen einen Übungsserver im echten Fenster: neu laden, suchen, laden, Installer (Attrappe) gestartet, Nexus beendet. Der echte Installer läuft zuerst auf GitHub.

## Nachtrag 88 b – Video-Overlays bei YouTube, Scrollen im Takt des Monitors (23.12.)

Gemessen auf dem Windows-PC des Nutzers (i5-10400F, 165 Hz), V8, Zweig `claude/youtube-overlay-scroll-74dc6b`, leeres Profil. Welches Overlay gemeint war, stand nicht dabei; geprüft und repariert sind alle drei.

### Overlays (je mit Test, Werte aus Edge)
- **Steuerleiste**: `mousemove`, `mouseover`/`mouseout`, `mouseenter`/`mouseleave`, `pointer…`, Doppelklick kommen jetzt wie im Browser an (`webstd.js`: `__mouse`). Die Leiste erscheint und verschwindet, Wiedergabe, Lautstärke, Einstellungen und die Vorschau über der Zeitleiste gehen.
- **Vollbild**: `requestFullscreen`/`exitFullscreen` samt `:fullscreen` und Ereignissen. Knopf, `f`, Doppelklick und Escape geprüft.
- **Vorschau über einem Vorschaubild** war schwarz: Der Player war 0 px breit. Aus fester Höhe und `aspect-ratio` folgt jetzt die Breite (`block.rs`: `width_from_ratio`), auch bei Höhe aus `top` + `bottom`.
- **Miniplayer** flackerte und ließ sich nicht schließen. Eine fertige `animation` begann bei jedem Neuberechnen der Stile von vorn (`anim.rs`: `spent`), und `animationstart`/`-iteration`/`-end`/`-cancel` gab es nicht (`AnimationEvent`).
- **Schalter für Autoplay** war oben abgeschnitten: `top` in % gegen eine Höhe, die nicht im Stil steht (`Geometry.definite`).

### Geht weiter nicht
- **Sprung weit hinter das schon Geladene**: Das Video bleibt stehen. Der Server antwortet dann mit `StreamProtectionStatus` 3 und schickt keine Daten. Das ist der Stream-Schutz von YouTube und wird nicht umgangen. Springen im geladenen Teil geht.

### Scrollen
Takt vorher: 12 bis 13 ms, also jedes zweite Bild des Monitors. Was es war:
- `DwmFlush` verpasst das nächste Bild, wenn man es weniger als etwa 1 ms vorher aufruft (gemessen: 5 ms Arbeit → 6,3 ms, 5,5 ms Arbeit → 12,1 ms). `nexus-sys/src/beat.rs` zählt die Bilder in einem eigenen Faden, der nach 100 ms ohne Nachfrage schläft.
- Overlays (Kopfzeile, Seitenleiste) werden nur dort kopiert und gemalt, wo sie sind, und von den Fäden geteilt (`frame.rs`).
- Die Zeilen des Fensters werden verschoben, während gemalt wird, statt alle neu zu kopieren (`Frame::render_scrolling`).
- Gruppen, die nur für `backdrop-filter` da sind oder deren `clip-path` nichts abschneidet, brauchen kein eigenes Bild (`raster.rs`: `needs_no_layer`).
- Weichzeichnen ab Sigma 24 rechnet auf einem kleineren Bild (höchstens 3 von 255 Abweichung, 2,4 → 0,8 ms). Alles andere ist pixelgleich, jeweils mit Test.
- Der Lauf beginnt weich und behält beim nächsten Raddreh sein Tempo (`scroll.rs`).

Drei Läufe abwechselnd, YouTube-Suche, großes Fenster:

| | vorher `e93a2ba` | jetzt |
|---|---|---|
| Abstand zweier Bilder, Median je Lauf | 12 / 13 / 13 ms | 6 / 6 / 6 ms |
| 90 % der Abstände unter | 14 / 23 / 19 ms | 9 / 8 / 8 ms |
| Arbeit je Bild, Median | 11,8 / 13,1 / 12,8 ms | 6,0 / 5,7 / 5,8 ms |
| Abstände über 30 ms | 0 / 30 / 12 | 1 / 0 / 2 |
| 5 Treffer stehen, 9 Läufe, Median | 1674 ms | 1595 ms |

- Der längste Aussetzer im neuen Stand war 129 ms (ein Lauf), die Ursache ist nicht untersucht.
- Nicht gemessen: andere Seiten und das direkte Gefühl gegen Brave.
- Tests: ganzer Arbeitsbereich 1541 bestanden; der eine rote (`-0` als Zeit von `animationstart`) ist behoben und danach grün. Mit `NEXUS_ENGINE=v8` die 8 bekannten alten Fehler, sonst grün.

### Ereignisse der Übergänge (Nachrüstung, Werte aus Edge)
- `transitionrun`, `-start`, `-end`, `-cancel` mit `propertyName` und `elapsedTime` (`anim.rs`), auch in Rahmen.
- Ein Übergang bricht ab, wenn sein Element nicht mehr angezeigt wird oder `transition-property` ihn nicht mehr nennt. Was gerade erst erscheint, hat keinen Übergang.
- Zurück auf halbem Weg dauert nur so lange wie der Hinweg bis dahin. Von `auto` zu einer Länge gibt es keinen Übergang.
- Geänderter Test: `transition.rs`, `a_new_change_starts_from_where_the_value_is` erwartete für den Rückweg die volle Sekunde. Edge braucht 500 ms (0,75 nach 250 ms); das Ende wird jetzt mit geprüft.
- Tempo gegen den Stand davor: 5 Treffer nach 1484 statt 1451 ms (9 Paare, im Rauschen). Scrollen je 4 Läufe abwechselnd, Median je Lauf: davor 6 / 6 / 7 / 8 ms, jetzt 7 / 7 / 8 / 6 ms. Auf dem PC lief dabei anderes mit (Bilder entpacken schwankte um das Doppelte in beiden Ständen); Layouts beim Scrollen gleich viele (57).
- Tests: alles grün, mit `NEXUS_ENGINE=v8` die 8 bekannten alten Fehler. Nach der letzten Korrektur in `anim.rs` liefen nur `nexus-engine` und was davon abhängt noch einmal, nicht Layout, Malen und CSS (dort unverändert).
### Offen
- Es fehlen noch `wheel` und `contextmenu` für Seiten, F11, `KeyboardEvent.view`.
- `max-height`, `left`, `visibility`, `box-shadow`, Rahmen, Abstände usw. springen weiter sofort auf den neuen Wert (`anim.rs`: `WAITED`); nur ihr Übergang wird gemeldet.
- Skripte und Malen teilen sich weiter einen Faden: Lädt YouTube nach, kann ein Bild ausfallen.

## Nachtrag 89 – Lazuli: Leiste, Tabs, Farben und Startseite nach dem Entwurf des Nutzers (23.12.)

Der Browser heißt **Lazuli**, die Engine bleibt **Nexus**. Vorlage ist die egui-App des Nutzers (`lazuli-browser.zip`). Ihr Aussehen ist direkt in das Fenster von Nexus gebaut, ohne egui: dieselben Maße, Farben und Schatten, gemalt vom Maler für Webseiten. Die Leiste wird künftig nach diesem Entwurf weitergebaut, nicht neu gestaltet.

**Standard ist weiter das alte Design.** Das neue ist eine Beta: drei Punkte → „Neues Design ausprobieren (Beta)“, zurück mit „Zurück zum alten Design“. Es wechselt sofort, die Wahl steht in `design.txt` im Datenordner (fehlt sie: altes Design).

### Wo was steht
- `apps/nexus/src/design.rs`: die Weiche zwischen beiden (Höhe, Treffer, Menü, Startseite). `classic/bar.rs` und `classic/menu.rs` sind die alten Dateien, bis auf den gemeinsamen Typ `BarPart` unverändert. Neue Teile der Leiste gehören in `bar.rs`, `menu.rs`, `look.rs`.
- Startseite, neuer Tab und Suche sind in beiden Designs `https://start.duckduckgo.com/` (Wunsch des Nutzers, `nav.rs`: `SEARCH`). Die eingebaute Seite gibt es weiter unter `lazuli://start`.
- Nur im neuen Design: Mond/Sonne, Kurzinfos, Laden abbrechen, wachsende Ladelinie. In beiden: Name Lazuli, Strg+Umschalt+T.
- `apps/nexus/src/look.rs`: Farben hell/dunkel, Formen (Schatten als CSS), Icons, Schrift Archivo (OFL, `assets/fonts/OFL.txt`), Text mit „…“.
- `bar.rs`: Tabs oben, darunter runde Knöpfe und Adressfeld (seit der Überarbeitung unten 80 px, altes Design 70). Knöpfe federn. Beim Laden hüpft die Kugel im Tab, und unten an der Leiste wächst eine Linie. Wie weit es ist, weiß niemand, sie nähert sich nur an.
- `menu.rs`: Menü als Karte und Kurzinfos nach 0,45 s; beide schweben durchscheinend über der Seite (`nexus_paint::paint_over`).
- `crates/nexus-engine/src/start.html`: Startseite `lazuli://start` als normales HTML, ohne Netz. Das Feld bleibt dort leer, Webseiten können nicht dorthin verlinken, und sie ist kein Ziel für „Zurück“.
- Mond/Sonne und Strg+Umschalt+D (gemerkt in `look.txt` im Datenordner; gleich wie das System heißt: folgt wieder dem System), Strg+Umschalt+T öffnet den zuletzt geschlossenen Tab.
- `NEXUS_DRIVE`: `window <datei.png>` speichert das ganze Fenster mit Leiste. Punkte in der Leiste haben ein negatives `y` (0 ist der obere Rand der Seite).

### Dabei in der Engine behoben (je mit Test, Aussehen gegen Edge)
- `border-radius: a / b` und zwei Werte je Ecke: Der senkrechte Radius wurde verworfen.
- Verlauf mit allen Stopps an einer Stelle (`linear-gradient(#fff 1px, transparent 1px)`, Gitterlinien): Es war nur die letzte Farbe zu sehen.
- Geänderter Test: `border_radius_shorthand_takes_one_value_per_corner` prüft jetzt beide Radien; der Fall mit `/` steht in `corners_can_be_elliptical`.

### Tempo (neues Design)
- Die Leiste wird für die Kugel allein gemalt (`redraw_bar`), nur in den Zeilen der Tabs: 0,5 ms je Bild. Die Seite und ihre Skripte warten nicht darauf.
- Kugel der Startseite: 4,5 ms je Bild. Als normales Element waren es rund 70 ms, weil der Maler immer ganze Zeilen neu malt. `position: fixed` macht sie zum Overlay.
- YouTube-Suche, 5 Treffer stehen, abwechselnd gegen den Stand davor (`fdd6025`), 8 Paare: 1379 gegen 1474 ms, also Rauschen. Eine Runde davor (15 Paare) lag 1492 gegen 1443; danach fiel ein unnötiges Neuzeichnen nach dem Laden weg.
- Scrollen: 6 ms Bildabstand wie vorher.
- Altes Design (Standard) gegen `fdd6025`, 6 Paare: Mitte 1705 gegen 1695 ms. Ein Lauf neu und zwei alt hatten nach 3,6 s noch keine 5 Treffer; warum, ist nicht untersucht.

### Tests
- `cargo test --release --workspace --features nexus/v8,nexus-js/v8`: 1578 bestanden, 0 rot.
- `NEXUS_ENGINE=v8 … -p nexus-js -p nexus-engine --features nexus-js/v8`: 439 bestanden, 8 rot: 7 in `modules.rs`, `a_click_handler_changes_the_style_after_restyle`.

### Offen
- Phase 2: Fokus-Taste, Tab-Übersicht mit Vorschaubildern, Verlauf beim Gedrückthalten von „Zurück“. Phase 3: Tracker-Sperre; bis dahin fehlt das Schild mit Absicht.
- Die eigene Suchmaschine soll wählbar werden. Gesucht wird bis dahin mit DuckDuckGo.
- `update.rs` und der Installer sagen noch „Nexus“ (gehört der anderen Sitzung).
- CSS `stroke`, `stroke-width` usw. wirken bei eingebetteten SVGs nicht, nur als Attribut.
- Ändert sich etwas Schmales, malt der Maler die ganzen Zeilen neu. Nur die Spalten zu malen, würde alle Seiten mit kleinen Animationen beschleunigen.
- Der erste Aufbau der Startseite dauert im großen Fenster rund 130 ms, der Schriftzug kommt beim allerersten Mal ein Bild später.

### Überarbeitung nach Wunsch des Nutzers (nur neues Design)
- Tabs und Leiste haben dieselbe Farbe. Das Adressfeld steht in der Fenstermitte und ist höchstens 640 px breit; in schmalen Fenstern nimmt es den Platz, der da ist.
- Leiste 80 statt 108 px hoch, und die Titelleiste von Windows fällt weg: Maximiert bleiben der Seite 952 statt 901 px.
- `crates/nexus-sys/src/caption.rs`: Das Fenster behält Rand, Schatten, runde Ecken und Andocken von Windows, nur die Titelzeile geht (`WM_NCCALCSIZE`). Freie Stellen der Leiste meldet es als Titelleiste (`WM_NCHITTEST`), Verschieben, Doppelklick und Rechtsklick macht also Windows. Neue Teile der Leiste müssen in `bar::parts` stehen, sonst verschieben sie das Fenster; ein Test vergleicht das mit `bar::hit`.
- Minimieren, Maximieren und Schließen malt die Leiste, sie wirken beim Loslassen. Außerhalb von Windows bleibt die Titelleiste des Systems.
- Geprüft im echten Fenster: Zonen über `WM_NCHITTEST` (maximiert und klein), Verkleinern, Schließen, Vollbild hin und zurück, Wechsel zum alten Design und zurück, hell und dunkel. Nicht mit der Maus geprüft: Ziehen, Doppelklick, Andocken.
- Offen: Windows 11 zeigt die Anordnungen beim Zeigen auf „Maximieren“ nicht (Win+Z geht). Dafür müsste der Knopf `HTMAXBUTTON` melden.
- Tests: ganzer Arbeitsbereich 1582 bestanden, 0 rot; mit `NEXUS_ENGINE=v8` 439 bestanden und die 8 bekannten alten Fehler.

### Eigenes Repo für Lazuli
- Der Browser (`apps/nexus`) liegt mit seinem Verlauf auch in https://github.com/Lutziano888/Lazuli und holt die Engine von hier (`main`, per git). Neuere Engine dort: `cargo update -p nexus-engine`.
- `apps/nexus` bleibt vorerst auch hier, weil Tests, Probeseiten und Installer es brauchen. Änderungen am Browser müssen bis dahin in beide Repos.
- Offen: Lazuli heißt als Programm noch `nexus.exe`, sucht Updates bei Nexus-rs und hat noch keine Läufe auf GitHub.

## Nachtrag 90 – Erstes Bild vor den wartenden Skripten (23.12.)

### Ursache
- Bis zum ersten Bild liefen alle Skripte der Seite, auch `defer`, Module und `async`. Edge malt vorher: im Versuch 27 ms bis zum ersten Bild, die wartenden Skripte liefen ab 303 ms.
- Dazu doppelte Arbeit: Stile bis zu dreimal vor dem ersten Skript, danach nach jedem Skript ganz neu mit Layout.

### Jetzt
- `Page::start_scripts` führt nur aus, was dem Parser im Weg steht. Das Fenster malt, dann folgt `Page::finish_scripts` (am Ende von `redraw`, spätestens nach 100 ms aus `new_events`). `Page::scripts_left` sagt, ob noch etwas wartet. `run_scripts_live` macht wie bisher alles auf einmal.
- Beim Laden wird die Seite nur noch gestylt und gelegt, wenn ein Skript misst oder sie gezeigt wird. Rahmen (iframes) machen es wie vorher.
- `Page::load` behält seine Regeln, der erste Restyle ist also ein Teil-Restyle. Nach dem Messen von `ch`/`ex` werden nur die Elemente neu berechnet, die sie benutzen.
- Übergänge: Was Skripte ändern, bevor jemand hingesehen hat, startet keinen (`unseen`). Hingesehen heißt: Bild gezeigt, oder ein Skript fragt nach Stil oder Ort.
- Sprungmarke und gemerkte Stelle gelten nach den wartenden Skripten noch einmal, wenn seitdem niemand gescrollt hat. `<meta refresh>` zählt erst nach ihnen.
- `location` hat das `#teil` jetzt schon beim ersten Skript, auch nach „Zurück“ (`Page::fragment`). Vorher kam es erst nach allen Skripten, mit einem `hashchange`, das Edge beim Laden nicht feuert.
- Eine Leinwand misst Text immer mit den Schriften ihrer Seite, auch wenn inzwischen ein Rahmen gelegt wurde.

- Die ersten Stile und das erste Layout zählen nicht mehr gegen die Zeit, die ein Skript zum Ändern und Messen hat (40 ms und 1 s). Sonst bekam ein Skript auf großen Seiten nach der ersten Frage nur noch alte Werte.
- Ohne Fenster (nexus-shot) zählen die 8 s für Timer ab dem Ende des Ladens, wie es der Kommentar immer sagte.

### Gemessen
Vom Eintreffen des Dokuments bis zum ersten Bild, warmer Cache, alt und neu abwechselnd, 5 Runden, Mitte; zeitweise baute eine andere Sitzung:

| Seite | alt | neu |
|---|---|---|
| Wikipedia (Berlin) | 1786 ms | 1088 ms |
| GitHub (Repo) | 1700 ms | 492 ms |
| heise | 1294 ms | 744 ms |
| MDN | 760 ms | 316 ms |
| YouTube (Start) | 674 ms | 543 ms |

- YouTube-Suche, bis 5 Treffer stehen, 9 Paare ohne fremde Last: 2342 alt, 2351 ms neu, also gleich. Die Server antworteten langsamer als am Nachmittag, die Zahlen sind nicht mit denen aus Nachtrag 89 vergleichbar.
- `NEXUS_PERF=1` zeigt jetzt auch die Schritte des Ladens („load: …“, „scripts: …“).

### Tests
- Neu: `crates/nexus-engine/tests/scripts.rs` (10 Fälle zu Reihenfolge, Übergängen, Schriften, `location`), `learning_ch_gives_the_styles_of_a_whole_computation`, `crates/nexus-js/tests/first_look.rs`.
- Kompletter Lauf auf dem Endstand: Arbeitsbereich 1594 bestanden, 0 rot; mit `NEXUS_ENGINE=v8` 451 bestanden und die 8 bekannten alten Fehler.

### Offen
- Das Holen von `defer`-, `async`- und Modul-Dateien hält das Laden weiter auf; das zählt vor allem beim ersten Besuch.
- `<noscript>` bekommt bei uns `hidden`, in Edge nicht (alte Abweichung).

## Nachtrag 91 – Schnellere Stile, Werbung weglassen, Lesezeichen, Einstellungen (23.12.)

### `claude/faster-styles` ist zusammengeführt
- Konflikte wie angekündigt: `cascade.rs` (`self.fonts.used(el, …)`; wer `ch`/`ex` benutzt, teilt keinen Stil), `uses_counters` ist auch aus `learn_font_units` weg.
- Voller Durchlauf alt → neu (in Klammern ohne den Filter `own_hashes`): GitHub 110 → 47 (49) ms, Wikipedia 30 → 13 (14), MDN 34 → 7,4 (8,2), News 33 → 7,4 (9,1). Der Filter bringt 5 bis 19 % und bleibt.
- `NEXUS_RESTYLE_CHECK=1` im Fenster auf YouTube, heise, MDN und Wikipedia: kein Unterschied. `restyle_fuzz` mit 1000 Startwerten grün.

### Werbung
- Regeln stehen nur in Listen, im Code gibt es keine Sonderfälle für Seiten. Neu: `crates/nexus-block` um die Crate `adblock` (von Brave, MPL-2.0). Listen: EasyList, EasyList Germany, drei von uBlock Origin. Der Browser holt sie selbst nach `<Daten>/lists` und erneuert sie nach 4 Tagen. **Lizenz:** Weil sie nicht mitgeliefert werden, verteilt das Projekt sie nicht. Beim allerersten Start ist die erste Seite also noch ungefiltert.
- `nexus_net::Gate` (`gate.rs`): Vor jeder Anfrage einer Seite wird gefragt, auch bei jeder Weiterleitung: Skripte, Bilder, Stylesheets, Rahmen, Medien, `fetch`, Vorausleser. Nur Clients aus `Client::for_page` fragen; die Seite selbst, Updates und die Listen nie. Rahmen fragen mit ihrer eigenen Adresse, dafür bekommt der Hook von `set_http_fetch` jetzt die Adresse des Dokuments.
- `nexus-engine/src/left_out.rs`: Ausblenden über ein eigenes Stylesheet; nach Klassen und ids wird erst gefragt, wenn sie vorkommen. Ein gesperrter Rahmen nimmt keinen Platz ein.
- `scriptlets.js`: selbst geschrieben, läuft vor den Skripten der Seite: `set`, `json-prune` (auch für `fetch` und XHR), `aopr`, `aopw`, `acs`, `rmnt`, `nostif`, `nosiif`. **Absichtlich nicht dabei:** `trusted-…` und `rpnt`; damit kommen Listen an Prüfungen von YouTube vorbei. Ebenfalls nicht dabei: `aeld`, `nowoif`, `no-fetch-if` und andere, dazu Regeln wie `:has-text()`.
- spiegel.de schob nach dem Sperren eigene Werbung nach (Skript in der Seite, Bilder von der eigenen Adresse). Die Listen halten es mit `nostif` auf.
- Gemessen: Regeln lesen 15 ms einmal je Start, eine Adresse prüfen 9 µs, Stylesheet und Skript einer Seite unter 0,6 ms. The Verge: 82 → 53 Anfragen, 6 → 3 Rahmen. Auf CNN, Guardian, wetter.com gleich viele Anfragen, weil sie vor der Cookie-Zustimmung kaum Werbung laden; dort verschwinden die leeren Werbeflächen. Die Rechenzeit sank dort nicht. Bei The Verge stieg sie von 22 auf 26 s, weil statt der Werbefläche das bewegte Titelbild zu sehen ist (mehr gemalte Bilder, Stile nicht teurer).
- YouTube-Video spielte mit Sperre ab, ohne Meldung von YouTube. Ob vor Videos sonst Werbung käme, ließ sich hier nicht zeigen: Die Fassung ohne Sperre bekam von Google nur die Seite „ungewöhnlicher Datenverkehr“.

### Lesezeichen und Einstellungen
- `lazuli://bookmarks` und `lazuli://settings` (`apps/nexus/src/pages.rs`, `pages.css`): gewöhnliches HTML ohne Skripte, darum in beiden Designs gleich. Ein Klick dort steht in der Adresse des Links (`Act::of`). Er gilt nur, wenn die gezeigte Seite selbst eine `lazuli:`-Seite ist; Links und Formulare aus dem Web kommen nicht hin.
- Menü: Seite merken oder entfernen (auch Strg+D), Werbung auf dieser Seite zeigen oder weglassen, Lesezeichen, Einstellungen. Was eine Zeile tut, sagt jetzt `Item`, nicht mehr ihre Nummer.
- `bookmarks.rs`: Liste in `<Daten>/bookmarks.json`. Vor jeder Änderung neu gelesen (zwei Fenster), in eine neue Datei geschrieben und umbenannt; eine unlesbare Datei bleibt als `bookmarks.broken` liegen. Anpinnen, Umbenennen, Entfernen mit Rückgängig.
- Übernehmen auf Klick: Brave, Chrome, Edge, Vivaldi, Opera, Chromium (alle Profile) und HTML-Datei. Vorher wird nur geschaut, ob die Datei `Bookmarks` da ist. Nur `http(s)`, Vorhandenes bleibt.
- Einstellungen: Aussehen (System, hell, dunkel; `look.txt`), Suchmaschine (`Search` in `nav.rs`, `search.txt`; gilt auch für neue Tabs), Werbung (`ads.txt`). Die Wahl hell/dunkel und Strg+Umschalt+D gelten jetzt auch im alten Design.

### Tests
- Neu: `nexus-engine/tests/left_out.rs`, Tests in `nexus-block`, `bookmarks.rs`, `pages.rs`, zwei in `nav.rs`.
- Kompletter Lauf: Arbeitsbereich 1628 bestanden, rot nur `existing_relative_path_on_the_command_line_opens_the_file` (bekannt, nur unter Linux). Mit `NEXUS_ENGINE=v8` 463 bestanden, die 8 bekannten alten Fehler und einmal `the_latest_requests_come_first_and_a_server_is_not_flooded`: Der Test wackelt, einzeln wiederholt fällt er im Stand davor genauso oft aus (je 1 von 80).
- YouTube-Suche, bis 5 Treffer stehen, 3 Paare: alt 2348, 2153, 3060 ms, neu 2263, 2254, 2756 ms, also gleich.
- `cargo check --target x86_64-pc-windows-gnu -p nexus -p nexus-shot` (ohne V8) läuft durch.

### Offen
- Nur unter Windows prüfbar: Dialog für die HTML-Datei (`nexus-sys/src/pick.rs`), Übernehmen aus echten Profilen, Hell/Dunkel mit der Titelleiste.
- Nach Lazuli übertragen (Todo A3).

## Nachtrag 92 – Lesezeichenleiste wie in Brave (24.12.)

Vorgabe des Nutzers: „Die gemerkten Sachen sollen so wie in Brave angezeigt werden.“

### Jetzt
- `apps/nexus/src/shelf.rs`: Leiste unter der bisherigen Bar, in beiden Designs, 32 px hoch. Seiten mit Symbol und Titel, Ordner als Aufklappmenü (auch verschachtelt, lange scrollen), „»“ für das, was nicht passt, rechts „Alle Lesezeichen“. Sie erscheint, sobald es ein Lesezeichen gibt; aus- und einblenden in den Einstellungen oder mit Strg+Umschalt+B (`shelf.txt`).
- Klick öffnet hier, Mittelklick oder Strg+Klick in einem Tab dahinter; der lädt erst, wenn man hinsieht (`Session::waiting`). Rechtsklick: neuer Tab, anpinnen, umbenennen, entfernen. Angepinnt heißt: steht vorn in der Leiste.
- Stern am Ende des Adressfelds (`Design::star`): leer oder gefüllt. Ein Klick merkt die Seite und zeigt ein Menü dazu. Beim Tippen im Feld und auf eigenen Seiten ist er weg.
- `sites.rs`: Symbole der Seiten. Geholt werden sie nur beim Besuch einer Seite, die ein Lesezeichen hat, höchstens einmal je Woche, und liegen in `<Daten>/sites`; nach dem Übernehmen steht dort bis zum ersten Besuch eine Weltkugel. Symbole vergessener Seiten verschwinden beim nächsten Start. `nexus-image` liest dafür jetzt auch `.ico`.
- Was im anderen Browser auf der Leiste lag, liegt auch hier direkt darauf (früher ein Ordner „Lesezeichenleiste“). Ältere `bookmarks.json` werden beim Lesen einmal umgestellt (`version` 2).
- Die Höhe der Bar ist nicht mehr fest: `App::bar_css`. `bar_px`, `page_device` und `new_viewport` bekommen die Höhe statt des Designs.

### Geprüft
- Kompletter Lauf: 1647 bestanden, rot nur der bekannte Linux-Test; mit `NEXUS_ENGINE=v8` 465 und die 8 bekannten. `cargo check` für Windows (ohne V8) läuft durch.
- Im echten Fenster (Xvfb) in beiden Designs, hell und dunkel. Die ganze Bar kostet 0,1 bis 0,2 ms je Bild.
- Nicht geprüft: Mittelklick, Strg+Klick und Strg+Umschalt+B mit echter Tastatur und Maus (`NEXUS_DRIVE` kann nur Links- und Rechtsklick, neu: `right <x> <y>`), Windows.

### Offen, in Brave anders
- Lesezeichen verschieben (Ziehen, anderer Ordner), „Nur im neuen Tab zeigen“, Symbole gleich beim Übernehmen (Brave hält sie in einer SQLite-Datei).

## Nachtrag 93 – Unter Windows geprüft, Videos flüssiger (24.12.)

Alles hier lief am PC des Nutzers mit V8, im echten Fenster, mit Wegwerf-Profil und erfundenen Lesezeichen.

### Behoben
- **Dateiauswahl** (`pick.rs`): Der Dialog hatte keinen Besitzer, ein zweiter Klick öffnete einen zweiten Dialog in der Ecke des Bildschirms. Er gehört jetzt dem Fenster.
- **Meldung nach dem Übernehmen** stand oben auf der Seite, der Klick aber weiter unten: Sie bleibt jetzt oben im Blick (`position: sticky`).
- **Mehrere Lesezeichen dahinter geöffnet** (Mittelklick, Strg+Klick) standen in umgekehrter Reihenfolge. Sie kommen ans Ende, wie in Chromium.
- **„»“** saß hinter dem letzten Lesezeichen statt rechts wie in Brave.
- **`pause()`** tat nichts bei einem Video, das die Seite selbst startet (`autoplay`): Das Skript kannte die Quelle noch nicht (`__msrc`).
- **Nach dem Minimieren** blieb die Seite neben einem laufenden Video schwarz: Windows wirft das Bild weg, gezeichnet wurden nur die Zeilen des Videos. `Resized` setzt darum `copied` zurück. Dafür gibt es keinen Test (braucht ein echtes Fenster), geprüft mit Aufnahmen vorher und nachher.

### `claude/smooth-video` ist zusammengeführt
- Unter Windows zeigt ein eigener Thread die Bilder des Videos (`cinema.rs`, `painter.rs`, `nexus-paint/src/video.rs`), sonst bleibt der alte Weg. Neu beim Zusammenführen: Das Video bleibt auch unter den Menüs der Lesezeichen und unter kurzen Meldungen (`covered` in `redraw_frame`).
- Gemessen, 7 s je Lauf, ein Lauf je Zeile, eigene Testvideos mit 60 Bildern je Sekunde; „Last“ heißt, ein Skript blockiert alle 300 ms für 120 ms:

| Video | Bilder/s alt → neu | größte Abstände (p99) | ausgelassen |
|---|---|---|---|
| 720p | 59 → 60 | 24 → 18 ms | 3 → 0 |
| 720p, Last | 37 → 60 | 139 → 18 ms | 174 → 0 |
| 1080p | 46 → 60 | 47 → 19 ms | 55 → 0 |
| 1080p, Last | 29 → 60 | 143 → 19 ms | 209 → 0 |

- YouTube beim Laden (Video mit 30 Bildern, 3 Paare): 10 → 30 Bilder/s, ausgelassen 39–53 → 5–8. Danach kommt der Cookie-Dialog, länger ließ sich nicht messen.
- Erstes Bild von YouTube, 9 Paare: ab der Antwort des Servers 1,01 s alt, 0,93 s neu, also nicht langsamer.
- Der befürchtete Rückschritt ist nicht da: Der Fenster-Thread malt bei 1080p60 in 7 s nur noch 28 statt 330 Bilder, jedes in 8 statt 19 ms.
- Im Fenster geprüft: Pause, Spulen, neue Quelle, Ende, Scrollen, halb Durchsichtiges und runde Ecken über dem Video, Drei-Punkte- und Ordner-Menü, Vollbild, Größe ändern, Minimieren, Tabwechsel. **Nicht geprüft:** ob Ton und Bild für das Ohr zusammenpassen.

### Unter Windows geprüft und in Ordnung
- Lesezeichen aus Brave (nachgebautes Profil) und HTML-Datei, Leiste mit Ordnern, „»“, „Alle Lesezeichen“, Rechtsklick, Mittelklick, Strg+Klick, Strg+Umschalt+B; beide Designs, hell und dunkel, Titelleiste, maximiert, offenes Menü.
- spiegel.de, heise.de und theverge.com ohne sichtbare Werbung (alle noch mit Cookie-Dialog), YouTube ohne Meldung wegen der Sperre.

### Tests
- Neu: Tests zu Reihenfolge der Tabs, „»“, Meldung, `pause()`; dazu die des Video-Zweigs (`nexus-paint/tests/video.rs`, `nexus-media/tests/play.rs`, `nexus-engine/tests/media.rs`).
- Endstand unter Windows: Arbeitsbereich 1664 bestanden, 0 rot, 4 ausgelassen; mit `NEXUS_ENGINE=v8` 467 bestanden und genau die 8 bekannten.
- **Wackelt:** `import_fetches_a_graph_without_stopping_the_page` (erlaubt sind 50 ms). In drei kompletten V8-Läufen rot (85, 97, 510 ms), im vierten und einzeln über 25-mal grün. Rot war er auch schon vor dem Zusammenführen des Video-Zweigs. Ursache nicht gefunden.

### Offen
- **Andere Bildschirm-Skalierungen** (125 %, 150 %): beide Monitore des Nutzers stehen auf 100 %, umstellen nur mit seiner Zustimmung.
- Übernehmen aus den echten Profilen des Nutzers: Den Klick macht der Nutzer selbst.
- Rechtsklick auf einen Ordner der Leiste macht nichts (Brave hat dort ein Menü). Bei heise bleibt eine leere Werbefläche.
- Beim Tabwechsel wird die Seite neu geladen (alt, so gebaut): Ein Video beginnt von vorn.

## Nachtrag 94 – Flüssiger scrollen (24.12.)

Wunsch des Nutzers: YouTube soll beim Scrollen so flüssig sein wie in Brave; Unsichtbares soll vorab geladen und gemalt werden.

### So geht es jetzt
- **Eigener Thread beim Scrollen** (`apps/nexus/src/ride.rs`): Solange die Seite gleitet, bewegt und malt sie der Thread „scroll“ mit einer Kopie der Liste. Skripte und Layout laufen derweil im Fenster-Thread weiter und reichen neue Listen nach. Zurück geht es (`land_ride`) bei Menü, Meldung, sichtbarem Video, neuer Größe, Tasten, Tabwechsel und wenn ein Skript scrollt.
- **Mausrad während eines Skripts** (`nexus-js/src/pause.rs`, `nexus-sys/src/wheel.rs`): V8 unterbricht das laufende Skript kurz, damit der Fenster-Thread die wartenden Radschritte abholt. Mit `NEXUS_DRIVE` ist das aus, dort zählen echte Eingaben nicht.
- **Vorausmalen** (`nexus-paint/src/frame.rs`): Der Bildspeicher ist ein Ring mit einer Fensterhöhe Platz. In der freien Zeit je Bild malt der Thread die nächsten Zeilen in Scrollrichtung.
- **Nur Neues malen** (`nexus-paint/src/changes.rs`): Fügt ein Skript etwas ein oder nimmt es weg, wird nicht mehr alles neu gemalt.
- **Bilder früher** (`images.rs`): ab 1250 px vor dem Sichtbaren, nach oben und unten; Sichtbares wird zuerst entpackt.

### Gemessen
Radschritte alle 50 ms, 6 s je Lauf. Alt ist `417722d`.

| | Bilder/s alt → neu | p95 alt → neu | Abstände über 20 ms alt → neu |
|---|---|---|---|
| Testseite, Skript blockiert immer wieder | 125 → 158 | 21 → 9 ms | 44 → 6 |
| YouTube-Suche (Cookie-Dialog offen, 2 alte und 4 neue Läufe) | 71–76 → 72–75 | 27–28 → 15–16 ms | 48–64 → 3–11 |

- **Gegen Brave**, am Bildschirm gezählt (geht nur mit etwa 82 Blicken je Sekunde, mehr Bilder sieht diese Messung nicht; ein Lauf je Wert), Testseite ruhig und mit Last: alt 69 und 68, neu 81 und 82, Brave 82 und 82. Längster Abstand: alt 54 und 98 ms, neu 24 und 25 ms, Brave 19 und 16 ms. YouTube wurde nicht gegen Brave gemessen.
- Nicht schlechter geworden: Video 1080p mit 60 Bildern/s (alt und neu 60, nichts ausgelassen); erstes Bild der YouTube-Suche ab der Antwort des Servers im Median 1,67 s alt, 1,74 s neu (je 6 Läufe von 1,5 bis 3,6 s, also kein Unterschied zu sehen); Speicher dort 406 und 416 MB.

### Geprüft
- Arbeitsbereich 1680 bestanden, 0 rot, 4 ausgelassen; mit `NEXUS_ENGINE=v8` 469 bestanden und genau die 8 bekannten. `restyle_fuzz` mit 600 Seeds grün.
- Im Fenster, alt und neu verglichen, Seite pixelgleich: ausgerollt, zurück, kleineres Fenster, minimiert, Rechtsklick beim Gleiten, Tabwechsel, Ende- und Pos1-Taste, dazu Ausrollen im neuen Design (Beta). Video läuft beim Scrollen und nach dem Zurückscrollen weiter. **Nicht geprüft:** ein echtes Mausrad von Hand (die Radschritte kamen als Nachrichten ans Fenster).

### Offen
- **Hänger am Ende der Liste:** In der YouTube-Suche steht das Scrollen ein- bis dreimal in 6 s für 0,1 bis 0,45 s, wenn man schnell bis ans Ende des Geladenen scrollt. Vier dieser Hänger genau angesehen: Die Seite stand jedes Mal am Ende, und YouTubes Skript baute 200 bis 440 ms lang die nächsten Einträge. Kürzer wird das nur mit schnelleren Skripten und DOM-Zugriffen.
- `document.documentElement.scrollHeight` ist nie größer als der eigene Kasten von `html` oder das Fenster (`webstd.js`, `scrollHeight`). Auf YouTube kommt 939 heraus statt der Höhe des Dokuments. Noch nicht mit Chrome verglichen, nicht geändert.
- Radschritte während langer Arbeit in Rust (Layout, Stile) kommen erst danach an: V8 kann nur Skripte unterbrechen.
- Elemente mit `backdrop-filter` mitten in der Seite werden beim Scrollen streifenweise leicht anders gemalt. War schon vorher so. Solche Seiten werden nicht vorausgemalt.
- Fest stehende Ebenen (Kopfleiste, Dialog) werden je Bild neu gemalt. Der Cookie-Dialog von YouTube kostet so etwa 15 ms je Bild.
- Die Fahrt gibt es nur unter Windows mit bekanntem Bildtakt; sonst gleitet die Seite wie früher.

## Nachtrag 95 – Speedometer 3.1: Schritt 1 und 2 (24.12.)

Wunsch des Nutzers: schneller als Brave werden, gemessen mit Speedometer 3.1 (Brave beim Nutzer 17,1). Drei Schritte: 1. Zugriffe der Skripte auf die Seite, 2. Malen, 3. Stile und Layout. **Schritt 1 und 2 sind fertig, Schritt 3 ist noch nicht freigegeben.**

### Gemessen
i5-10400F, 1920×1080, 165 Hz, je ein kompletter Lauf. „Testbau“ ist der schnelle Bau ohne LTO.

| Stand | Testbau | voll optimiert |
|---|---|---|
| `60bbad1` (Nachtrag 94) | 4,02 | 5,13 |
| Schritt 1 (`0e5a441`) | 6,13 ± 0,33 | – |
| Malen im Mal-Thread (`a125949`) | 7,71 ± 0,34 | – |
| Canvas im eigenen Thread (`1938024`) | 8,50 ± 0,43 | – |
| Endstand (`04af7d1`) | – | **9,63 ± 0,47** |
| Brave, gleicher Rechner | | 18,5 ± 1,9 |

### So geht es jetzt
- **Skripte und DOM:** Skripte an einem Rahmen bleiben in dessen Realm, einfaches Einfügen ist ein einziger Aufruf, reiner Text geht ohne Parser. Orte von Elementen gehen nur noch an die Skripte, wenn sich etwas bewegt hat (`same_places` in `vmhost.rs`).
- **Seite malen** (`apps/nexus/src/ride.rs`): Der Thread „scroll“ malt auch, was Skripte an einer stehenden Seite ändern. Er gibt sie nach 300 ms Ruhe zurück (`LINGER`).
- **Canvas** (`nexus-engine/src/easel.rs`): Ein Thread „canvas“ zeichnet in der Reihenfolge der Befehle. Texte richtet vorher der Fenster-Thread aus (`Letters` in `nexus-paint/src/canvas.rs`), denn nur er hat die Schriften der Seite. Wer Bildpunkte liest, wartet (`Sheet::seen`); liegt der Thread mehr als 250 ms zurück, wartet auch das Skript. Eine neue Größe (`c.width = …`) nimmt ein frisches Blatt, statt zu warten. `nexus-shot` und Tests warten immer (`canvas_frames(…, true)`).
- **Wecken** (`next_due` und `about_to_wait` in `main.rs`): Was erst beim Zeichnen oder nach einem Klick fällig wird, weckt das Fenster jetzt rechtzeitig. Vorher liefen CSS-Animationen nach dem Umbau nur mit 11 Bildern/s.

### Geprüft
- Arbeitsbereich 1697 bestanden, 0 rot, 4 ausgelassen. Mit `NEXUS_ENGINE=v8` 480 bestanden, 9 rot: die 8 bekannten und `import_fetches_a_graph_without_stopping_the_page` (Zeitgrenze 50 ms, unter Last 79 ms; einzeln danach 20 von 20 grün). `restyle_fuzz` mit 600 Seeds grün.
- Im Fenster, alt und neu verglichen, Seite pixelgleich: nach vielen Skriptänderungen mit Rahmen und Canvas, beim Scrollen, Hover, mit neuer Größe und minimiert mittendrin.
- CSS-Animation: rund 155 Bilder/s bei 28 % eines Kerns (vorher 98 %). Im Leerlauf 0 %.
- Video 1080p 60 Bilder/s, nichts ausgelassen, auch wenn Skripte blockieren. YouTube-Suche: erstes volles Bild im Median etwa 1,7 s wie vorher, Scrollen gleich, Speicher 439 statt 426 MB (je 4 Läufe).

### Offen
- **Schritt 3, Stile und Layout.** Größte Rückstände gegen Brave (ms, voll optimiert): ES6-Webpack 195/49, TipTap 282/86, Nuxt 344/117, jQuery 429/172, Svelte 40/16, Lit 62/26, Perf-Dashboard 187/80.
- Ändern und gleich messen kostet noch 0,2 ms je Mal (Brave 0,004), Anhängen und messen 1 ms (Brave 0,09): Der Boxenbaum wird dabei zu oft neu gebaut.
- Skriptänderungen der Hauptseite erscheinen höchstens alle 120 ms (oder drei Bildkosten, `after_script`). Mit dem Mal-Thread ginge das öfter.
- `:popover-open` kennt die Engine nicht. `performance.now()` liefert nur ganze Millisekunden.

## Nachtrag 96 – Speedometer 3.1: Schritt 3, Stile und Layout (25.12.)

Der Nutzer hat Schritt 3 freigegeben. Er ist eingebaut und getestet. **Brave ist weiter vorn.**

### Gemessen
i5-10400F, voll optimiert, je ein kompletter Lauf, beide im selben Fenster (1904×1000, zweiter Bildschirm):

| Stand | Ergebnis |
|---|---|
| Schritt 2 (`04af7d1`, dazu nur `NEXUS_WINDOW_AT`) | 9,54 ± 0,23 |
| Schritt 3 (`658f7f0`) | **12,6 ± 0,43** |
| Brave (früher gemessen, Hauptbildschirm) | 18,5 ± 1,9, beim Nutzer 17,1 |

Am meisten gewonnen (ms): TipTap 274 → 110, Nuxt 340 → 157, Next 323 → 154, ES6-Webpack 186 → 89, jQuery 423 → 247. Messen nur ohne Spiel im Hintergrund: Mit einem lief derselbe Bau auf 5,8 statt 9,5.

### So geht es jetzt
- **Stile** (`cascade.rs`): Nur Geändertes wird neu berechnet, und `StyleMemory` merkt sich Ergebnisse bis zur nächsten Berechnung.
- **Boxen** (`nexus-layout/src/renew.rs`): Was sich nicht geändert hat, kommt aus dem Baum davor. `Stale` sammelt, was sich änderte. **Wer Boxen an Ort und Stelle ändert, muss `Stale::patched` rufen**, sonst wird Altes übernommen.
- **`innerHTML`** (`nexus-dom/src/quick.rs`): Einfaches HTML geht ohne den großen Parser. Lange Texte formen mehrere Threads.
- **Abfragen:** `Document::may_have` überspringt Elemente anhand einer Kennung ihrer Klassen und Attribute.
- **Canvas** (`easel.rs`, `Wipes`): Was ungesehen wieder gelöscht wird, wird nicht gemalt.
- `NEXUS_WINDOW_AT=x,y,w,h` öffnet ein gesteuertes Fenster auf einem anderen Bildschirm, ohne Fokus.

### Fehler gefunden und behoben
Ein Kasten, der nur umgefärbt wurde und beim nächsten Layout wieder die alte Farbe bekam, behielt die falsche. Gefunden von `restyle_fuzz`, jetzt mit eigenem Test.

### Geprüft
- Arbeitsbereich 1715 bestanden, 0 rot, 4 ausgelassen. Mit `NEXUS_ENGINE=v8` und 600 Seeds 483 bestanden, 9 rot: die 8 bekannten und `an_interval_alone_still_wakes_the_window` (unter Last, einzeln danach 30 von 30 grün).
- YouTube, Wikipedia, GitHub und eine Speedometer-Aufgabe mit `NEXUS_LAYOUT_CHECK` und `NEXUS_RESTYLE_CHECK`: keine Abweichung.
- Fenster alt gegen neu: Seite in 7 Lagen pixelgleich. CSS-Animation wie vorher (159 Bilder/s).
- Video 1080p: 60 Bilder/s, nichts ausgelassen, auch wenn Skripte blockieren.
- YouTube-Suche: erstes Bild im Median 1,58 statt 1,67 s, Speicher 443 statt 454 MB (je 4 Läufe), Scrollen gleich (rund 68 Bilder/s auf dem zweiten Bildschirm).

### Offen
- **Die CPU-Last (Leerlauf, Animation) ist für diesen Stand nicht nachgemessen** (der PC musste aus).
- Größte Rückstände gegen Brave (ms): jQuery 247/172, Perf-Dashboard 148/80, ES5 101/55, ES6-Webpack 89/49, Lit 57/26, Svelte 38/16, Preact 39/18.
- Nächste Posten: Malliste nur teilweise bauen (sie entsteht jedes Mal ganz), Lit übernimmt teils keine Boxen (Ursache offen), `dispatch`/`fire` und der `innerHTML`-Setter in den eigenen Skripten.

## Nachtrag 97 – Installer lokal gebaut, Hover nachgemessen (25.12.)

- Installer lokal: `NEXUS_VERSION=0.1.0 cargo build --release --locked -p nexus --features v8`, dann `tools/installer/build.ps1` (findet Inno Setup jetzt auch in `%LOCALAPPDATA%\Programs`). Ablage: `D:\ZMC\Nexus-Installer\Nexus-Setup.exe`. **Ohne `NEXUS_VERSION` gebaut startet die exe ohne V8 und ohne Player** (`cfg(released)`).
- Getestet in Wegwerf-Ordnern: installieren, Start (DuckDuckGo), Video ohne Umgebungsvariablen, deinstallieren; das Profil bleibt. Auf GitHub gibt es keine Veröffentlichung, der Updater ersetzt also nichts.
- Hover auf der Watch-Seite mit laufendem Video und durchgehender Mausbewegung: Videobild 60/s, Lücken höchstens ~22 ms. Geschwister hinter dem Element werden nur noch bei `+`/`~`-Regeln geprüft; **keine messbare Wirkung**.
- Offen: Im Wegwerf-Profil (nicht angemeldet) bricht das YouTube-Video nach ~30 s mit „Ein Fehler ist aufgetreten“ ab, mit und ohne diese Änderung.

## Nachtrag 98 - Die App heisst Lazuli (27.12.)

- Setup, Programm (`lazuli.exe`), Startmenue, Texte und Symbol (`apps/nexus/assets/lazuli.ico` aus `icon_128.rgba`, keine schaerfere Vorlage vorhanden) heissen Lazuli; `build.rs` schreibt Symbol und Versionsangaben selbst. Cargo baut weiter `nexus.exe`, das Profil bleibt `%APPDATA%\Nexus`.
- Neue AppId; `tools/installer/lazuli.iss` entfernt eine installierte 'Nexus'-Version vorher. Getestet: ueber Nexus, neu, entfernen; Profil bleibt. Ablage: `D:\ZMC\Lazuli-Installer\Lazuli-Setup.exe`.
- Nicht gelaufen: `cargo test -p nexus`, `check.ps1`.

## Nachtrag 99 – Speedometer 3.1: weniger Umwege (31.12./1.1.)

Ziel des Nutzers: etwa 20, so schnell wie Brave oder schneller. **Noch nicht erreicht.**

### Gemessen
Nur in der Cloud (Linux, 4 Kerne), je 15 Durchgänge, abwechselnd, mit `NEXUS_RIDE=1`. Die Maschine schwankt stark, deshalb zählen nur die Verhältnisse. Auf dem PC des Nutzers ist dieser Stand nicht gemessen.

| Stand | Ergebnis |
|---|---|
| `main` (`5540314`), ohne LTO | 11,3 |
| dieser Stand, ohne LTO | **12,7** (+12 %) |
| dieser Stand, LTO „fat“ (so baut Lazuli; noch ohne den Punkt „Leiste“) | **13,6** |
| Chromium auf derselben Maschine | 19,6 |

### So geht es jetzt
- **Ereignisse** (`vmdom.js`, `way` in `v8host.rs`): Nur die Stellen auf dem Weg, an denen jemand zuhört, werden besucht. Kommt unterwegs ein Zuhörer dazu, geht es den ganzen Weg.
- **`DOMTokenList`, `style`, Attribute** (`webstd.js`): Kurze Wege, wenn niemand zuschaut (`watches`). `DOMTokenList` nach Standard.
- **`innerHTML`**: Der Setter fragt die Engine nur einmal; sie sagt, ob Skripte oder eigene Elemente dabei waren.
- **Layout** (`carry.rs`, `traits`): Was ein Kasten ist, wird einmal je Durchgang festgestellt. Wer dort neue Eigenschaften braucht, trägt sie in `traits_of` ein.
- **Bilder**: Adressen werden je Stil nur einmal nachgesehen.
- **Leiste** (`bar_copied` in `main.rs`): Während ein anderer Thread malt, wird sie nur kopiert, wenn sie sich geändert hat.
- `NEXUS_RIDE=1` (nur außerhalb von Windows, nur zum Messen): Der Thread, der malt, läuft auch hier, **zeigt aber nichts**.

### Geprüft
- Ohne V8 1405 bestanden, mit `NEXUS_ENGINE=v8` nur die 8 bekannten rot. `the_latest_requests_come_first_and_a_server_is_not_flooded` fällt manchmal, `existing_relative_path_on_the_command_line_opens_the_file` immer unter Linux (beides hier nicht geändert).
- `restyle_fuzz`, `carry` und `quick` mit 1500 Seeds grün. Fünf Speedometer-Aufgaben mit `NEXUS_LAYOUT_CHECK` und `NEXUS_RESTYLE_CHECK`: keine Abweichung.

### Ausprobiert, bringt nichts
- V8-Schalter; Bau mit Messdaten (PGO): 1 bis 2 %, im Rauschen. V8 Pointer Compression: 2 bis 4 % unter Linux, für Windows gibt es keine fertige Bibliothek.
- LTO „fat“ bringt etwa 7 bis 20 %. Lazuli baut schon so, die Läufe auf GitHub hier nicht.

### Offen
- Größte Rückstände gegen Chromium: jQuery, Perf-Dashboard, ES5, ES6-Webpack (je das 1,5- bis 1,7-Fache), Angular, Backbone, Nuxt (um 1,4). Es gibt keinen einzelnen großen Posten mehr: rund 27 % ein Bild (Stile, Boxen, Layout und Malliste je 4 bis 6 %), 20 % eigene DOM-Funktionen.
- Nächste große Schritte: Boxenbaum an Ort und Stelle ändern statt neu bauen, Malliste nur für das Sichtbare, erzwungenes Layout (Nuxt) nicht über die ganze Seite.

## Nachtrag 100 – Seitenaufbau: Unverändertes am Stück übernehmen (1.1.)

- **Layout** (`pool.rs`, `renew.rs`, `carry.rs`, `build.rs`): Kästen und Zeilen liegen in `Pool<T>`. Was gleich blieb, zieht in Blöcken um statt einzeln.
- **Stile** (`cascade.rs`): `NodeBits` statt Nachschlagen; ganze Teilbäume sind als `whole` markiert.
- **Messwerte für Skripte** (`Rects` in `vmhost.rs`): Die Liste wird erst nach 6 Fragen sortiert.
- **Einfaches HTML** (`quick.rs`): ein Durchgang. Was er dem ganzen Parser überlässt, hinterlässt nichts im Dokument.
- **Gemessen** (Cloud, Verhältnisse): gegen Nachtrag 99 etwa +2 bis 3 % über alle Aufgaben, etwa +5 % bei langen Listen. Gegen Chromium im Mittel noch das 1,4-Fache: Lit 2,4, Preact 2,0, Svelte 1,9, ES6, jQuery, ES5 und Backbone etwa 1,7.
- **Geprüft:** ohne V8 1409 bestanden; mit V8 nur die bekannten Fehler (und `the_latest_requests…`, das manchmal fällt).

## Nachtrag 101 – Shadow-Bäume bauen nicht mehr die ganze Seite neu (1.1.)

**Auf dem PC des Nutzers gemessen** (i5-10400F, je 3 Läufe, Stand Nachtrag 100 in Lazuli): Lazuli **14,08**, Brave **19,51**, Bau vom 25.12. 12,61. Faktor zu Brave: Lit 2,0, Perf-Dashboard 1,95, Svelte 1,66, ES5 1,64, Preact 1,57, ES6 1,52.

- **Ursache bei Lit und Perf-Dashboard** (die offene Frage aus Nachtrag 96): Jeder neue Shadow-Baum und jeder neue Slot erklärte alle Kästen der Seite für veraltet. `Stale::note` (`renew.rs`) kennt jetzt das Dokument und merkt sich nur den betroffenen Host. Alles neu nur noch, wenn ein Slot aus der Seite verschwindet.
- Dabei behoben: Wer nur etwas direkt aus einem Shadow-Baum nahm, ließ den Kasten des Hosts stehen (der Weg nach oben endete an der Wurzel des Baums).
- **Stile** (`gone_nodes`): Ein Host ohne Kinder zeigt nichts in seinen Slots, also bleibt der kurze Weg.
- **Ereignisse** (`way` in `v8host.rs`): Der Weg durch Shadow-Bäume ist ein Aufruf statt vieler. Mit `relatedTarget` weiter `__shadowPath`. Reihenfolge und Ziele mit Chromium verglichen: gleich.
- **Canvas** (`canvas.js`): Befehle werden ohne Zwischenliste eingetragen.
- **Gemessen** (Cloud, abwechselnd, gegen Nachtrag 100): Lit etwa 3 bis 10 % schneller, Perf-Dashboard etwa 5 %. Über alle 20 Aufgaben unter 1 %, also im Rauschen. Auf dem PC noch nicht gemessen.
- **Geprüft:** neue Zufallstests für Shadow-Bäume in `carry` (2500 Seeds) und `nexus-css/tests/shadow.rs`; `NEXUS_LAYOUT_CHECK` und `NEXUS_RESTYLE_CHECK` bei Lit, Perf-Dashboard, WebComponents: keine Abweichung.
- **Offen:** Das Profil beider Aufgaben ist danach flach. Beim Perf-Dashboard ist der größte Teil Skript der Seite, bei Lit rund 38 % das Bild (Stile 10, Layout 13, Malliste 8).

## Nachtrag 102 – Das erste Bild wartet nicht mehr auf `defer`, `async` und Module (1.1.)

- **Vorher:** `Page::load` wartete auf jede Skriptdatei. Eine langsame `async`-Datei hielt das erste Bild so lange auf, wie sie brauchte.
- **Jetzt:** `load_target_early` gibt die Seite zurück, sobald HTML, Stylesheets und blockierende Skripte da sind. Den Rest holen bis zu 8 Threads (`late.rs`: `Plan`, `Feed`). Kommt etwas an, weckt der `Feed` das Fenster (`UserEvent::ScriptsCame`), und `finish_scripts` führt aus, was da ist. `scripts_left()` bleibt wahr, bis `load` gefeuert hat.
- **Reihenfolge** nach Standard, in Chromium nachgemessen (`tests/late.rs`): `defer` und Module warten aufeinander, `async` (auch an Modulen) läuft, sobald es da ist, `DOMContentLoaded` wartet nur auf die erste Gruppe, `load` auf alles. Ist alles schon da, bleibt es wie bisher: `async` vor `DOMContentLoaded`.
- **Seite weg** (Tab zu, neue Adresse): Die Threads halten nur `Weak<Feed>` und holen nichts Neues mehr.
- Ein fehlendes statisches `import` wird nicht noch einmal im Oberflächenthread geholt.
- **Vorausleser:** `type=module` wird gleich geholt. Wartendes hat eigene 8 Plätze und nimmt Stylesheets keine mehr weg.
- `load_target` (nexus-shot, Rahmen auf ihrem eigenen Thread) wartet weiter auf alles.
- **Gemessen** (Cloud, lokaler Server): eine `async`-Datei mit 3 s: erstes Bild nach 0,05 statt 4,04 s. 40 `defer`-Dateien mit 0 bis 780 ms und 3000 Absätze: erstes Bild 0,10 statt 3,0 s, fertig nach 2,4 statt 3,1 s. Dieselbe Seite ohne Verzögerung: fertig nach 0,24 statt 0,39 s. Im Fenster geprüft: Anker, den erst ein spätes Skript anlegt; eigenes Scrollen dazwischen bleibt; Weiterleitung, während Dateien fehlen.
- **Nicht geprüft:** echte Seiten und YouTube (aus der Cloud nicht erreichbar), Windows von Hand.

## Nachtrag 103 – YouTube: Menü, Videotitel und Cookie-Fenster fehlten (1.1.)

- **Ursache** (auf dem PC des Nutzers belegt): `yt-attributed-string` legt auf seinem Prototyp eigene Zugriffe für `className`, `style` und `hidden` an, die `undefined` liefern. `DOMTokenList` las `el.className` und warf, `updateText_` brach ab, der Text blieb `display: none`.
- **Jetzt** nehmen `classList`, `getComputedStyle` und `commitStyles` die Zugriffe des Browsers selbst (`classOf`, `styleOf`, `inlineStyle`), nicht was die Seite darüber legt. Test `what_an_element_of_the_page_defines_does_not_reach_the_browser`, Werte aus Chromium.
- **Zweite Ursache** (nur 3 statt 20 Treffer in der Suche, erster Absatz im Cookie-Fenster leer): YouTube ersetzt `window.HTMLElement` durch eine Hülle mit demselben `prototype`. Unser `Symbol.hasInstance` sah dann nur die Prototypkette an, und weil alle Knoten einen Prototyp teilen, galten auch Fragmente, Textknoten und das Dokument als `HTMLElement`. Jetzt fragt eine Funktion mit demselben `prototype` wie das Original. Test `a_stand_in_for_an_interface_knows_the_same_nodes`.
- **Merken:** Was die Skripte des Browsers von einem Element lesen, darf nicht über Eigenschaften gehen, die eine Seite überschreiben kann.

## Nachtrag 104 – Das erste Bild wartet nicht auf Schriftdateien (1.1.)

- **Vorher** holte `Page::load` bis zu 32 `@font-face`-Dateien, gebraucht oder nicht, und die Seite wartete auf alle. Regeln aus später geladenen Stylesheets luden nie, ebenso alles ab Platz 33.
- **Jetzt** (nur `load_target_early`, also im Fenster mit V8; `nexus-shot` und Rahmen wie bisher) holt `web_fonts.rs` (`Desk`) eine Datei erst, wenn Text sie braucht. `Desk::needed` schätzt das gleich nach den Stilen, das Layout fragt den Rest nach: `Fonts::promise_face` meldet eine Schrift an, die erste Schriftwahl für ein Zeichen merkt den Bedarf (`take_asked`). Die Seite wartet höchstens 50 ms (`FONTS_WAIT`).
- **`font-display`:** `auto`/`block` halten den Text bis zu 3 s unsichtbar (die Schrift ohne Bild ist ein „ghost“ in `Fonts`), `swap` zeigt sofort eine andere, `optional` und `fallback` verwerfen, was zu spät kommt. Auf einem Canvas ist Text nie unsichtbar (`Fonts::reveal`).
- **Ankunft:** `UserEvent::ScriptsCame` → `Page::take_fonts`: Schrift anmelden, `ch`/`ex` neu messen (`FontUnits::measure_again`), neu anordnen. `document.fonts.ready`, `status`, `load`, `check` und `loadingdone` folgen dem.
- **Vergleich mit Chromium** (die Seiten aus `tests/late_fonts.rs`): dieselben Dateien angefragt, dieselben Wechsel der Breite, dieselbe Reihenfolge `load`, `loadingdone`, `ready`. Anders: `document.fonts.status` ist in einem Skript schon `loading`, bevor das erste Layout war.
- **Gemessen** (Cloud, lokaler Server, 12 Schriften mit je 800 ms, 2 gebraucht): erstes Bild nach 0,06 statt 1,72 s, 2 statt 12 Dateien. Speedometer unverändert (je 3 Läufe: 12,1 und 12,1).
- **`font-stretch`:** Text hat immer normale Breite. Von einer Familie zählen nur die Regeln, die dazu am besten passen (erst schmalere, dann breitere, vor der Stärke). Ohne das gewann bei YouTube Marquee die breiteste von acht Dateien.
- **Auf dem PC des Nutzers** (Windows, vor `font-stretch`): YouTube, Suche, Wikipedia, GitHub, heise ohne Absturz und ohne fehlenden Text. Erstes Bild gegen Nachtrag 102 auf Wikipedia, GitHub, heise je 5 Läufe: kein Unterschied über dem Rauschen; Wikipedia und GitHub laden keine Webschrift.
- **Offen:** Das neue Anordnen auf der YouTube-Startseite, wenn Schriften kommen, dauert einmal 119 ms am Stück. Die Eigenschaft `font-stretch` am Element fehlt. `document.fonts` zählt die Schriften der Seite nicht auf.
- **Nicht geprüft:** Symbolschriften und ein langsames Netz auf echten Seiten.

## Nachtrag 105 – YouTube: Werbung beim Wechsel zum nächsten Video (2.1.)

- **Ursache** (auf dem PC des Nutzers gemessen, 0.2.1, Wegwerf-Profil): Das erste Video holt seine Daten über `/youtubei/v1/player`, dort greifen die Listen. Klickt man ein weiteres an, kommt alles über `/youtubei/v1/get_watch`. Dafür haben die Listen auf `www.youtube.com` nur Regelarten, die Lazuli nicht hat (`$replace`, `trusted-rpfr`). Die Werbedaten kamen ungefiltert an, der Spot lief. Der Stand vor 0.2.1 (78ce55b) filtert im Test genauso, das Update war es nicht.
- **Jetzt:** `crates/nexus-block/src/own.txt`, eigene Regeln, die mit dem Browser kommen: `json-prune-fetch-response` für `get_watch`. Wie bei `player` werden nur Werbedaten aus der Antwort genommen, an Anfragen ändert sich nichts. `trusted-…` und `rpnt` bleiben weiter weg.
- `rules.dat` heißt jetzt `rules-<Prüfsumme von own.txt>.dat`. Sonst hätte ein Update mit neuen eigenen Regeln bis zu 4 Tage nicht gewirkt.
- `tools/yt_probe.py` zeigt, auf welchem Weg YouTube seine Werbedaten holt (stumm, Wegwerf-Profil).
