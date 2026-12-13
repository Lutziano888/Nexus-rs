# Korpus-Baseline

Messung: Release-Build, M1, nur Dekodieren + Parsen (kein CSS, kein Layout) · 2026-12-04 ·
`nexus-shot corpus/<name>/index.html`, Median aus 3 Läufen · RAM = Working Set des Prozesses nach dem Parsen.

| Seite | Bytes | Knoten | parse_ms | ram_mb | Encoding |
|---|---:|---:|---:|---:|---|
| wikipedia | 458 498 | 10 481 | 10.0 | 8.0 | UTF-8 |
| hackernews | 32 583 | 1 213 | 1.3 | 4.7 | UTF-8 |
| mdn | 396 343 | 10 055 | 8.6 | 7.4 | UTF-8 |
| blog | 99 574 | 4 447 | 3.3 | 5.5 | UTF-8 |
| news | 1 522 942 | 7 725 | 38.1 | 11.8 | UTF-8 |

## M2 – Parsen + CSS + Kaskade

Messung: Release-Build, M2 · 2026-12-04 · Korpus neu geladen mit `fetch.ps1` (HTML + verlinktes CSS,
`@import` eine Ebene) · `nexus-shot corpus/<name>/index.html`, Median aus 3 Läufen ·
Gerät 1280×800 · RAM = Working Set nach Parsen, CSS und Kaskade.
`sheets` zählt das UA-Sheet mit, `rules` alle Stilregeln, `styles` = verschiedene geteilte
(vererbte/nicht vererbte) Stil-Structs.

| Seite | Bytes | Knoten | parse_ms | css_ms | style_ms | sheets | rules | styles | ram_mb | Encoding |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| wikipedia | 458 498 | 10 481 | 10.2 | 7.0 | 74.5 | 6 | 1 478 | 85/129 | 11.2 | UTF-8 |
| hackernews | 32 501 | 1 213 | 1.3 | 0.6 | 2.0 | 2 | 170 | 16/21 | 5.6 | UTF-8 |
| mdn | 396 343 | 10 055 | 8.2 | 5.2 | 103.7 | 20 | 561 | 37/91 | 20.2 | UTF-8 |
| blog | 99 574 | 4 453 | 3.5 | 5.6 | 6.5 | 7 | 2 388 | 21/36 | 8.3 | UTF-8 |
| news | 1 464 972 | 7 406 | 31.8 | 17.2 | 69.9 | 3 | 3 994 | 55/174 | 18.3 | UTF-8 |

Beobachtungen:
- Alle Seiten unter 21 MB RAM (Budget 80 MB).
- `style_ms` ist auf wikipedia/mdn/news der größte Posten (70–105 ms); Budget folgt mit M4.
- MDN: die 26 `<style>`-Tags liegen in Declarative-Shadow-DOM-`<template>`s und wirken korrekt
  nicht auf das Light-DOM; Shadow DOM selbst wird noch nicht unterstützt.

## M2 nach den Review-Fixes

Messung: Release-Build · 2026-12-05 · gleicher Korpus wie oben · Median aus 3 Läufen.

| Seite | Knoten | parse_ms | css_ms | style_ms | sheets | rules | styles | ram_mb |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| wikipedia | 10 481 | 12.6 | 8.3 | 70.3 | 6 | 1 478 | 85/127 | 11.2 |
| hackernews | 1 213 | 1.4 | 0.7 | 2.1 | 2 | 170 | 16/21 | 5.6 |
| mdn | 10 055 | 9.5 | 7.6 | 45.2 | 20 | 561 | 37/91 | 9.1 |
| blog | 4 453 | 4.3 | 8.3 | 8.7 | 7 | 2 388 | 21/36 | 8.4 |
| news | 7 406 | 38.2 | 17.1 | 68.2 | 3 | 3 994 | 55/146 | 18.2 |

Beobachtungen:
- MDN: RAM 20,2 → 9,1 MB, `style_ms` 103,7 → 45,2 ms. Custom-Property-Maps werden geteilt
  (15 Maps mit zusammen 212 gespeicherten Einträgen statt einer Kopie je deklarierendem Element),
  `var()`-Ergebnisse seitenweit gecacht.
- Die berechneten Stile (`nexus-shot --styles`) aller 5 Seiten sind vor und nach den Fixes identisch.
- `var()`-Seitenbudget: höchstens 17 KB von 16 MiB verbraucht (wikipedia 10 KB, mdn 17 KB, news 11 KB).
- `parse_ms` (unveränderter Code) liegt rund 20 % über der M2-Messung – Lastschwankung der Maschine,
  Zeiten also nur grob vergleichbar.
- Weniger verschiedene Reset-Structs (wikipedia 129 → 127, news 174 → 146): die Border-Farbe bleibt
  `currentcolor`, statt pro Textfarbe aufgelöst zu werden.

## M3 – Box-Baum, Text und Layout

Messung: Release-Build, M3 · 2026-12-05 · gleicher Korpus · `nexus-shot corpus/<name>/index.html`,
Median aus 3 Läufen · Gerät 1280×800 · Systemschriften (Windows 11) · RAM = Working Set nach Parsen,
CSS, Kaskade, Box-Baum und Layout (mit Schrift-Datenbank).
`boxes` = Boxen im Box-Baum, `lines` = Zeilen aller Inline-Kontexte, `fonts_ms` = Warten auf den
Schrift-Scan nach dem Laden (er läuft parallel zum Parsen), `box_ms` = Box-Aufbau inklusive Shaping,
`faces` = geladene Schriftschnitte.

| Seite | Knoten | parse_ms | css_ms | style_ms | boxes | lines | fonts_ms | box_ms | layout_ms | faces | ram_mb |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| wikipedia | 10 481 | 10.1 | 7.2 | 69.7 | 1 091 | 993 | 0.1 | 31.5 | 3.1 | 24 | 21.4 |
| hackernews | 1 213 | 1.4 | 0.7 | 2.1 | 398 | 98 | 62.1 | 4.1 | 0.8 | 6 | 8.9 |
| mdn | 10 055 | 8.6 | 5.9 | 40.1 | 1 495 | 1 006 | 15.2 | 12.6 | 1.7 | 5 | 13.6 |
| blog | 4 453 | 3.5 | 5.7 | 6.4 | 1 326 | 866 | 52.2 | 8.5 | 1.3 | 4 | 12.5 |
| news | 7 406 | 34.1 | 17.7 | 67.7 | 1 455 | 778 | 0.1 | 7.0 | 1.7 | 3 | 22.1 |

Chrome-Messseite (`powershell -File corpus/probe/compare.ps1`, Chrome 158 headless, Viewport 1280):
**within 1px: 52 of 53** (98 %); die Absatzhöhen stimmen genau (Times 90, Arial 108, Times
`line-height: 1.5` 72).

Verbleibende Abweichung:
- `cb-line` (Zeile mit `<input type=checkbox>`): Nexus 23 px, Chrome 20 px. Die Checkbox selbst
  (13 × 13 bei x + 4) steht an derselben Stelle. Chrome legt die Grundlinie von Checkbox und Radio an
  die Unterkante der Border-Box, der untere Margin (3 px) hängt unter die Grundlinie; Nexus nimmt für
  alle ersetzten Elemente die untere Margin-Kante (CSS 2.1 §10.8.1). Folge: Zeilen mit Checkboxen
  sind 3 px höher. Kandidat für später (das Layout kennt die Art des Steuerelements noch nicht).

Beobachtungen:
- Alle Seiten unter 23 MB RAM (Budget 80 MB). Gegenüber M2 kommen 0,5–10 MB hinzu: Schrift-Datenbank,
  geladene Schnitte, geshapte Glyphen und der Box-Baum.
- `box_ms` ist der größte neue Posten (wikipedia 31,5 ms): fast alles davon ist Shaping. Das Layout
  selbst braucht höchstens 3,1 ms.
- Auf kleinen Seiten (hackernews, blog) dauert der Schrift-Scan (~60 ms) länger als das Laden der
  Seite; auf großen Seiten ist er verdeckt (`fonts_ms` 0,1).
- Der jeweils erste Lauf hatte `css_ms`-Ausreißer bis 411 ms (kalter Datei-Cache beim Lesen der
  CSS-Dateien); die Mediane sind davon nicht betroffen.
