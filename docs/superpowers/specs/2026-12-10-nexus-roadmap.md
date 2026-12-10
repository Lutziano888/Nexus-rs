# Nexus: Fahrplan nach M10 (volle Websites, Tempo, RAM)

Stand: M1–M10 fertig, `mask-image`, SVG-Dateien, Klick-Standardaktionen (Checkbox, Label, details), `width:max-content`.
Aufwand: S = eine Sitzung, M = 2–3, L = mehr. Reihenfolge = Nutzen pro Limit.

## 1. Was auf echten Seiten noch fehlt

### Darstellung (größter sichtbarer Gewinn)
| Lücke | Wirkung | Aufwand |
|---|---|---|
| Inline-`<svg>` (Logos, Icons): `outer_html` serialisieren, per resvg rastern, als ersetzte Box | Logos auf Wikipedia, MDN, tagesschau und fast überall | S–M |
| Formularfelder malen: `input` (text, checkbox, radio, submit), `button`, `select`, `textarea`, Fokusring | Suchfelder, Einstellungen, Anmeldung | M |
| Verläufe (`linear-gradient`, `radial-gradient`) – heute `None` | Buttons, Banner, Hintergründe | M |
| `box-shadow`, `text-shadow` – fehlen ganz | Karten, Menüs, Tiefe | S–M |
| `@font-face` (WOFF/WOFF2) – nur Systemschriften | Marken-Schriften, Icon-Schriften (viele Icons sind Schriften) | M–L |
| `transform` (nur `translate`): `scale`, `rotate`, `matrix` | Zentrierung, Animationen | M |
| `transition`/`@keyframes`/`animation` | Menüs gleiten, Lader drehen | L |
| `clip-path`, `filter`, `backdrop-filter`, `mix-blend-mode` | Rundungen, Weichzeichner | M |
| `mask`-Kurzschreibweise, `mask-mode`, `mask-composite` | Restliche Icons | S |
| `overflow:scroll/auto` mit echtem Scrollen und Scrollleisten | Seitenleisten, Kästen | M–L |
| `position:sticky` nur gegen das Fenster | Sticky in scrollenden Kästen | M |
| `<picture>`/`srcset` Feinheiten, `<video>`, `<audio>`, `<canvas>`, `<iframe>` | Medien, Einbettungen | L |
| Mehrspaltiger Text (`columns`), `subgrid`, Container Queries, `:has()` Feinheiten | moderne CSS-Seiten | M |
| Farbemojis, Schriftfallback je Zeichen, Vertikaltext, `text-overflow` Feinheiten | Texttreue | M |
| `prefers-color-scheme`, `prefers-reduced-motion` (`matchMedia` echt) | Dunkelmodus | S |

### JavaScript und DOM
| Lücke | Wirkung | Aufwand |
|---|---|---|
| `URL`, `URLSearchParams`, `TextEncoder/Decoder`, `FormData`, `Blob`, `AbortController` echt | Viele Skripte brechen sonst früh ab | M |
| Skripte, die erst zur Laufzeit eingefügt werden (`createElement('script')`), `type=module`, `async/defer` | Nachladen von Code, moderne Seiten | M |
| `history.pushState/replaceState`, `popstate`, `location.assign` | Einseiten-Apps, Navigation | M |
| Fokus, `focus`/`blur`/`input`/`keyup`/`keypress`, Tippen in Felder, Auswahl, Zwischenablage | Formulare, Suche | M–L |
| Formular absenden (GET/POST), `submit`-Ereignis, `required`-Prüfung | Suchen, Anmelden | M |
| `MutationObserver`/`ResizeObserver`/`IntersectionObserver` echt statt Stubs | Lazy-Loading, Frameworks | M |
| `customElements`, Shadow DOM, `<template>`/`slot` | Web Components (YouTube, GitHub, MDN) | L |
| `localStorage` dauerhaft, Cookies (`document.cookie`, Sitzung auf Platte), `sessionStorage` je Tab | Anmeldung, Einstellungen | M |
| `fetch`: Preflight, `credentials`, Streams, `Blob`/`arrayBuffer`, `abort`; WebSocket, Server-Sent Events | APIs, Live-Daten | M–L |
| Größen beim ersten Skriptlauf (Layout vor Skripten), `getComputedStyle` beim ersten Aufruf | Skripte, die messen | S–M |
| Canvas 2D, Web Audio, WebGL, Service Worker, IndexedDB | Spiele, Karten, Offline | L je |

### Browser-Funktionen
Tabs und Verlaufsliste, Suche auf der Seite, Textauswahl/Kopieren, Kontextmenü, Zoom, Lesezeichen, Downloads,
Zertifikatsfehler-Seite, Cookies/Cache auf Platte, HTTP/2 (ureq spricht nur HTTP/1.1), Einstellungen,
Entwicklerwerkzeuge (Konsole, DOM), Drucken, Barrierefreiheit, Eingabemethoden (IME), Dateidialog.

## 2. Schneller und sparsamer im RAM

