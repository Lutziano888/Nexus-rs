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