- `nexus-shot --layout` auf wikipedia: Überschriften sind Blöcke (`div.mw-heading`; das `h2` darin
  ist laut Wikipedias eigenem CSS `display: inline`), 53 von 66 Absätzen haben mehrere Zeilen.
- Flex, Grid und Tabellen sind in M3 Block-Container (BFC-Wurzeln): Seiten, die ihr Gerüst damit
  bauen, stehen noch untereinander statt nebeneinander.

## M4 – Malen, Scrollen, Fenster

Messung: Release-Build, M4 · 2026-12-07 · Korpus mit neuer Seite `blog-post` (Rust 1.100.0-Release-Beitrag,
`https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/`, per `fetch.ps1 -Only blog-post`; die URL lieferte
200, der Ausweichbeitrag war nicht nötig) · `nexus-shot corpus/<name>/index.html --bench-scroll`,
Median aus 3 Läufen · Gerät 1280×800, Skalierung 1; die Spalten „S2“ sind ein einzelner Lauf mit
`--scale 2` · Systemschriften (Windows 11) · RAM = Working Set nach dem ersten Bild.
`items` = Einträge der Anzeigeliste, `glyphs` = platzierte Glyphen, `paint_ms` = Anzeigeliste bauen,
`raster_ms` = erstes Bild rastern, `first_paint_ms` = Start bis erstes Bild, `Scroll` = Median/Maximum
der Bildzeit beim Durchscrollen der ganzen Seite (ein Bild je 100 px), `glyph_kb` = Glyphen-Cache.

| Seite | items | glyphs | paint_ms | raster_ms | first_paint_ms | Scroll med/max ms | Scroll S2 med/max ms | glyph_kb | glyph_kb S2 | ram_mb | ram_mb S2 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| wikipedia | 4 413 | 48 496 | 2.6 | 9.9 | 176.0 | 0.69 / 4.46 | 2.58 / 4.12 | 19 | 43 | 28.0 | 39.2 |
| hackernews | 428 | 3 686 | 0.3 | 12.6 | 113.4 | 0.74 / 1.19 | 2.16 / 2.81 | 39 | 90 | 13.4 | 25.2 |
| mdn | 1 888 | 23 695 | 1.3 | 10.6 | 119.0 | 0.54 / 1.74 | 1.84 / 7.25 | 41 | 111 | 18.8 | 30.5 |
| blog | 1 679 | 15 683 | 0.9 | 3.3 | 86.3 | 0.57 / 1.18 | 2.04 / 4.17 | 30 | 94 | 17.5 | 29.3 |
| news | 691 | 11 122 | 0.7 | 9.8 | 153.1 | 0.45 / 2.11 | 1.87 / 3.63 | 51 | 135 | 25.7 | 37.3 |
| blog-post | 1 006 | 13 234 | 0.7 | 4.5 | 101.1 | 0.64 / 2.39 | 2.65 / 6.24 | 34 | 101 | 19.6 | 31.4 |

Budgets (Skalierung 1, alle 6 Seiten): RAM < 80 MB (schlechteste: wikipedia 28.0), `first_paint_ms` < 300
(wikipedia 176.0), Scroll-`max_ms` < 16 (wikipedia 4.46). Alle eingehalten; kein Fix nötig. Die Spalten
„Scroll med/max“ sind der Median über die 3 Läufe des Medians bzw. des Maximums, das jeder Lauf über
alle Bilder misst. `layout_count` bleibt beim Scrollen 1 (Test `scrolling_never_relayouts`).
Bei Skalierung 2 liegen RAM unter 40 MB und das Scroll-Maximum unter 7.3 ms.

Abnahme:
- `cargo test --workspace`: 359 Tests, 0 fehlgeschlagen. `cargo build --workspace --release`: 0 Warnungen.
- `powershell -File corpus/probe/paint.ps1`: **regions within tolerance: 29 of 29** (keine Abweichler;
  Textproben `t-*` werden nur gemeldet: Tinte Nexus/Chrome 1,02 bzw. 1,05, Chrome zeichnet mit ClearType).
- `powershell -File corpus/probe/compare.ps1`: **within 1px: 52 of 53**, unverändert (`cb-line`, siehe M3).

Binärgröße (Release, KB):

| Programm | vor M4 (Commit ae8335d, Stand Ende M3) | nach M4 |
|---|---:|---:|
| nexus.exe | 1 369.5 | 4 169.5 |
| nexus-shot.exe | 2 732.5 | 3 982.0 |

„Vor M4“ aus einem `git archive ae8335d` in einem eigenen Verzeichnis mit eigenem `CARGO_TARGET_DIR`
(`cargo build --release --offline`). Vor M4 band `nexus.exe` nur nexus-dom, winit und softbuffer; der Zuwachs
kommt daher, dass die Anwendung jetzt die ganze Engine (css, layout, text, tiny-skia, swash) linkt. Beide
Programme tragen tiny-skia und swash.

Augenvergleich (`powershell -File corpus/compare/shoot.ps1` → `corpus/shots/index.html`, Nexus links,
Chrome 158 headless rechts, 1280×800, offline, helles Schema, Skripte entfernt). Beschreibung aus dem
Vergleich der Bilder; Chrome malt Text mit ClearType, Nexus in Graustufen (gewollt).
- **blog-post** (Ziel der Aufgabe): gleich sind Farben und Flächen (weißer Grund, gelber Balken unter der
  Überschrift), die Überschrift „Announcing Rust 1.100.0“ in Schriftgröße und Fettung, Datumszeile, Absätze mit
  gleichem Zeilenumbruch und gleichen Abständen, Inline-Code mit grauem Hintergrund, Rahmen und
  Rundung, der `$ rustup update stable`-Block mit Hintergrund, Rahmen und Rundung, Linkfarbe. Abweichungen:
  die Navigation (Flex-Zeile in Chrome) steht in Nexus untereinander und zentriert, wodurch der Artikel in
  Nexus 257 px tiefer beginnt; das Logo „Rust Blog“ sitzt in Nexus bei x = 88, in Chrome bei x = 9
  (Flex-/Margin-Folge derselben Zeile); Schrift Fira Sans fehlt, Fallback ist Arial/Times.
- **blog**: Fließtext, Links, dunkler Footer-Streifen und weiße Überschrift „Posts in 2026“ stimmen in Farbe und
  Schrift; Navigation untereinander statt nebeneinander; die Beitragsliste (Datum | Titel, Flex/Grid) steht in
  Nexus untereinander, daher beginnt der Streifen 257 px tiefer.
- **wikipedia**: Linkfarben und Inhaltsverzeichnis-Schrift stimmen, die Seite hat aber kein Mehrspalten-Gerüst
  (Flex/Grid, Tabellen): Menü, Suchfeld und Spalten stehen untereinander, Infobox und Artikeltext fehlen im
  ersten Bildschirm; Logo und Bilder fehlen (Chrome zeigt hier ein Platzhaltersymbol).
- **hackernews**: Farben (orange Kopfzeile, beiger Grund), Schrift und graue Domain-/Metazeilen stimmen; die
  Tabellenzeilen (Rang | Titel) werden als Blöcke untereinander gestellt, Titel zentriert, Seite nur 1074 px
  breit; es sind ca. 9 statt 22 Einträge sichtbar.
- **mdn**: Schrift, Überschrift mit grau hinterlegtem `display`, grüne Baseline-Plakette, Hinweisbox und
  Links stimmen; Kopfleiste, Seitenleisten und Navigation (Flex/Grid) fehlen oder stehen untereinander,
  Symbole (`background-color` plus ein nicht unterstütztes `mask-image`, das Chrome offline
  ausblendet) werden als volle schwarze Flächen gemalt, Text überlappt in der Kopfzone.
- **news**: Container (grauer Rand, weiße Spalte), Kicker-Plakette, blaue Überschrift und Teaser stimmen,
  auch die Schrift; Kopfzeile mit Logo und Menü fehlt (Bilder/Flex), die Bildfläche (Chrome: grauer Platzhalter) ist
  in Nexus leer, daher beginnt der Text 80 px tiefer.

Urteil des Nutzers (2026-12-07): sieht fürs Erste ganz okay aus. Die Abweichungen oben sind bekannt und gehören
zu späteren Meilensteinen (Flex/Grid, Tabellen, Bilder).