Ausgangslage (Windows, Fenster): RAM 60–130 MB, erstes Bild 300–1100 ms, Wikipedia ca. 440 ms. Cloud (Linux):
hackernews 13, mdn 105, news 105, wikipedia 144 ms (`first_paint_ms`).

Zuerst messen (S): `--bench` pro Phase (Parsen, Stile, Layout, Malen, Bilder, JS) und RAM je Phase in `corpus/BASELINE.md`;
Heap-Profil (`heaptrack` oder `dhat`) auf Wikipedia und tagesschau. Danach nach Messung entscheiden, nicht raten.

### Zeit
1. **Stile (Wikipedia 45–70 ms):** Regelindex nach id/Klasse/Tag (Hash-Buckets), Bloomfilter für Vorfahren-Selektoren,
   Stile gemeinsamer Geschwister zwischenspeichern, Teilbäume parallel berechnen (rayon).
2. **Inkrementell statt alles neu:** Nach JS nur geänderte Teilbäume neu stylen und layouten (Dirty-Bits); heute
   `restyle` + `layout` + `paint` für die ganze Seite bei jeder Änderung. Größter Gewinn für Menüs und Skriptseiten.
3. **Layout:** Textform- und Zeilenumbruch-Cache pro Textlauf und Schrift; Breitenmessung (`content_sizes`) merken.
4. **Malen:** Schadensrechtecke statt ganzer Frame; Kacheln; Bildlauf verschiebt schon Zeilen. Später GPU-Raster (wgpu),
   falls die CPU bei großen Fenstern/4K limitiert.
5. **Netz:** HTTP/2 mit Multiplexing, Verbindungen vorwärmen (DNS/TLS früh), Vorab-Scanner holt CSS/Bilder während des
   Parsens, HTTP-Cache auf Platte (ETag/Max-Age), mehr als 6 parallele Abrufe pro Host nur mit HTTP/2.
6. **Skripte:** Tracker- und Werbehosts nicht laden (Sperrliste: spart Netz, Zeit, RAM), `defer`/`async` einhalten,
   Prelude (`events.rs`, `prelude_dom.js`, `net.js`) nur einmal parsen und als vorkompilierten Code halten.
7. **Streaming-Parser:** Layout der ersten Bildschirmseite, bevor das Dokument fertig ist (schnelleres „erstes Bild“).

### RAM
1. **Bilder:** beim Dekodieren gleich auf Anzeigegröße verkleinern (JPEG-Skalierung beim Dekodieren), Bitmaps außerhalb
   des Sichtbereichs verwerfen (LRU-Budget gibt es), WebP/AVIF in kleiner Größe, Vorschaubilder statt Originale.
2. **Stile:** gemeinsame `Arc`-Stile (läuft), seltene Eigenschaften in einer Nebentabelle statt in jedem Stil.
3. **DOM/Layout:** Knoten kompakt halten (Arena läuft), Textknoten teilen, Box-Baum für `display:none` gar nicht bauen.
4. **JS:** Boa-Realm nur bei Seiten mit Skript (läuft), Heap-Grenze und GC-Takt setzen, Wrapper-Tabelle
   (`wrappers`) schwach halten, Realm beim Wegnavigieren sofort freigeben.
5. **Schriften:** Glyph-Cache begrenzen und nach Größe räumen, Systemschriften erst bei Bedarf laden (`fontdb` mmap).
6. **Prozessmodell:** Seiten in eigenen Prozessen (Sicherheit, vollständige Speicherfreigabe beim Schließen,
   Absturz-Isolation). Erst nötig mit Tabs; vorher eigene Sparsamkeit zuerst.
7. **Build:** `panic=abort`, PGO/BOLT für Release, `opt-level=s` für Randmodule, Binärgröße beobachten (resvg wirkt sich aus).

Ziele (Vorschlag): Wikipedia erstes Bild < 250 ms Windows, RAM < 90 MB; Klick bis neues Bild < 30 ms; Hacker News < 15 ms.

## 3. Vorschlag Reihenfolge

1. **M11 – Sichtbares:** Inline-SVG, Formularfelder malen, `box-shadow`/`text-shadow`, Verläufe, `mask`-Kurzschreibweise.
2. **M12 – Messen und Tempo 1:** Benchmark je Phase und RAM, Regelindex, inkrementelles Restyle/Layout nach JS, Sperrliste.
3. **M13 – Schriften und Transform:** `@font-face` (WOFF2), `transform` komplett, `transition` einfach.
4. **M14 – Eingabe:** Fokus, Tippen, Auswahl, Formular absenden, `URL`/`URLSearchParams`/`FormData`, `history`-API.
5. **M15 – Skriptreife:** Laufzeit-Skripte, Module, echte Observer, Cookies/Storage auf Platte, Preflight.
6. **M16 – Browser:** Tabs, Suche auf der Seite, Auswahl/Kopieren, Zoom, HTTP/2 und Cache.
7. **M17+ – Schwergewichte:** Shadow DOM/Custom Elements, Canvas, Video/Audio, `<iframe>`, Animationen, GPU.

Pro Meilenstein: Test zuerst, kleine Commits, Abnahme unter Windows durch den Nutzer, Eintrag in `corpus/BASELINE.md`.
