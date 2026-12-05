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