Bekannte Lücken (M4):
- Flex-Navigation steht untereinander, Tabellen und Grid sind Block-Container (wie M3).
- Bilder, Web-Fonts (Fira Sans → Arial) und SVG werden nicht geladen/gemalt.
- mask-image wird nicht unterstützt (Symbole als volle Flächen).
- `position: relative` an Inline-Boxen verschiebt nichts, auch nicht die Blöcke darin (Chrome verschiebt bei
  `<span style="position:relative;left:200px">A<p>B</p>C</span>` alle drei Zeilen um 200 px). `relative_offset`
  wirkt nur auf Block-, atomare und Float-Boxen; vorgemerkt für M7 (`position`).
- Sichtprüfung des Fensters (Scrollen, Größenänderung, HiDPI) durch den Nutzer (2026-12-08): passt (R12).
- Chrome malt Text mit ClearType, Nexus in Graustufen (gewollt); `t-*`-Proben werden deshalb nur gemeldet.

## M5 – Netz, Adressleiste, Navigation

Messung: Release-Build, M5 · 2026-12-08 · Commits `92d8f81^..99d3896` (13 Commits, erster `92d8f81`). Der
Nutzer hat am 2026-12-08 Abrufe von de.wikipedia.org und html.duckduckgo.com freigegeben; gemessen wurde die
Wikipedia-Seite, die DuckDuckGo-Suche wurde einmal aufgerufen (siehe „Bekannte Lücken“).

Lokale Referenz (`target\release\nexus-shot.exe corpus\wikipedia\index.html --png corpus\shots\wikipedia-local.png`,
ein einzelner Lauf, Exit 0): `ram_mb` 28.3 (M4: 28.0), `items` 4 413, `glyphs` 48 496, `paint_ms` 1.9,
`raster_ms` 7.5, `first_paint_ms` 322.5 (kalter erster Lauf mit PNG-Ausgabe). Fünf warme Läufe ohne PNG:
`first_paint_ms` 126.4 / 126.9 / 130.6 / 131.5 / 136.4, Median **130.6** (M4: 176.0, also keine Verschlechterung),
`ram_mb` Median 28.8 (28.2 bis 28.8). Das PNG liegt in `corpus/shots/` und ist git-ignoriert
(wie die Bilder in M4), es wird nicht committet.

Live-Messung (Wikipedia `Rust_(Programmiersprache)`, `nexus-shot` mit URL):
Gemessen am 2026-12-08 mit Freigabe des Nutzers (nur diese Seite und ihre Ressourcen), Exit 0:
- RAM nach dem Laden: `ram_mb` **32.2**, unter der Marke von 80 MB (Obergrenze 120 MB); lokal 28.3.
- `first_paint_ms` live (5 Läufe): 262.3 / 264.5 / 267.6 / 271.9 / 278.4, Median **267.6**; `ram_mb` 32.2 bis
  32.3, Median 32.2. Lokal warm: Median 130.6 (5 Läufe) bzw. 131.8 (ein weiterer Lauf, `css_ms` 7.8).
- `net_ms` (nur der Abruf des HTML, `nexus-shot` gibt es seit `ae2d493` aus), 5 weitere Live-Läufe am
  2026-12-08: 76.1 / 83.0 / 84.8 / 88.5 / 101.8, Median **84.8** ms. `css_ms` derselben Läufe enthält das Laden
  der Stylesheets über das Netz: 49.3 / 50.9 / 58.8 / 62.6 / 77.6, Median 58.8 (lokal warm 7.8).
  `first_paint_ms` dieser Läufe im Median 267.9, `ram_mb` 32.1 bis 32.5. Zum Vergleich die frühere Schätzung
  ohne `net_ms`: Differenz der Mediane live minus lokal warm 137.0 ms (267.6 minus 130.6); sie enthält HTML-Abruf,
  Stylesheet-Abruf und TLS und passt zu 84.8 + (58.8 − 7.8) ≈ 136 ms.
- Zählwerte live wie lokal in allen 5 Live-Läufen und im lokalen Lauf gleich: `nodes` 10 481, `rules` 1 480,
  `boxes` 1 091, `lines` 993, `items` 4 413, `glyphs` 48 496. Erster Live-Lauf sonst: `parse_ms` 10.9,
  `style_ms` 61.7, `box_ms` 28.8, `layout_ms` 2.7, `paint_ms` 2.0, `raster_ms` 7.2, `sheets=6`.
- Sichtvergleich `wikipedia-live.png` gegen `wikipedia-local.png` (nach Augenmaß): Aufbau und Text stimmen im
  ersten Bildschirm überein (Menü, Suchfeld, Links, Inhaltsverzeichnis); ein Unterschied war nicht zu sehen.
  Die Liste der Rückfälle gegenüber Chrome bleibt wie in M4 (kein Mehrspalten-Gerüst, keine Bilder).

Prüfungen ohne Netz:
- `cargo test --workspace`: 472 Tests, 0 fehlgeschlagen (alle ohne Internet, Netztests gegen den lokalen
  Testserver). `cargo build --workspace --release`: 0 Warnungen.
- `cargo tree -i aws-lc-sys`: geprüft abwesend, `error: package ID specification `aws-lc-sys` did not match any
  packages`. `cargo tree -i aws-lc-rs`: geprüft abwesend, `error: package ID specification `aws-lc-rs` did not
  match any packages`. Der Build braucht weder CMake noch NASM (rustls mit `ring`, ureq 3.5.2).
- `powershell -File corpus/probe/paint.ps1`: **regions within tolerance: 29 of 29**.
- `powershell -File corpus/probe/compare.ps1`: **within 1px: 52 of 53**, unverändert (`cb-line`, siehe M3).

Binärgröße (Release, KB):

| Programm | vor M5 (Commit 92d8f81^, Stand Ende M4) | nach M5 |
|---|---:|---:|
| nexus.exe | 4 173.5 | 6 452.0 |
| nexus-shot.exe | nicht gemessen | 6 125.0 |

„Vor M5“ aus einem `git archive 92d8f81^` in einem eigenen Verzeichnis mit eigenem `CARGO_TARGET_DIR`
(`cargo build --release --offline -p nexus`); nur `nexus.exe` wurde dort gebaut, daher fehlt `nexus-shot.exe`
„vor M5“. Der Zuwachs von rund 2,2 MB kommt vermutlich aus (nicht einzeln gemessen) ureq mit rustls/ring,
webpki-roots, gzip, brotli und Cookies.

Bekannte Lücken (M5):
- Keine Bilder, keine Formulare (auch das Suchfeld einer Seite sendet nichts), kein Seiten-Cache (Zurück/Vor
  lädt die Seite neu, nur die Scrollposition wird wiederhergestellt).
- DuckDuckGo (ein Aufruf am 2026-12-08, `nexus-shot "https://html.duckduckgo.com/html/?q=Borrow+Checker"`,
  Exit 0): Trefferliste mit 10 Treffern, keine Prüfseite. Die Treffer-Links lauten
  `//duckduckgo.com/l/?uddg=<Ziel-URL kodiert>&rut=…`, führen also über den Weiterleiter auf `duckduckgo.com`.
  Ob dieser per HTTP weiterleitet (folgt Nexus) oder eine Zwischenseite zeigt, ist nicht geprüft (kein Abruf
  außer der Suchseite selbst und ihrem Stylesheet `//duckduckgo.com/dist/h.….css`).
- Der Treffertest für Links läuft bei jeder Mausbewegung und jeder Scrollposition über alle Boxen (O(Boxen));
  auf sehr großen Seiten kann das spürbar werden.
- Beendet sich ein Ladevorgang, während das Adressfeld den Fokus hat, behält die Leiste den getippten Text
  (Esc stellt die URL wieder her).
- `CursorLeft` (Maus verlässt das Fenster) wird nicht behandelt.

Nach der Schlussprüfung von M5 (Fixes `61d04ae..ae2d493`: ein Stylesheet-Budget für Links und Importe,
schnelles mehrfaches Zurück/Vor, Tastenwiederholung, Panic im Ladefaden, `net_ms` in `nexus-shot`):
`cargo test --workspace` 480 Tests grün, `cargo build --workspace` 0 Warnungen, `paint.ps1` 29 von 29,
`compare.ps1` `within 1px: 52 of 53`. Weitere kleine Reste stehen in der Übergabe
`docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`, „Liegengebliebenes aus M5“.

Abnahme durch den Nutzer: ausstehend (Liste im Plan `2026-12-07-nexus-m5-net.md`, „Abnahme für M5“, und in
`docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`).

## M6a – Absolute Positionierung

Messung: Release-Build, M6a · 2026-12-08 · Commits `daf65a2..4e53744` (erster `daf65a2`; Design `dd4a832`,
Plan `64deb2c`). `absolute`/`fixed` stehen nach `top`/`right`/`bottom`/`left` gegen ihren Containing Block,
Screenreader-Texte (absolut/fix, `overflow` ≠ `visible`, Rahmen-Box ≤ 1×1 px) werden weder gemalt noch
getroffen. Dazu zwei Nachträge, die erst der Augenvergleich auf `news` gezeigt hat (Design §7.3: keine Seite
darf schlechter werden):
- `transform` mit nur Verschiebungen (`translate`, `translateX/Y/Z`, `translate3d`, `3e07466`). Die
  Kopfleiste von `news` steht mit `position:fixed;left:50%;transform:translate(-50%)`; ohne `translate` rückte
  sie nach Task 1–3 von x = 88 (zufällig richtig, statische Lage) auf x = 640 und ragte rechts aus dem Bild.
  Prozente gelten gegen die eigene Rahmen-Box, die Verschiebung wirkt im Nachlauf auf Block-, atomare, Float- und
  Out-of-flow-Boxen samt Teilbaum; der Fluss bleibt unverändert.
- Ein geschlossenes `<details>` erzeugt nur noch Boxen für sein erstes `<summary>` (`4e53744`), egal welches
  `display` der Autor setzt (wie der Shadow-Slot in Chrome). Vorher schlug Autor-CSS
  (`.burger-navi{display:flex}`) die UA-Regel `display:none`; mit `translate(100%)` stand das zugeklappte
  Burger-Menü von `news` dann im Streifen x = 1192–1280 sichtbar. Die Lücke bestand schon vor M6a (im Vorher-Bild
  stand „Suchbegriff“ aus demselben Menü oben links).
- Nach der Gesamtprüfung (`29bd649`): Ein Element mit `transform` ≠ `none` (auch `translateZ(0)` oder eine Liste
  mit `rotate`) ist wie in Chrome CB für absolute und fixe Nachkommen; `fixed` nimmt das nächste transformierte
  Vorfahr-Element, sonst den Viewport. Ohne das wären absolute Kinder von `translateZ(0)`-Hüllen an den Seitenanfang
  gesprungen (vor M6a standen sie zufällig richtig). Riesige `translate`-Summen sättigen statt auf 0 zu fallen.

Abnahme (automatisch):
- `cargo test --workspace`: 532 Tests, 0 fehlgeschlagen, 2 ignoriert (nach `29bd649`; vorher 516).
  `cargo build --workspace`: 0 Warnungen.
- `powershell -File corpus/probe/paint.ps1`: **regions within tolerance: 29 of 29**.
- `powershell -File corpus/probe/compare.ps1`: vorher **52 of 53**, nachher **within 1px: 67 of 68**. Neu in
  `flow.html` (15 Ids, alle innerhalb 1 px): `abs-right`, `abs-pct`, `abs-fill`, `abs-stretch`, `abs-outer`,
  `abs-inner`, `rel-cb`, `abs-in-rel`, `sticky-cb`, `abs-in-sticky`, `abs-center`, `abs-shrink`, `abs-inline`,
  `abs-translate`, `translate-static`. Daneben bleibt nur `cb-line` (Nexus 8 7008 1264 23, Chrome
  8 7008 1264 20, seit M3). Kein `fixed` mit `bottom` in der Probe (Viewport-Höhen von Chrome und Nexus
  unterscheiden sich).

Augenvergleich (`shoot.ps1`, erster Bildschirm 1280×800, Nexus vor Task 1 = Commit `64deb2c` gegen nach
`4e53744`, Bilder angesehen und byteweise verglichen):
- **blog-post, blog, hackernews:** Nexus-Bild byteweise gleich. Neutral.
- **wikipedia:** Der Screenreader-Text „Hauptmenü“ unter dem Menü-Symbol ist weg, wie in Chrome. Besser.
- **mdn:** Die Sprungmarken „Zum Hauptinhalt springen“/„Zur Suche springen“, die oben links übereinander
  lagen, stehen per `top` bei y = −320 außerhalb des Bildes. Das blaue Symbol des Übersetzungs-Hinweises
  (`::before`) rückt von (0, 206) nach (16, 228) und verdeckt den Textanfang nicht mehr. Besser. Das schwarze
  20×20-Feld im Baseline-`summary` (Aufklapp-Pfeil, `mask-image` fehlt) wandert von x = 16 an den rechten Rand
  seines CB (x = 1244), weil der Kasten in Nexus ohne Grid 1280 breit ist. Neutral.
- **news:** Die Zeile „tagesschau.de - die erste Adresse …“ und das Label „Suchbegriff“ sind weg, die graue
  Bildfläche des Aufmachers (128–1152 × 118–566) steht wie in Chrome, die Kopfleiste bei x = 88 mit „Startseite“
  bei x = 140, das Burger-Menü ist zu. Besser. Logo, Menüpunkte (Flex) und Bilder fehlen weiter (M6b, M8).
- Nichts liegt schlimmer übereinander als vorher, keine vorher versteckten Texte wurden sichtbar.
- Nur der erste Bildschirm ist verglichen; das Durchblättern von Blog, News und MDN im Fenster ist Teil der
  Abnahme durch den Nutzer.

`shoot.ps1` aufrufen mit
`powershell -NoProfile -Command "& './corpus/compare/shoot.ps1' -Pages blog-post,news,mdn,wikipedia,blog,hackernews; exit $LASTEXITCODE"`:
Mit `powershell -File … -Pages a,b` kommt die Liste als ein einziger String an, ohne `-Pages` hält das Skript
`corpus/shots` für eine Seite und bricht ab (nicht behoben).

Bekannte Lücken (M6a):
- `fixed` scrollt mit (steht nur im ersten Bildschirm richtig; Entscheidung des Nutzers 2026-12-08).
- Reine Höhenänderung des Fensters layoutet nicht neu (R16), `fixed` mit `bottom` oder Prozent-Höhe bleibt
  bis zum nächsten Layout stehen.
- Inline-Elemente sind kein CB; ein absolutes Kind nimmt den nächsten positionierten Block-/atomaren Vorfahren.
- Durch `top`+`bottom` gestreckte Boxen setzen ihre Kinder nicht neu (Ansatz A).
- Kein senkrechtes Zentrieren mit `margin: auto`.
- `clip`/`clip-path` werden nicht geparst; versteckt wird nur nach der 1×1-Regel. `overflow` schneidet nicht ab
  (M7).
- `transform` kennt nur Verschiebungen; enthält die Liste eine andere Funktion (`rotate`, `scale`, …), wird das
  ganze `transform` ignoriert. Unbekannte Funktionen (`foo(1px)`) gelten als gültig (Chrome verwirft sie) und
  machen das Element zum CB. `transform` bildet beim Malen keinen eigenen Stapelkontext (Chrome schon).
- Riesige Werte: `left:-1e39px` und Prozent-`translate` jenseits von f32 fallen über `clamp_len` auf 0 statt auf
  den Rand zu sättigen (nur `translate` in px sättigt).

Abnahme durch den Nutzer (2026-12-08): passt (Design `docs/superpowers/specs/2026-12-08-nexus-m6a-position-design.md`
§7, Liste in `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`, Schritt 1 d).

## M7a – Floats, `fixed`/`sticky`

Messung: Windows (Release), 2026-12-09 · Commits `b1cdafd..6646dc4` (Design
`docs/superpowers/specs/2026-12-09-nexus-m7a-floats-position-design.md`, Plan
`docs/superpowers/plans/2026-12-09-nexus-m7a-floats-position.md`). `float` und `clear`, Block-Formatierungskontexte
(umschließen Floats, weichen Floats aus), Text fließt um Floats, `fixed` und `sticky` bleiben beim Scrollen stehen
bzw. kleben (Deckebene), `position: relative` an Inline-Elementen.

Abnahme (automatisch):
- `cargo test --workspace --no-fail-fast`: alle Tests grün (unter Windows läuft auch
  `existing_relative_path_on_the_command_line_opens_the_file`).
- `powershell -File corpus/probe/paint.ps1`: **regions within tolerance: 29 of 29**.
- `powershell -File corpus/probe/compare.ps1`: vorher **67 of 68**, nachher **within 1px: 74 of 75**. Die sieben
  neuen Ids aus `flow.html` (`float-left`, `float-right`, `float-text`, `float-clear`, `float-bfc`,
  `float-contain`, `rel-inline`) liegen alle innerhalb 1 px. Daneben bleibt nur `cb-line` (Nexus 8 7008 1264 23,
  Chrome 8 7008 1264 20, seit M3).
- Cloud (Linux, Release): `nexus-shot --bench-scroll` auf `news` (fixe und klebende Boxen): `median_ms` 0,6–0,7,
  `max_ms` ≈ 1,1. `first_paint_ms` (Windows, `shoot.ps1`): blog 91, blog-post 92, hackernews 82, mdn 192, news 149.
- `shoot.ps1` hielt seinen eigenen Ordner `corpus/shots` für eine Seite und brach nach den sechs Seiten ab; behoben
  in `6646dc4` (überspringt `probe`, `shots`, `compare`).

Abnahme im Fenster (Nutzer, 2026-12-09): passt.
- `de.wikipedia.org/wiki/Rust_(Programmiersprache)`: Infobox rechts, Text daneben und darunter über die volle Breite.
- `www.wikipedia.org`: die zehn Sprachen im Kreis um den Globus.
- `www.tagesschau.de`: sieht gut aus; das Menü der klebenden Kopfzeile liegt über den Bildern (siehe Lücken).

Bekannte Lücken (M7a):
- Die Deckebene liegt immer über der Seite (kein `z-index` zwischen Seite und `fixed`/`sticky`, M7b). Auf `news`
  zeigt die klebende Kopfzeile ihr überlaufendes Menü über dem Aufmacher; Ursache ist das fehlende
  `overflow: hidden` (M7b).
- `sticky` bezieht sich nur auf das Fenster (kein eigener Scroll-Container, M7b).
- Ein Float mitten im Absatz steht erst ab der nächsten Zeile (Browser: oben in der aktuellen, wenn es passt).
- `<br clear>` fehlt (kommt im Korpus nicht vor). Mehr als 1 000 Floats pro Formatierungskontext werden nicht mehr
  getrackt (stehen oben an ihrer Seite).
- Die Lage eines Blocks im Float-Kontext wird vor dem Layout geschätzt; bei zusammenfallenden Rändern, die erst
  spätere Geschwister bestimmen, stimmt der Bezug zu Floats außerhalb des Elternelements nur auf einen Rand genau.
- Seitenkopf und Tabs von Wikipedia stehen untereinander (Flexbox, M8); Infobox-Tabelle ohne Tabellenlayout (M7b).


## M7b, M8, M9 (Überlauf, z-index, Tabellen, Flexbox, Grid)

Abnahme (automatisch, Nutzer, Windows, 2026-12-10):
- `cargo test --workspace --no-fail-fast`: alle Tests grün.
- `powershell -File corpus/probe/paint.ps1`: **regions within tolerance: 29 of 29**.
- `powershell -File corpus/probe/compare.ps1`: **within 1px: 104 of 105** (vorher 74 von 75). Die neuen Ids für
  Tabellen (`tbl-*`, `clip-box`), Flex (`flex-*`) und Grid (`grid-*`) liegen alle innerhalb 1 px; es bleibt nur
  `cb-line` (Nexus 23, Chrome 20, seit M3). Absatzhöhen stimmen genau (90, 108, 72).
- Cloud (Linux, Release, `--bench-scroll`, `median_ms` / `first_paint_ms`): wikipedia 2,7 / 152, mdn 1,4 / 101,
  news 1,6 / 147, hackernews 0,5 / 17, blog 0,3 / 31.

Abnahme im Fenster (Nutzer, 2026-12-10), Titelleiste: RAM 58–83 MB, Bildzeit 2–17 ms, erstes Bild 142–739 ms.
- Wikipedia (Rust-Artikel): Kopfzeile in einer Zeile, Infobox zweispaltig im Rahmen, Text umfließt sie.
- `www.wikipedia.org`: Sprachen um den Globus. Hacker News: Spalten, Kopfleiste. MDN: drei Spalten ohne Überlappung.
- tagesschau: Menü waagerecht, Bild in der weißen Box, Überschriften mit Leerzeichen, Teaser nebeneinander.

Beim Abnehmen gefundene Fehler (alle behoben):
- Eine Tabelle mit `width` blieb schmaler als ihre Spalten (Infobox ragte aus dem Rahmen), `177c043`.
- Flex-/Grid-Items umschlossen ihre Floats nicht (Höhe 0, Items übereinander, Seite dreimal zu hoch), `2dfa02a`.
- `display:-webkit-box` (Line-Clamp-Trick) wurde als Flex behandelt und verschluckte Leerzeichen, `e83a815`.

Bekannte Lücken (M7b–M9): `<br clear>`, anonyme Tabellenboxen, `<col width>`, `caption-side`, Grundlinien-
Ausrichtung in Flex/Grid, `wrap-reverse`-Spiegelung, `min-height:auto` in Spalten, benannte Grid-Linien, `subgrid`,
`dense`, scrollbare `overflow:scroll/auto` (nur Schnitt), `sticky` nur gegen das Fenster, Klick-Menüs ohne JS (M10),
Treffertest für den Rest hinter einer festen Deckbox ungetestet.

## M10 (JavaScript über Boa)

Gebaut (Cloud, Linux, Release): `nexus-js` mit DOM-Brücke (Abfragen, Attribute, `innerHTML`/`outerHTML`/`insertAdjacentHTML`,
`cloneNode`, `replaceChild`, `matches`/`closest`/`contains`, `createDocumentFragment`, `style`, `dataset`, `hidden`,
Formular-Eigenschaften), Ereignisse (Capture/Target/Bubble, `on<type>`, Event-Konstruktoren, Timer, `DOMContentLoaded`/`load`,
`resize`, `scroll`, `keydown` aus der App), Layout-Werte (`getBoundingClientRect`, `offset*`, `client*`, `innerWidth`),
`getComputedStyle` (22 Eigenschaften), `fetch`/`XMLHttpRequest` (eigene Threads, Same-Origin/CORS-Prüfung), Observer-Stubs.

Cloud-Messung (`NEXUS_JS_CONSOLE=1 nexus-shot --layout`): keine Skriptfehler auf hackernews, wikipedia, news, mdn, blog,
blog-post. `first_paint_ms` (schwankt stark, zwei Läufe): hackernews 12,8, wikipedia 144–203, news 103–108, mdn 104–138.
Die Stile werden nach den Skripten nur noch neu berechnet, wenn ein Skript das Dokument geändert hat (vorher immer).

Bekannte Lücken (M10): Tippen in `<input>`/`<textarea>`, `keyup`/`keypress`, Formular-Absenden, `abort()`, `FormData`,
`Blob`, Preflight, echte `MutationObserver`/`ResizeObserver`, `localStorage` nur im Speicher, `cookie` leer, Größen beim
ersten Skriptlauf noch 0, `getComputedStyle` beim ersten Aufruf leer.

## mask-image (nach M10)

`mask-image` (auch `-webkit-`), `mask-size`, `mask-position`, `mask-repeat` und SVG-Bilder (resvg, auch als `data:image/svg+xml`
und für `background-image`/`<img>`): Die Hintergrundfarbe wird durch die Alphakanal-Maske gemalt. Vorher malten Icons
(Wikipedia-Menü, Inhaltsverzeichnis-Pfeile, MDN-Navigation) ein volles schwarzes Quadrat. Solange die Maske noch lädt, wird
nichts gemalt. Lücken: die Kurzschreibweise `mask`, `mask-mode`, `mask-composite`, `mask-clip`/`-origin`, Verläufe als Maske,
SVG-Text und eingebettete Rasterbilder in SVG.

## M11 (Schatten, Verläufe, Umrisse, M11.4/M11.5)

Gebaut (Cloud, Linux): `box-shadow` außen (Versatz, Weichzeichner, Streuung, mehrere) und **`inset`** (in der
Padding-Box, unter dem Rand), `text-shadow`, Verläufe (`linear`, `radial`, `conic`, `repeating-*` als
`background-image`), **`outline`/`outline-offset`** (Ring außerhalb der Border-Box, `outline: auto` wird fest),
**`aspect-ratio`** (Block-Boxen: Höhe aus der benutzten Breite, `box-sizing: border-box` beachtet; ersetzte Elemente:
fehlende Achse aus dem Verhältnis), **`cursor`** (36 Keywords, gewinnt gegen den Link-Zeiger), **`pointer-events: none`**
(Trefferprüfung fällt auf das darunter durch, geerbt) und **`user-select`** (nur berechnet).

Cloud-Test: `cargo test --workspace` grün außer dem bekannten `nexus`-Test
`existing_relative_path_on_the_command_line_opens_the_file`, siehe unten.

Windows-Abnahme (Nutzer, 2026-12-12): Probe `corpus/probe/effects.html` im Fenster und mit Brave verglichen –
**bestanden**. Gesehen: Umrisse (fest, gestrichelt mit 4 px Abstand, `0`, doppelt mit runder Ecke, `currentcolor`),
Innenschatten (weich, versetzt, außen+innen, harter 3-px-Ring, Text über dem Schatten), Seitenverhältnisse 160×90,
120×120, 160×120, Zeiger (Hand, Greifhand, Textbalken, Eieruhr, Verbot). `#a3` bleibt schmaler als Brave (Lücke
unten); `pointer-events: none` zeigt kein Bild, nur die Tests decken es ab. Die Seitenverhältnis-Reihe der Probe hat
`align-items: start` (`4d19dad`), weil `stretch` in der Reihe die Höhe vorgibt und das Verhältnis verbirgt.

Bekannte Lücken (M11): `border-image` ganz; `outline` an Inline-Fragmenten (nur Block-/inline-block-Boxen);
`aspect-ratio` leitet keine Breite aus einer festen Höhe ab (außer bei ersetzten Elementen) und wirkt nicht an
Flex-/Grid-Items; `user-select` ohne Wirkung (keine Textauswahl).

## M12.1 (Formularelemente malen)

Gebaut (Cloud, Linux): `input` zeigt `value` oder `placeholder`, `textarea` seinen Text (Zeilenumbrüche bleiben),
`select` die gewählte Option, `button` und `input[type=submit|reset|button]` ihre Beschriftung (zentriert). Eigenes
Aussehen bei `appearance: auto`: Checkbox (weißes Kästchen mit Rand, blauer Haken bei `checked`), Radio (Kreis mit
Punkt), Pfeil am `select`, `progress` und `meter` als Balken (`accent-color` für den Fortschritt, Grün/Gelb/Rot beim
`meter` nach `low`/`high`/`optimum`); `appearance: none` und `-webkit-appearance: none` schalten es ab, dann malt nur
die Seite. `::placeholder` mit eigenem Stil (UA: `#757575`), `:disabled` grau. Fokus: ein Klick setzt `:focus` und
`:focus-visible` (`Page::set_focus` rechnet die Stile neu); der UA-Ring ist `2px solid #0075ff` an Feldern.

Probe: `corpus/probe/forms.html` (Textfelder, Textarea, Knöpfe, Select, Checkbox, Radio, Progress, Meter,
`appearance: none`). Linux-Render geprüft: Platzhalter grau, gesperrte Texte grau, Haken und Punkt an der richtigen
Stelle, `progress` 30 % blau, unbestimmt bei einem Drittel, `meter` grün/rot nach `optimum`.

Cloud-Test: `cargo test --workspace --no-fail-fast` – 70 Suiten grün; offen ist nur `nexus-net`
`sends_a_script_request_with_method_headers_and_body` (`Connect: Peer disconnected`, auch einzeln; das Netz-Crate
wurde in M12 nicht geändert).

Windows-Abnahme: **offen** – `corpus/probe/forms.html` mit Brave vergleichen: Kästchen und Radio (Größe, Haken),
Pfeil am Select, Balken, Platzhalter, gesperrte Elemente, Rahmen nach einem Klick in ein Feld. Werte hier eintragen.

Bekannte Lücken (M12.1): `select` öffnet keine Liste (`multiple`/`size` fehlen); unbestimmter `progress` steht still
(Chrome animiert); `meter`-Farben vereinfacht; Fokus nur per Klick (kein Tab, kein Tippen, kein Textcursor, M13).

## M12.2 (Auswahl, Textcursor, Farbschema)

Neu: `::selection` (Stil wird berechnet und je Element abgelegt, `StyleMap::selection`), `caret-color` (geerbt,
`auto` oder eine Farbe, `InheritedStyle::caret_color`) und `color-scheme` (`normal`, `light`, `dark`, `light dark`,
`only …`; geerbt, `ColorScheme::is_dark()`). Test: `nexus-css/tests/cascade.rs::selection_caret_color_and_scheme`.

Noch ohne Wirkung im Bild: Textauswahl und Textcursor gibt es nicht (M13); eine dunkle Seite malt weiter hell.
`color-scheme: dark` macht Formularfelder dunkel (Hintergrund `#3b3b3b`, Rand `#626262`, Text `#e8e8e8`, wie in
Chrome); eine Fläche, die die Seite selbst setzt, bleibt. `input type=password` zeigt einen Punkt je Zeichen (`•`),
nie den Wert. Test: `nexus-engine/tests/page.rs::password_shows_bullets_and_dark_scheme_darkens_the_field`.

## M12.3 (Werte aus Skripten)

`input.value = x` schreibt jetzt das `value`-Attribut (bei `textarea` den Text), `input.checked = true` das
`checked`-Attribut. Das Bild folgt damit dem DOM: der nächste Restyle und Layout zeigt den neuen Wert. Test:
`nexus-engine/tests/page.rs::script_sets_value_and_checked_that_layout_shows` prüft Attribut und Zeilentext der Box.
Probe: `corpus/probe/forms-script.html` (im Fenster prüfen).

Hinweis: `nexus-shot` stürzt auf Windows bei Seiten mit Skript ab (Stapelgröße des Haupt-Threads). Auch
`corpus/probe/js.html` und `paint.html` betroffen, unabhängig von M12; das Fenster ist nicht betroffen.

Grenzen (M12.3): `input.value = x` schreibt das Attribut, also zeigt `getAttribute('value')` danach den neuen Wert
(Chrome behält den alten); `select.value` wählt keine Option; ein per Skript gesetzter Wert geht beim Zurücksetzen
(`form.reset`) nicht auf den Vorgabewert zurück.

## M13.1 (Tippen, Textcursor, Select-Liste)

Neu: Ein Klick in ein Textfeld (`input` mit Text-Typ, `textarea`) setzt den Fokus und den Cursor an die geklickte
Stelle; Tippen, Backspace, Entf, ←/→, Home/End ändern den Wert (im `textarea` auch Enter). Der Wert steht im DOM
(`value`-Attribut bzw. Text), darum folgen Layout und Bild. Der Cursor wird als 1-px-Linie in Textfarbe (oder
`caret-color`) gemalt; über Textfeldern zeigt der Zeiger den Textbalken. Ein Klick in ein `select` öffnet eine Liste
mit allen Optionen (gewählte Zeile blau, wie Chrome); ein Klick auf eine Zeile wählt sie (`selected`), schließt die
Liste und feuert `input`/`change`; Escape oder ein Klick daneben schließt sie. Ein Klick in die Adresszeile nimmt
Fokus und Liste von der Seite.

Tests: `nexus-engine/tests/edit.rs` (Einfügen, Löschen, Pfeile, Home/End je Zeile, gesperrte Felder),
`nexus-engine/tests/page.rs::caret_is_painted_in_the_focused_field_and_takes_caret_color` und
`::an_open_select_list_has_a_row_for_every_option`. Linux-Bild geprüft (Cursor nach „Hal“ in `t1`, Liste unter
`se1` mit blauer Zeile „Gewählt“).

Windows-Abnahme (Nutzer, 2026-12-12): Probe `corpus/probe/forms.html` im Fenster – **bestanden**. Gesehen: Tippen
in Textfelder, Dropdowns öffnen und eine Option wählen.

## M13.2 (Auswahl, Zwischenablage, Tab, Absenden)

Neu: Text in Textfeldern markieren (Maus ziehen, Shift+←/→/Home/End, Ctrl+A), Auswahl ersetzen beim Tippen,
Ctrl+C/X/V über die Zwischenablage (Passwortfelder kopieren nichts). Die Auswahl liegt als heller Balken unter dem
Text (`::selection`-Hintergrund, sonst `#b4d5fe`), der Cursor bleibt als Linie. Tab/Shift+Tab wandern durch Links und
Formularelemente in Dokumentreihenfolge; ein Textfeld bekommt den Cursor am Ende, Enter/Space öffnen ein fokussiertes
`select`, Enter folgt einem Link. Enter in einem einzeiligen Feld und ein Klick auf `input[type=submit]` oder
`button[type=submit]` senden das Formular: `GET` hängt die erfolgreichen Felder an die Aktion (deren Query wird
ersetzt), `POST` schickt sie als `application/x-www-form-urlencoded`-Body. Gesperrte Felder, Felder ohne `name`,
ungesetzte Checkboxen/Radios, `file`/`reset`/`image` und nicht gedrückte Knöpfe fehlen.

Tests: `nexus-engine/tests/edit.rs` (Auswahl, Ersetzen, `SelectAll`),
`tests/page.rs::the_selection_is_painted_under_the_field_text`,
`tests/focus.rs::tab_order_lists_links_and_controls_that_take_focus`, `tests/form.rs` (GET-Query, POST-Body,
gedrückter Knopf, Aktion mit alter Query), `tests/load.rs::a_file_url_with_a_form_query_opens_the_file`. Probe:
`corpus/probe/forms-send.html` sendet an `forms-sent.html`, das die Query zeigt.

Windows (2026-12-12): der Klick auf „Senden“ beendete das Fenster mit `thread 'main' has overflowed its stack`. Die
Ursache war nicht das Senden: jede Seite mit Skript stürzte im Debug-Build ab, weil Boa mehr als die 1 MB Stapel des
Haupt-Threads braucht. Behoben mit 64 MB Reserve (`apps/nexus/build.rs`, `apps/nexus-shot/build.rs`);
`nexus-shot corpus/probe/forms-sent.html` läuft wieder.

Danach fehlte die Query in der Adresszeile und in `location.search`: `load_file` baute die `file:`-Adresse ohne sie neu.
Die Query bleibt jetzt erhalten; `tests/load.rs::a_file_url_with_a_form_query_opens_the_file` prüft Adresse und
`location.search`.

Windows-Abnahme (Nutzer, 2026-12-12): passt. Gesehen: Tippen in Felder, Tab zwischen den Feldern, Enter sendet das
Formular, Pflichtfeld ohne Inhalt stoppt das Senden und bekommt den Fokus.

Grenzen (M13.2): `::selection` ändert nur den Hintergrund, nicht die Textfarbe; eine Auswahl über mehrere Zeilen
bekommt einen Balken je Zeile, ein Zeilenumbruch nur einen kleinen Block; kein Doppelklick für ein Wort; kein
`tabindex>0` zuerst; kein `formaction`/`formmethod`/`enctype=multipart`; ein gesperrtes `fieldset` sperrt seine Felder
nicht; der `submit`-Event der Seite feuert nicht; ein POST-Eintrag wird mit „Zurück“ als GET neu geladen. POST wurde
mit Tests geprüft, nicht im Fenster.

## M13.3 (Ereignisse, Auswahl, Pflichtfelder)

Neu: Jede Taste erreicht die Seite als `keydown`, bei druckbaren Zeichen und Enter als `keypress`, beim Loslassen als
`keyup`; das Ziel ist das fokussierte Element, sonst `body`. Ein `preventDefault` im `keydown` unterdrückt die
Standardaktion (Tippen, Enter sendet, Tab, Scrollen). Ein Fokuswechsel feuert `blur`, `focusout`, `focusin` und
`focus` als `FocusEvent` in dieser Reihenfolge (Klick, Tab, Wechsel in die Adresszeile). Skripte lesen
`selectionStart`/`selectionEnd`, schreiben sie oder rufen `setSelectionRange(start, end)` und `select()` auf; das
Fenster setzt danach Cursor und Auswahl. Ein `required`-Feld ohne Wert (leerer Text, nicht gesetzte Checkbox oder
Radiogruppe, `select` mit leerer Option) verhindert das Absenden; das erste solche Feld bekommt den Fokus.

Tests: `nexus-js/tests/dom.rs::a_focus_change_fires_blur_focusout_focusin_and_focus_in_order` und
`::selection_start_and_end_read_and_write_the_selection`; `nexus-engine/tests/form.rs`
(`a_required_field_without_a_value_stops_the_submission`,
`disabled_or_readonly_required_fields_count_as_valid`). Probe: `corpus/probe/forms-events.html` (Zähler, Protokoll,
Pflichtfeld).

Im Fenster tat zuerst keine Taste etwas. Zwei Fehler: `caret_at` blieb auf dem letzten Zeichen stehen, sodass der
letzte Buchstabe nie markierbar war (behoben in `d8dba83`, Test
`tests/edit.rs::a_click_past_the_text_puts_the_caret_after_the_last_character`). Und `page_key` gab das Gegenteil der
Seite zurück: ohne `preventDefault` meldete es die Taste als von der Seite verbraucht, deshalb erreichten Tippen, Tab
und Enter nie die Standardaktion (behoben in `5244dc7`). `NEXUS_KEY_LOG=1` schreibt den Tastenweg auf die Konsole.
Mit zugestellten Tastendrücken geprüft: Tab setzt den Fokus ins Feld, `a` und `b` werden eingefügt (`nexusab`).

Windows-Abnahme (Nutzer, 2026-12-12): passt. Gesehen: Tippen mit `input`, letzter Buchstabe markierbar, Tab zwischen
den Feldern, `required` stoppt das Senden und setzt den Fokus, Enter sendet.

Praxistest (Nutzer, 2026-12-12): `https://de.wikipedia.org/` geladen, `Rust` in die Seitensuche getippt, Enter öffnet
`https://de.wikipedia.org/wiki/Rust`. Titelleiste: RAM 117,6 MB, Bild 16,2 ms, erstes Bild 1181 ms, Netz 171 ms.

Grenzen (M13.3): `required` zeigt keine Meldung (nur Fokus), kein `invalid`-Event; `selectionStart/End` zählen Bytes,
keine UTF-16-Einheiten; kein `selectionDirection`; `focus()`/`blur()` als Methoden fehlen; `keypress` kommt nur für
Zeichen und Enter.

Grenzen (M13.1): keine Textauswahl (`::selection` bleibt ohne Bild), kein Kopieren/Einfügen in Seitenfelder, kein
Tab-Fokus, kein Absenden; das Aussehen der Liste ist nachgebaut und liegt in Dokumentkoordinaten (scrollt mit);
`input type=number` nimmt beliebigen Text; ein `keydown`-Handler der Seite sieht das Tippen nicht.

## M14 (Schrift und Text)

Neu (2026-12-12): `@font-face` mit Familie, Quellen samt `format()`, Gewicht, Kursiv, `unicode-range` und
`font-display`. Beim Laden holt die Seite eine lesbare Quelle je Regel (TTF/OTF, WOFF und WOFF2; die Web-Formate werden mit
`wuff` entpackt), beim Layout meldet sie die Datei in der Schriftdatenbank an. Eine Seitenfamilie geht der Systemschnitt vor; fehlt die
Datei oder ist sie unlesbar, zeichnet der Rückfall. `unicode-range` begrenzt, welche Zeichen eine Seiten-Schrift
zeichnet: die übrigen Schnitte der Familie und danach die Systemschnitte zeichnen den Rest (Probe: die
Kleinbuchstaben-Zeile des Roboto-Subsets erscheint in Georgia). Seiten aus Dateien lesen ihre eigenen Ressourcen
(`FileLoader`).

Tests: `nexus-css/tests/stylesheet.rs::font_face_rules_carry_family_sources_and_descriptors`,
`nexus-text/tests/fonts.rs::a_page_face_is_used_for_its_family_and_falls_back_when_missing`,
`nexus-engine/tests/fonts.rs` (Anmelden beim Layout, fehlende Datei, neue Fonts-Instanz, unbekanntes Format).
Probe: `corpus/probe/font-face.html` (Test-Schrift `corpus/probe/fonts/page-face.ttf`, Roboto-Teilmenge als WOFF2 in
`corpus/probe/fonts/roboto-subset.woff2`).

Text: `tab-size` (Zahl, höchstens 1000) setzt den Tabulator-Stopp; 0 lässt den Sprung weg
(`corpus/probe/tabs.html`). `word-break: break-all` bricht an jeder Zeichengrenze, sodass ein langes Wort im Kasten
bleibt; `overflow-wrap: break-word` schiebt das Wort erst auf die nächste Zeile und bricht es nur, wenn es allein
breiter als die Zeile ist, `overflow-wrap: anywhere` bricht wie `break-all` (`corpus/probe/wrap.html`). `quotes` setzt die Zeichen für
`content: open-quote`/`close-quote` an `<q>` (`corpus/probe/quotes.html`). `line-clamp`/`-webkit-line-clamp` kürzt
einen Block nach n Zeilen mit „…“ (`corpus/probe/clamp.html`), `text-wrap: balance` verteilt die Zeilen kurzer
Blöcke gleichmäßig (`corpus/probe/balance.html`), `text-decoration-color` färbt die Linie allein, `text-decoration-style` zeichnet sie
`solid`/`double`/`dotted`/`dashed`/`wavy`, `text-decoration-thickness` und `text-underline-offset` setzen Dicke und
Lage (`corpus/probe/deco.html`).

Text (2026-12-13): `hyphens: manual` bricht an weichen Trennzeichen (U+00AD) und zeichnet am Zeilenende einen
Bindestrich; `hyphens: none` bricht dort nicht, `auto` wirkt wie `manual` (kein Wörterbuch) (`corpus/probe/hyphens.html`).
`columns`/`column-count`/`column-width` verteilen Blockkinder und die Zeilen eines Inline-Absatzes auf Spalten mit
`column-gap` (`columns.html`). `counter-reset`, `counter-increment`, `counter-set` und `content: counter(name, style)`
zählen in Baumreihenfolge; `decimal`, `decimal-leading-zero`, `lower/upper-alpha` und `lower/upper-roman`
(`counters.html`). `font-variant-caps`/`-ligatures`/`-numeric`, die Kurzschrift `font-variant` und
`font-feature-settings` reichen OpenType-Merkmale an die Formung weiter; sichtbar bei `frac` (`features.html`).
`word-wrap` ist ein Alias von `overflow-wrap`; `text-wrap: nowrap` verhindert Umbrüche; die Kurzschrift
`text-decoration` setzt Linie, Stil, Farbe und Dicke.

Grenzen (M14, Stand jetzt): Schriften laden beim Seitenaufbau, nicht nebenher; eine Datei je Familie/Gewicht;
`font-display` ohne Wirkung (die Schrift liegt vor dem ersten Bild vor); eine geladene Schriftdatei bleibt bis zum
Beenden im Speicher (einmal je Datei);
`tab-size` nur als Zahl, nicht als Länge; `word-break: keep-all` wirkt wie `normal` bei lateinischer Schrift;
verschachtelte Zitate nehmen immer das erste Zeichenpaar; `text-wrap: pretty` wirkt wie `wrap`; `hyphens: auto` hat
kein Wörterbuch, und der Bindestrich nutzt die Schrift des Blocks statt die am Bruchpunkt; `columns` kennt kein
`column-rule`, `column-span` oder `column-fill`; ein Absatz wird zwischen seinen Zeilen getrennt, ein Kind mit
Rahmen, Hintergrund, Innenabstand, fester Höhe oder atomarem Inhalt bleibt ganz, und schwebende Boxen in
Inline-Spalten bleiben in Spalte eins; `orphans`/`widows` fehlen, sodass eine einzelne Absatzzeile am Spaltenende
stehen kann; `counters()` und `reversed()` fehlen, und Kinder, die denselben Zähler
erhöhen, teilen ihn (kein eigener Bereich je Element); `font-variant: small-caps` wirkt nur, wenn die Schrift `smcp`
hat (keine Ersatz-Kapitälchen), und `font-variant-east-asian`/`-position` werden nicht gelesen.

Nachbesserung (2026-12-13): Spalten werden wie in Blink ausgeglichen (gleicher Anteil, nur so weit erhöht, bis alles
passt); Außenabstände der Kinder fallen zusammen und entfallen am Spaltenumbruch. `@font-face`-Schriften gelten nur
für ihre Seite und sind nur unter ihrem CSS-Namen erreichbar. Seiten ohne Web-Schrift rufen kein leeres `prefetch`
mehr auf. Windows-Abnahme von M14: **offen**.

## Klick und Tempo (2026-12-13)

Windows-Abnahme (Nutzer): `corpus/probe/columns.html` passt. Seit M12.1 brauchte jeder Link zwei Klicks (der erste
setzte nur den Fokus); jetzt bekommen beim Klick nur Links und Bedienelemente den Fokus (`Page::click_focus`), und
ein Link wird sofort verfolgt. Im Fenster mit Testseiten geprüft.

Ausgangswerte für M17 (Release-Fenster, vor dem Klick-Fix): „Deutschland“ (35k Knoten) je Durchlauf Stile ~350 ms,
Box-Baum ~116 ms, Layout ~27 ms; Skript ändert beim Laden etwas: ~540 ms; Bilder kommen nach: ~150 ms; Mausrad-Schritt
~19 ms; Mausbewegung ~7 ms. „Rust“-Artikel: Neuaufbau nach Skript ~120 ms, Mausrad-Schritt ~12 ms.

## M17.1: Bloom-Filter über die Vorfahren (2026-12-13)

Gemessen auf „Deutschland“ (35k Knoten, 1515 Regeln), `nexus-shot` im Release, Windows, je drei Läufe im Wechsel.

Vorher gingen von ~380 ms Stilzeit ~330 ms ins Selektor-Matching (Messzeilen nur vorübergehend eingebaut): je Durchlauf
~1,2 Mio. geprüfte Regeln, davon ~550.000 erst beim Hochlaufen der Vorfahren verworfen, ~40.000 Treffer. `compute`
~60 ms, Präsentationshinweise ~5 ms, Regelindex bauen < 1 ms.

Jetzt merkt jedes Element die ids, Klassen und Tags seiner Kette in 512 Bit (`nexus-css/src/bloom.rs`); eine Regel, deren
verlangter Vorfahr fehlt, wird ohne Hochlaufen verworfen.

| „Deutschland“ | vorher | nachher |
|---|---|---|
| `style_ms` | 338–353 ms | 113–117 ms |
| `first_paint_ms` | 1210–1277 ms | 715–750 ms |
| `ram_mb` | ~73 | ~73 |

Box-, Zeilen-, Item- und Glyphenzahl sind gleich; 27 lokale Seiten (Korpus und Proben) malen pixelgleich.
Offen in M17: Box-Baum ~120 ms, inkrementelles Restyle/Layout nach Skript, geteilte Stile von Geschwistern.

### M17.2: Skript-Änderungen ohne Wirkung lösen kein Restyle mehr aus

`after_script` stylt, legt aus und malt neu, sobald ein Skript das Dokument „verändert“ hat. Vorher zählte jedes
`setAttribute`, `appendChild`, `textContent =` usw. dafür, auch auf losgelösten Knoten (Fragmente vor dem Einhängen) und mit
dem schon vorhandenen Wert. Jetzt markiert nur noch eine Änderung im lebenden Baum die Seite als schmutzig
(`bridge.rs: live`, `dirty_if`); Tests in `nexus-js/tests/dom.rs`. Nicht erfasst: `innerHTML`, `classList`, `style` und die
Attribut-Setter (`id =`, `src =` …) markieren weiter jedes Mal.
Messung in „Deutschland“ im echten Fenster steht aus (hier kein Netz/Fenster): Windows-Prüfung mit `NEXUS_PROF` nötig.
Offen: ein Pass je Frame statt je Skriptereignis, Box-Baum ~120 ms.

## M17 Messung nach M16 (Release, Cloud-Maschine, Median aus 2–3 Läufen)

| Seite | first_paint_ms | js_ms | style_ms | box_ms | layout_ms | raster_ms |
|---|---:|---:|---:|---:|---:|---:|
| mdn | 140 | 26 | 45 | 20 | 6 | 22 |
| wikipedia | 154–178 | 27 | 30–33 | 20 | 8–9 | 15 |
| news | 153–181 | 28 | 25–37 | 6 | 3 | 16–19 |
| hackernews (ohne Skript) | 19 | 0 | – | – | – | – |

`js_ms` ist fast nur Start des Skript-Realms (~29 ms): Boa parst/wertet ~62 KB Prelude aus (compat.js 16 ms, observers.js 6,5 ms,
net.js 2 ms, prelude_dom.js 1,5 ms, Rest <3 ms). Hebel: selten gebrauchte Teile (Intl, Base64, Observer, net) lazy laden.
