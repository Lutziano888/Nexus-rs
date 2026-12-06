# Nexus M4: Zeichnen – Display-Liste, Rasterung, HiDPI, Scrollen – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Nexus zeichnet Seiten. Aus dem gelegten Box-Baum entsteht eine Display-Liste (Hintergründe, Rahmen mit `border-radius`, Text, Textdekoration, Deckkraft-Gruppen). tiny-skia und ein Glyphen-Cache auf swash-Basis rastern sie mit HiDPI-Skalierung, Scrollen verschiebt nur das Bild und rechnet kein Layout neu. `nexus-shot` schreibt PNGs, das Fenster zeigt die Seite. Ein Blog-Artikel des Korpus sieht neben Chrome erkennbar richtig aus; RAM unter 80 MB, erstes Bild unter 300 ms, unter 16 ms pro Scroll-Bild.

**Architecture:** `nexus-text` bekommt Umrisse in der Testschrift und einen Glyphen-Cache (swash rastert A8-Masken mit Viertelpixel-Versatz, LRU mit Byte-Budget). Das neue Crate `nexus-paint` enthält die Display-Liste (CSS-px, Dokument-Koordinaten), den Aufbau aus `BoxTree` (iterativ, vereinfachte Malreihenfolge nach CSS 2.1 Anhang E) und den Rasterizer, der in ein beliebiges waagrechtes Band einer Pixmap zeichnet; `Frame` scrollt, indem es Zeilen verschiebt und nur das freigelegte Band neu rastert. `nexus-engine` verbindet Laden, Layout, Display-Liste und Größenänderung; `nexus-shot` und das Fenster nutzen das.

**Tech Stack:** Rust 1.95, Edition 2024 · tiny-skia 0.12.0 · swash 0.2.10 (zieht skrifa ≤ 0.44, read-fonts, font-types, zeno 0.3, yazi 0.2) · winit 0.30.13 · softbuffer 0.4.8 · nexus-dom, nexus-css, nexus-text, nexus-layout (M1–M3)

**Spec:** `docs/superpowers/specs/2026-12-04-nexus-engine-design.md`

**Umfang:** Meilenstein M4 („Display-Liste, tiny-skia, Glyphen-Cache, Hintergründe, Rahmen, `border-radius`, Textdekoration, HiDPI, Scrollen“, Ziel „Blog-Seite sieht gut aus“). Dazu, weil der Blog sonst falsch aussieht: `opacity` (tachyons `o-60` an 404 Datumszellen), `visibility`, positionierte Boxen zuletzt gemalt, ein Blog-Artikel als Korpus-Seite und das Vergleichsskript aus Spec §6. Nicht in M4: Bilder (M6); `overflow`-Clipping, `z-index`-Reihenfolge, `position: fixed` am Viewport (M7); Flex/Grid/Tabellen-Layout (M7–M9); Web-Fonts; Formular-Optik; LCD-Subpixel-Text; `box-shadow`, `outline`, Hintergrundbilder und Verläufe (werden nicht geparst).

## Global Constraints

- Windows 11, Rust 1.95 stable, Edition 2024. Build ohne CMake und NASM. Nur stabile Crate-Versionen.
- Neue Abhängigkeiten genau so: `tiny-skia = "0.12.0"` (Standard-Features `std`, `simd`, `png-format`; bringt png 0.18), `swash = "0.2.10"` (Standard-Features `std`, `scale`, `render`). swash ist ein zweiter Schrift-Parser neben ttf-parser (über skrifa/read-fonts); die Spec hat swash gewählt, die Mehrkosten an Binärgröße werden in `BASELINE.md` notiert.
- **Downloads nur mit Erlaubnis:** Vor dem ersten cargo-Befehl, der Crates holt (Task 1, Schritt 0), den Nutzer fragen und die Crates nennen: tiny-skia 0.12.0, tiny-skia-path 0.12.0, swash 0.2.10, skrifa, read-fonts, font-types, zeno, yazi sowie deren Abhängigkeiten, die noch nicht im Cargo-Cache liegen. Ebenso vor `corpus/fetch.ps1 -Only blog-post` (Task 12, eine Seite von blog.rust-lang.org).
- `[profile.dev.package.*] opt-level = 2` für `tiny-skia`, `tiny-skia-path`, `swash`, `skrifa`, `read-fonts`, `zeno` (Tests rastern viel).
- **Commits:** direkt auf `main`, nie pushen. Pro Task nur die Dateien dieses Tasks mit Pfad hinzufügen (`git add <pfade>`), nie `git add -A`: andere Sitzungen arbeiten im selben Checkout. Nie stash, reset oder Branch wechseln.
- Kein rustfmt; Handstil mit ~120 Spalten. Zeilenenden je Datei beibehalten (`git ls-files --eol`; z. B. sind `tree.rs`, `inline.rs`, `dump.rs`, `cascade.rs` CRLF). Neue Dateien LF.
- Kein rekursiver Abstieg über Box-Baum oder Display-Liste in `nexus-paint`: Arbeitsstapel wie beim Box-Aufbau (M3). Tiefe Verschachtelung wird auf Threads mit 1 MB Stack getestet.
- Eine kaputte Seite führt nie zu Panic, NaN, Endlosschleife oder unbegrenztem Speicher. Koordinaten in der Display-Liste sind endlich und auf ±33 554 428 CSS-px begrenzt (`clamp_len` wie im Layout); Geräte-Koordinaten bleiben im `i32`-Bereich.
- Speichergrenzen: Glyphen-Cache 4 MiB (`DEFAULT_GLYPH_BUDGET`), Glyphen über 512 Geräte-px werden nie als Maske gespeichert, höchstens 8 Deckkraft-Ebenen gleichzeitig, `Frame` hält nur eine Pixmap in Fenstergröße.
- Tests hängen nicht von installierten Schriften ab (Testschrift mit Kästchen-Umrissen). Nur `#[cfg(windows)]`-Tests nutzen Systemschriften.
- Keine Debug-Ausgaben auf stdout in Bibliotheks-Crates.
- Layout bleibt in CSS-px (Spec §5.4); der Skalierungsfaktor wirkt erst im Rasterizer.
- Budgets (Spec §6, Release, 1280 × 800, Skalierung 1): RAM unter 80 MB, erstes Bild unter 300 ms, kein Layout beim Scrollen, unter 16 ms pro Bild.
- Jeder Task, der ändert, was `nexus-layout` erzeugt, endet mit `cargo test --workspace` grün und `powershell -File corpus/probe/compare.ps1` weiter bei `within 1px: 52 of 53`.

## Review Focus

1. **Extreme Geometrie und Schriftgrößen:** NaN-, ∞- und 1e30-Rechtecke, `border-radius: 1e30px`, `border-width: 1e6px`, `font-size: 10000px`, Pixmap 0 × 0, Skalierung 0/NaN. Kein Panic, kein riesiger Speicher, endliche Laufzeit. Getestet in Task 2 (`degenerate_requests`), Task 3 (`invalid_items_draw_nothing`), Task 4 (`huge_glyphs_use_paths`).
2. **Tiefe Verschachtelung:** 5000 verschachtelte `<div>` mit Rahmen und `opacity`, 600 verschachtelte Inline-Blöcke, 5000 verschachtelte unterstrichene `<span>`. Kein Stack-Overflow, Ebenen bleiben ≤ 8. Getestet in Task 4 (`nested_opacity_is_capped`), Task 6 (`deep_nesting_on_small_stack`), Task 7 (`deep_decorations_on_small_stack`).
3. **Glyphen-Cache unter Last:** Tausende verschiedene (Größe, Glyphe, Versatz)-Anfragen halten das Budget ein; zuletzt benutzte Glyphen bleiben. Getestet in Task 2 (`cache_stays_within_budget`).
4. **Scrollen ist reine Verschiebung:** Bild nach Verschieben + Band ist gleich einem vollen Neuzeichnen, bei Skalierung 1, 1,5 und 2, nach unten und oben. Getestet in Task 5 (`shifted_frames_match_full_frames`).
5. **Nicht ganzzahlige Skalierung:** Bei 1,25 und 1,5 entstehen zwischen angrenzenden Flächen weder Lücken noch doppelt gemalte Kanten. Getestet in Task 3 (`adjacent_rects_have_no_seam`).

## Entscheidungen des Planers (gelten für alle Tasks)

- **Zielseite für „sieht gut aus“:** `corpus/blog` ist die Index-Seite von blog.rust-lang.org: 417 Tabellenzeilen und eine Flex-Navigation. Tabellen bleiben bis M7, Flex bis M8 Blöcke, also stünde dort jedes Datum über seinem Titel, egal wie gut gezeichnet wird. Spec §6 verlangt für die Kategorie „ein schlichter Blog-Artikel“, und §9 überlässt die Seitenwahl dem Builder. Task 12 holt deshalb (nach Erlaubnis) den Artikel `https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/` als `corpus/blog-post`. An ihm wird „sieht gut aus“ beurteilt. Die Index-Seite bleibt im Korpus und bekommt Vergleichsbilder; dort zählen Farben, Text, Rahmen und Dekorationen, die Tabellen- und Flex-Stapelung ist eine bekannte Lücke.
- **Glyphen:** swash rastert Graustufen-Masken (A8) mit Hinting (`hint(true)`; bei TrueType-Schriften im „smooth“-Modus praktisch nur senkrecht) und waagrechtem Versatz in Viertel-Geräte-px; die Grundlinie wird auf ganze Geräte-px gerundet. Kein LCD-Subpixel-Text und keine Gamma- oder Kontrastanpassung. Chrome zeichnet headless mit ClearType (farbige Säume, gemessen); die Abweichung ist gewollt.
- **Farbglyphen** (Emoji): Quellen in dieser Reihenfolge: `ColorOutline(0)`, `ColorBitmap(BestFit)`, `Outline`. Im Cache liegt vormultipliziertes RGBA, die Textfarbe wird dabei ignoriert.
- **Große Glyphen:** Über 512 Geräte-px gibt es keine Maske. Der Umriss wird als Pfad mit tiny-skia gefüllt, auf das Band beschnitten und nicht gespeichert.
- **Malreihenfolge** (vereinfachter Anhang E): Leinwand; dann Hintergrund und Rahmen aller Block-Boxen in Baumreihenfolge; dann Inline-Inhalt in Baumreihenfolge, pro Zeile die Fragmente: Inline-Box-Hintergrund und -Rahmen, Unter-/Überstreichung, Text, Durchstreichung, atomare Inline-Boxen und Floats jeweils als Ganzes (mit allen eigenen Phasen); zuletzt positionierte Boxen (`position` ≠ static) und Boxen mit `opacity` < 1 in Baumreihenfolge, jeweils als Ganzes. Boxen mit `opacity` < 1 oder mit positioniertem `z-index` ≠ auto sind Stapelkontexte: Ihre positionierten Nachfahren werden in ihnen gemalt. Positionierte Boxen mit `z-index: auto` geben ihre positionierten Nachfahren an den umgebenden Kontext weiter, direkt nach sich selbst. Die `z-index`-Reihenfolge kommt mit M7.
- **Leinwand:** Hintergrund des Wurzelelements, sonst der von `body`; die abgebende Box malt ihn dann nicht noch einmal. Ohne beide ist die Leinwand transparent und der Rasterizer legt Weiß darunter.
- **Hintergründe:** nur `background-color`, Malbereich = Border-Box (mit Radius beschnitten).
- **`border-radius`:** Prozent gegen Breite (rx) bzw. Höhe (ry) der Border-Box. Überlappung nach CSS Backgrounds 3 §5.5: f = min(1, B/(rx₁+rx₂), H/(ry₁+ry₂)) über alle vier Seiten, alle Radien × f. Innere Radien = max(0, r − Rahmenbreite) je Achse.
- **Einrasten:** Rechteckkanten werden in Geräte-px gerundet (`floor(v·s + 0.5)`), Rahmenbreiten auf `max(1, round(w·s))` Geräte-px. Das Layout bleibt in CSS-px: Bei Skalierung ≠ 1 rundet Chrome Schriftmetriken und Rahmenbreiten in Geräte-px (gemessen: Times 16 bei 2× hat eine 37 statt 36 Geräte-px hohe Zeile, `border: 0.5px` bleibt 1 Geräte-px), Nexus nicht. Kleine Abweichungen bei HiDPI sind hingenommen. Die Referenzbilder entstehen bei Skalierung 1 (Spec §6).
- **Rahmenstile** nach den gemessenen Chrome-Regeln (siehe Referenzwerte): `double` als zwei Bänder `floor((w+1)/3)`; `groove`/`ridge` als zwei Hälften (außen `floor(w/2)`); `inset`/`outset` mit Blinks `dark`/`light`; `dashed`/`dotted` entlang der Seitenmitte, Strichzahl angepasst. Verschiedenfarbige Seiten treffen sich auf der Ecken-Diagonale. Bei Radius > 0 und verschiedenen Seiten wird jede Seite durch eine Bandmaske beschnitten. Das ist selten und darf langsam sein.
- **Textdekoration:** Linien kommen vom deklarierenden Element und gehen an seine Nachfahren im Fluss: Block-Kinder, Inline-Boxen, Text. Atomare Inline-Boxen, Floats, absolut positionierte Boxen und Außen-Marker bekommen sie nicht. Die Farbe ist das `color` des deklarierenden Elements (kein `text-decoration-color` geparst), der Stil immer durchgezogen. Lage und Dicke berechnet jeder Text aus seiner eigenen Schrift (Regeln unter „Chrome-Referenzwerte“).
- **`opacity`:** Block-, atomare und positionierte Boxen werden als Gruppe in eine Ebene gemalt und mit Alpha zusammengesetzt; `opacity: 0` malt nichts. Bei Inline-Boxen wird Alpha in die Farben ihrer Fragmente und ihres Texts multipliziert (Näherung). Ab Ebenentiefe 8 bekommt eine Gruppe keine eigene Ebene mehr, ihr Alpha wird in die Farben multipliziert.
- **`visibility: hidden/collapse`:** Die Box malt weder Hintergrund noch Rahmen noch eigenen Text. Nachfahren mit `visible` malen weiter.
- **RTL:** Innerhalb eines RTL-Laufs (Ausschnitt in einem Fragment) stehen die Glyphen in sichtbarer Reihenfolge, also umgekehrt zur logischen. Die Läufe selbst bleiben in logischer Reihenfolge (M3 ordnet nicht um).
- **Ersetzte Elemente** (Bilder bis M6, SVG, Formularfelder) zeigen nur Hintergrund und Rahmen ihrer Box.
- **Scrollen:** nur senkrecht. Die Position wird auf ganze Geräte-px gerundet. Mausrad 100 CSS-px pro Raste, Pfeiltasten 40 px, Bild-auf/ab und Leertaste 87,5 % der Fensterhöhe (Chrome), Pos1/Ende. Bereich: `0 ..= max(0, Inhaltshöhe − Fensterhöhe)`, Inhaltshöhe = `DisplayList::extent`. `position: fixed` scrollt bis M7 mit.
- **Fenstergröße:** Ändert sich die CSS-Breite (Fensterbreite / Skalierung), werden Stile neu berechnet (`@media`, `vw`) und Layout und Display-Liste neu gebaut. Ändert sich nur die Höhe, gibt es kein neues Layout (Spec §5.1); `vh` bleibt bis zur nächsten Breitenänderung beim alten Wert. `media`-Attribute von `<link>` und `@import` gelten weiter so, wie sie beim Laden ausgewertet wurden.

## Chrome-Referenzwerte (Chrome 158.0.8127.108 headless, Windows 11, offline, helles Schema, gemessen am 2026-12-06)

B = Grundlinie (Oberkante + gerundeter Ascent), C = Oberkante des Inhaltsbereichs = B − round(Ascent), Zeilen in Pixeln.

| Fall | Skalierung 1 | Skalierung 2 (Geräte-px) |
|---|---|---|
| Unterstreichung Times 16 · Arial 16 · Arial 12 · Consolas 13 | Zeile B+1, 1 px | Times 16: ab B+2, 3 px |
| Unterstreichung Arial 20 · Arial 24 · Times 32 | B+1, 2 px · B+2, 2 px · B+2, 3 px | Times 32: 6 px |
| Durchstreichung Times 16, Arial 16 · Times 32 | Zeile B−5, 1 px · B−11 bis B−9 | Times 16: C+18 bis C+20 |
| Überstreichung Times 16, Arial 16 · Times 32 | Zeile C−1 · C−3 bis C−1 | Times 16: C−3 bis C−1 |
| `double` 4 px | 1 px Linie, 2 px Lücke, 1 px Linie | |
| `dashed` 1 px, Seite 42 px | 9 Striche à 3 px, Lücken ≈ 1,9 px (geglättete Kanten) | |
| `dotted` 2 px, Seite 44 px | 12 Quadrate 2 × 2 | |
| `inset`/`outset`/`groove`/`ridge`, `#808080`, 4 px | dunkel 44, hell 212; inset: oben und links dunkel; outset umgekehrt; groove: äußere Hälfte wie inset, innere wie outset; ridge umgekehrt | gleich |
| dieselben mit `#000` | dunkel 84, hell 168 | gleich |
| `border-color: red green blue orange`, 3 px | Ecken diagonal geteilt, Mischpixel auf der Diagonale | |
| Rechteck bei (10, 280), 30,4 × 10,6 | Pixel x 10–39, y 280–290 | x 20–80, y 560–580 |
| Rechteck bei (60,5, 280,5), 20 × 10 | Pixel x 61–80, y 281–290 | x 121–160 |
| `border: 0.5px solid` | 1 px | 1 Geräte-px |
| Text Times 16 | ClearType: farbige Säume, gehintete Stämme | |

Abgeleitete Regeln (Blink, alles in Geräte-px mit fs = font-size × s, B, C, A = gerundeter Ascent × s):
- Dicke T = max(1, fs/10); gemalte Dicke t = max(1, floor(T)).
- Unterstreichung ab B + max(1, ceil(T/2)); Überstreichung ab C − t; Durchstreichung ab round(C + 2A/3 − T/2); jeweils t Zeilen hoch.
- `dark(c)` = round(c · max(0, (v − 0.33)/v)), `light(c)` = round(c · min(1, v + 0.33)/v) je Kanal, v = max(r, g, b)/255; für Schwarz (v = 0) dark = (84, 84, 84), light = (168, 168, 168). `inset`: oben und links dark, unten und rechts light; `outset` umgekehrt.
- `dashed`: Strich d = w · (w ≥ 3 ? 2 : 3), Lücke g = w · (w ≥ 3 ? 1 : 2); `dotted`: d = g = w, ab w ≥ 3 runde Punkte. Anzahl n = max(1, round((L + g)/(d + g))), Lücke angepasst g' = (L − n·d)/(n − 1), erster und letzter Strich an den Ecken (L = Länge der Außenkante der Seite).

Screenshot-Regeln für Chrome 158 (gemessen):
- `--blink-settings=scriptEnabled=false` erzeugt mit `--screenshot` **kein Bild**. JS-aus wird deshalb in einer Kopie der Seite nachgebildet: alle `<script>`-Elemente entfernen und die `<noscript>`-Tags auspacken (Inhalt bleibt).
- Ohne `--blink-settings=preferredColorScheme=1` folgt headless dem dunklen Windows-Thema (`prefers-color-scheme: dark`, schwarzer Hintergrund). Nexus wertet immer `light` aus.
- `--headless=new --window-size=1280,800 --screenshot=<png>` liefert genau 1280 × 800 (anders als `--dump-dom`, das 1296,895 brauchte).
- Offline: `"--host-resolver-rules=MAP * ~NOTFOUND"`. So lädt Chrome wie Nexus in M4 keine Web-Fonts und keine Bilder.

## Dateistruktur

```
Cargo.toml                             + tiny-skia, swash, nexus-paint; dev-opt-level für tiny-skia(-path), swash, skrifa, read-fonts, zeno
.gitignore                             (T12) /corpus/shots/, /corpus/*/chrome.html
crates/nexus-text/
  Cargo.toml                           + swash
  src/testfont.rs                      (T1) Kästchen-Umrisse: glyf, loca, maxp 1.0, head.indexToLocFormat
  src/fonts.rs                         (T1) Face merkt Daten und Index; face_data
  src/glyphs.rs                        (T2) GlyphCache, GlyphImage, PathCmd
  src/lib.rs                           Re-Exports
  tests/fonts.rs                       (T1) Umriss- und swash-Tests
  tests/glyphs.rs                      (T2)
crates/nexus-layout/
  src/tree.rs, src/inline.rs, src/dump.rs   (T6) FragKind::Box { ib, start, end }
  tests/inline.rs                      (T6) Kanten der Box-Fragmente
crates/nexus-paint/
  Cargo.toml                           nexus-dom, nexus-css, nexus-text, nexus-layout, tiny-skia
  src/lib.rs                           Re-Exports
  src/list.rs                          (T3) DisplayList, Item, Radii, PlacedGlyph, Deco, dump
  src/raster.rs                        (T3/T4) render(): Culling, Rechtecke, Ebenen, Text, Dekoration
  src/border.rs                        (T3) Rahmen-Geometrie und -Stile
  src/path.rs                          (T3/T4) Pfade: abgerundete Rechtecke, Glyphen-Umrisse
  src/frame.rs                         (T5) Frame: volles Bild, Verschieben + Band, XRGB, PNG
  src/build.rs                         (T6) build_display_list: Boxen, Malreihenfolge, Gruppen
  src/text.rs                          (T7) Text-Items, Dekorationen, Marker
  tests/common/mod.rs tests/raster.rs tests/text_raster.rs tests/frame.rs tests/display.rs tests/text.rs
crates/nexus-engine/
  Cargo.toml                           + nexus-paint
  src/lib.rs                           (T8) open_file, Page::paint/resize/content_height, layout_count, paint_ms
  src/scroll.rs                        (T8) Scroll
  tests/page.rs                        (T8)
apps/nexus-shot/                       (T9) --png, --scale, --scroll, --bench-scroll, Statistik
apps/nexus/                            (T10) Fenster zeichnet die Seite
corpus/probe/paint.html, paint.ps1     (T11) Chrome-Pixelvergleich
corpus/fetch.ps1                       (T12) -Only, Eintrag blog-post
corpus/blog-post/                      (T12) neue Korpus-Seite
corpus/compare/shoot.ps1               (T12) Referenzbilder + Vergleichsseite
corpus/BASELINE.md                     (T12) Abschnitt M4
```

---

### Task 1: Testschrift mit Umrissen, swash, Schriftdaten

**Files:**
- Modify: `Cargo.toml` (Workspace-Abhängigkeit `swash`; `[profile.dev.package.<name>] opt-level = 2` für swash, skrifa, read-fonts, zeno; die Einträge für tiny-skia folgen in Task 3, sonst warnt cargo „did not match any packages“), `crates/nexus-text/Cargo.toml` (swash), `crates/nexus-text/src/testfont.rs`, `crates/nexus-text/src/fonts.rs`
- Test: `crates/nexus-text/tests/fonts.rs`

**Interfaces:**
- Produces: `impl Fonts { pub fn face_data(&self, face: FaceId) -> (&'static [u8], u32) }` (Schriftdatei und Index in der Sammlung, wie geladen); Testschriften mit Umrissen: jede Glyphe außer `.notdef`, U+0020 und U+00A0 ist ein gefülltes Rechteck von x = 100 bis `advance − 100` und y = 0 bis 700 (Font-Einheiten, 1000 pro em). Bei 10 px deckt also jedes Zeichen der Testschrift die Pixel x+1 … x+8 und die 7 Zeilen über der Grundlinie.
- Glyphen-IDs der Testschrift: ASCII `c` → `c − 31` (`' '` = 1, `'a'` = 66), U+00A0–U+00FF → 96–191, U+2022 → 192, U+25AA → 193, U+25E6 → 194. Fallback-Schrift: U+0020 → 1, U+0400–U+04FF → 2–257, U+05D0 → 258, U+05D1 → 259.

- [ ] **Step 0: Erlaubnis für Downloads einholen**

Den Nutzer fragen (siehe Global Constraints), bevor `cargo` die neuen Crates holt. Ohne Erlaubnis hier anhalten.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn glyphs_have_box_outlines() {
    /* rustybuzz::ttf_parser::Face::parse(testfont::test(), 0): outline_glyph('a') → bbox (100, 0, 900, 700);
       fallback(): 'Ж' → (100, 0, 400, 700); ' ', '\u{A0}' und Glyphe 0 → kein Umriss (None) */
}
#[test] fn swash_rasterizes_test_glyph() {
    /* swash::FontRef::from_index(testfont::test(), 0), ScaleContext, size 10, hint(true),
       Render::new(&[Source::Outline]).format(Format::Alpha).render(&mut scaler, 66) →
       placement left 1, top 7, width 8, height 7; alle 56 Werte ≥ 250 */
}
#[test] fn face_data_round_trips() {
    /* statics(): primary(group([Name("Test")], 400)) → face_data == (testfont::test(), 0) (Zeigervergleich der Slices) */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-text --test fonts`
Expected: FAIL (`face_data` fehlt, Umrisse fehlen)

- [ ] **Step 3: `glyf`/`loca` in `testfont.rs`, `face_data` in `fonts.rs`**

`maxp` auf Version 1.0 (32 Bytes, maxPoints 4, maxContours 1, Rest 0), `head.indexToLocFormat` = 1 (lange Offsets), `loca` mit `numGlyphs + 1` Einträgen; leere Glyphen haben Länge 0. Eine Rechteck-Glyphe: `numberOfContours` 1, Bounding-Box, `endPtsOfContours` [3], `instructionLength` 0, vier Flags `0x01`, x- und y-Deltas als i16. Jede Glyphe bekommt ihre eigenen Daten, denn gleiche Offsets ergäben Länge 0. `Face` speichert `data: &'static [u8]` und `index: u32` aus `load`. Danach müssen alle bisherigen Tests in `nexus-text` und `nexus-layout` unverändert grün sein: Metriken und Breiten ändern sich nicht.

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-text -p nexus-layout`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add Cargo.toml Cargo.lock crates/nexus-text/Cargo.toml crates/nexus-text/src/testfont.rs crates/nexus-text/src/fonts.rs crates/nexus-text/tests/fonts.rs
git commit -m "feat(text): box outlines in test fonts, swash, face data"
```

---

### Task 2: Glyphen-Cache

**Files:**
- Create: `crates/nexus-text/src/glyphs.rs`
- Modify: `crates/nexus-text/src/lib.rs`
- Test: `crates/nexus-text/tests/glyphs.rs`

**Interfaces:**
- Consumes: `Fonts::face_data` (Task 1).
- Produces:
  - `pub const DEFAULT_GLYPH_BUDGET: usize = 4 << 20;` · `pub const MAX_MASK_SIZE: f32 = 512.0;`
  - `pub struct GlyphCache` mit `pub fn new(budget_bytes: usize) -> GlyphCache`, `pub fn get(&mut self, fonts: &Fonts, face: FaceId, glyph: u16, size: f32, subpx: u8) -> Option<&GlyphImage>` (`size` in Geräte-px, `subpx` 0–3 = Versatz subpx/4 px), `pub fn outline(&mut self, fonts: &Fonts, face: FaceId, glyph: u16, size: f32, out: &mut Vec<PathCmd>) -> bool`, `pub fn bytes(&self) -> usize`, `pub fn len(&self) -> usize`, `pub fn misses(&self) -> u64`.
  - `pub struct GlyphImage { pub left: i32, pub top: i32, pub width: u32, pub height: u32, pub color: bool, pub data: Vec<u8> }` (`top` = Abstand Grundlinie → Oberkante, nach oben positiv; `data` A8 oder vormultipliziertes RGBA, Zeile für Zeile; leere Glyphe → `width == 0`).
  - `pub enum PathCmd { Move(f32, f32), Line(f32, f32), Quad(f32, f32, f32, f32), Cubic(f32, f32, f32, f32, f32, f32), Close }` (px, Ursprung auf der Grundlinie, y nach unten).

Regeln: Schlüssel = (FaceId, Glyphe, `(size · 64).round() as u32`, subpx). `size` nicht endlich, ≤ 0 oder > `MAX_MASK_SIZE` → `None` (der Rasterizer nimmt dann `outline`). Pro FaceId wird ein `swash::FontRef<'static>` einmal gebaut und wiederverwendet: `FontRef::from_index` erzeugt jedes Mal einen neuen Cache-Schlüssel, ohne Wiederverwendung würde swash die Schrift bei jedem Aufruf neu parsen. Ein `ScaleContext` pro Cache; Hinting an. Leere und nicht rasterbare Glyphen werden als leeres Bild gespeichert, damit sie nicht jedes Bild neu versucht werden. LRU: Jeder Eintrag merkt einen Zähler-Stempel. Liegt `bytes()` nach dem Einfügen über dem Budget, fliegen die ältesten Einträge raus, bis höchstens ¾ des Budgets belegt sind. Gezählt werden die Datenlänge plus 64 Byte pro Eintrag. Ein einzelnes Bild über dem Budget wird zurückgegeben, aber nicht behalten. Vor dem Einlegen prüfen, ob swash Farbbilder schon vormultipliziert liefert; sonst umrechnen.

- [ ] **Step 1: Failing tests schreiben**

```rust
// Helfer: statics() wie in fonts.rs; fn face(f) -> FaceId (primary der Gruppe "Test")
#[test] fn mask_matches_outline() { /* get(…, 66 ('a'), 10.0, 0) → left 1, top 7, 8 × 7, color false, alle Werte ≥ 250 */ }
#[test] fn subpixel_positions() {
    /* subpx 1 → left 1, width 9, Spalte 0 = 191 ± 3, Spalte 8 = 64 ± 3 (jede Zeile);
       nach get(subpx 0) und get(subpx 1): len() == 2 */
}
#[test] fn sizes_are_quantized() { /* 10.0 und 10.004 → ein Eintrag; 10.0 und 10.5 → zwei; zweiter get gleicher Schlüssel → misses() unverändert */ }
#[test] fn cache_stays_within_budget() {
    /* new(16 * 1024); für size in 10..=100, subpx 0..4: get(66) → nach jedem Aufruf bytes() ≤ 16384;
       danach get(66, 100.0, 3) erneut → misses() steigt nicht; get(66, 200.0, 0) (22 400 Byte, über dem Budget) → Some,
       danach bytes() ≤ 16384 */
}
#[test] fn degenerate_requests() {
    /* size 0, -1, NaN, ∞, 513 → None; Glyphe 60000 → Some mit width 0 (oder None), kein Panic;
       ' ' (1) → Some, width 0; subpx 7 → wie 3 */
}
#[test] fn outlines_for_huge_glyphs() {
    /* outline(…, 66, 1000.0, &mut v) == true; Punkte von v: min (100, -700), max (900, 0);
       outline(…, 1, 1000.0) (Leerzeichen) → v leer; size NaN → false */
}
#[cfg(windows)]
#[test] fn system_glyphs() {
    /* Fonts::system(): Times New Roman 16, Glyphe von 'H' (über shape) → Höhe 10–12, top 10–12;
       Segoe UI Emoji, Glyphe von U+1F600, 32 px → color == true, data.len() == width × height × 4 */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-text --test glyphs`
Expected: Kompilierfehler (`GlyphCache` fehlt)

- [ ] **Step 3: `glyphs.rs` implementieren**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-text`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add crates/nexus-text/src/glyphs.rs crates/nexus-text/src/lib.rs crates/nexus-text/tests/glyphs.rs
git commit -m "feat(text): glyph cache with subpixel offsets, color glyphs and byte budget"
```

---

### Task 3: `nexus-paint` – Display-Liste und Rasterung von Flächen und Rahmen

**Files:**
- Create: `crates/nexus-paint/Cargo.toml` (nexus-css, nexus-layout, nexus-text, tiny-skia), `src/lib.rs`, `src/list.rs`, `src/raster.rs`, `src/border.rs`, `src/path.rs`
- Modify: `Cargo.toml` (`nexus-paint`-Pfad, Workspace-Abhängigkeit `tiny-skia`, `[profile.dev.package.<name>] opt-level = 2` für tiny-skia und tiny-skia-path). Der Download von tiny-skia ist durch die Erlaubnis aus Task 1 gedeckt.
- Test: `crates/nexus-paint/tests/common/mod.rs`, `tests/raster.rs`

**Interfaces:**
- Consumes: `nexus_layout::Rect`, `nexus_css::{Rgba, BorderStyle}`, `nexus_text::{Fonts, FaceId, GlyphCache}`, `Fonts::face_name(FaceId) -> &str` (PostScript-Name, gibt es schon; für `dump`).
- Produces (in `list.rs`, alles `pub`):
  - `pub struct DisplayList { pub canvas: Rgba, pub items: Vec<Item>, pub bounds: Vec<Rect>, pub glyphs: Vec<PlacedGlyph>, pub extent: Rect }` (`bounds[i]` = Malbereich von `items[i]` in CSS-px, für das Culling; `extent` = Dokumentgröße, Task 6 füllt sie).
  - `pub enum Item { Rect { rect: Rect, color: Rgba, radii: Radii }, Border { rect: Rect, widths: [f32; 4], styles: [BorderStyle; 4], colors: [Rgba; 4], radii: Radii }, Text { x: f32, y: f32, face: FaceId, size: f32, color: Rgba, glyphs: Range<u32> }, Decoration { kind: Deco, x: f32, width: f32, baseline: f32, ascent: f32, font_size: f32, color: Rgba }, PushOpacity { alpha: f32, end: u32 }, PopOpacity }` (`Text.x/y` = Ursprung auf der Grundlinie; `end` = Index des passenden `PopOpacity`).
  - `#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Radii(pub [[f32; 2]; 4])` (oben links, oben rechts, unten rechts, unten links; je rx, ry).
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct PlacedGlyph { pub id: u16, pub x: f32, pub y: f32 }` (relativ zum Text-Ursprung).
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Deco { Underline, Overline, LineThrough }`.
  - `impl DisplayList { pub fn new() -> DisplayList; pub fn push(&mut self, item: Item); pub fn push_text(&mut self, x: f32, y: f32, face: FaceId, size: f32, color: Rgba, glyphs: &[PlacedGlyph]); pub fn push_opacity(&mut self, alpha: f32) -> usize; pub fn pop_opacity(&mut self, push: usize); pub fn dump(&self, fonts: &Fonts) -> String }`. `push` begrenzt alle Koordinaten mit `clamp_len`, verwirft Flächen und Rahmen mit Breite oder Höhe ≤ 0, vollständig transparente Farben und Text ohne Glyphen und berechnet `bounds`. Text: Glyphen-x ± size, y von Grundlinie − 2·size bis + size. Dekoration: x … x + width, Grundlinie ± font_size. Gruppe: Vereinigung bis `end`.
  - `pub fn render(list: &DisplayList, target: &mut tiny_skia::PixmapMut<'_>, top: i32, scale: f32, fonts: &Fonts, glyphs: &mut GlyphCache) -> RenderStats` (`raster.rs`): zeichnet das Dokument ab Geräte-Zeile `top` in `target` (Zeile 0 von `target` = Dokumentzeile `top`); malt die Leinwand nicht (das macht der Aufrufer, siehe Task 5). `#[derive(Clone, Copy, Debug, Default)] pub struct RenderStats { pub items: u32, pub max_layers: u32 }` (gezeichnete Items, größte Ebenentiefe).
  - `pub fn snap(v: f32, scale: f32) -> i32` = `floor(v·scale + 0.5)`, auf ±2³⁰ begrenzt, nicht endlich → 0.

Dump-Format (eine Zeile pro Item, `{}`-Format, `+ 0.0` gegen −0, Farben `#rrggbbaa`): erste Zeile `canvas #…`; `rect x,y wxh #… [r=…]`; `border x,y wxh <w> <style> <color> [r=…]`, wenn alle vier Seiten gleich sind, sonst `border x,y wxh t,r,b,l s1,s2,s3,s4 c1,c2,c3,c4 [r=…]`; Radien: ` r=10`, wenn alle Ecken gleich und kreisrund sind, sonst ` r=tlx:tly,trx:try,brx:bry,blx:bly`; `text x,y <PostScript-Name> <size> #… [id@x id@x …]` (y-Versatz ≠ 0 als `id@x:y`); `underline|overline|line-through x,baseline w asc=… fs=… #…`; `push <alpha>` und `pop`.

Raster-Regeln für diesen Task:
- Culling: Items, deren `bounds` das Band (`top/scale − 1` … `(top + Höhe)/scale + 1` in CSS-px) nicht schneiden, werden übersprungen; eine Gruppe ohne Schnitt wird bis `end` übersprungen.
- Fläche ohne Radius: Kanten mit `snap`, ohne Glättung gefüllt. Mit Radius: Pfad aus den eingerasteten Kanten, Ecken als Kubiken (κ = 0,5523), geglättet.
- Rahmen: Außenkante eingerastet; Seitenbreite `max(1, round(w·s))` Geräte-px, 0 bei `none`/`hidden` oder w ≤ 0; die Innenkante wird nicht kleiner als 0. Schneller Weg, wenn alle sichtbaren Seiten `solid` und gleichfarbig sind: Ring aus Außen- und Innenpfad, gerade-ungerade gefüllt. Sonst je Seite das Trapez zwischen Außen- und Innenkante (Ecken auf der Diagonale), Stile wie unter „Entscheidungen“; `double`, `groove`, `ridge` als zwei Teil-Rahmen mit angepassten Breiten, Radien und Farben.

- [ ] **Step 1: Test-Helfer und failing tests schreiben**

`tests/common/mod.rs` (`#![allow(dead_code)]`): `pub fn fonts() -> Fonts` (Testschriften wie in M3); `pub fn draw(list: &DisplayList, w: u32, h: u32, top: i32, scale: f32) -> Pixmap` (Pixmap weiß füllen, `render` mit frischem `GlyphCache::new(DEFAULT_GLYPH_BUDGET)`); `pub fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4]` (RGBA); `pub fn rect(x, y, w, h) -> Rect`; `pub const BLACK`, `RED`, … als `Rgba`.

```rust
#[test] fn rect_edges_snap_to_device_pixels() {
    /* Rect (10, 280) 30.4 × 10.6 schwarz, Pixmap 100 × 300, Skalierung 1: (10,280) und (39,290) schwarz, (40,284) und (20,291) weiß;
       Rect (60.5, 280.5) 20 × 10: (60,285) weiß, (61,285) und (80,285) schwarz, (81,285) weiß, (70,280) weiß, (70,281) schwarz;
       Skalierung 2, Pixmap 200 × 600: erstes Rechteck x 20–80 und y 560–580 schwarz, (81,570) und (50,581) weiß */
}
#[test] fn adjacent_rects_have_no_seam() {
    /* Skalierung 1.25 und 1.5: Rechtecke [0, 10.3) und [10.3, 20) × 10 hoch, Farbe (0,0,0,128):
       jede Spalte 0 … snap(20) − 1 hat in Zeile 2 denselben Wert (127 oder 128), keine weiße und keine dunklere Spalte */
}
#[test] fn rounded_rect_corners() {
    /* 40 × 40, r=10, schwarz: (0,0) und (1,1) weiß, (3,3) R < 55, (20,20) schwarz, (0,20) schwarz;
       60 × 40 mit Radii 30:20 überall: (0,0) und (5,3) weiß, (30,20) schwarz */
}
#[test] fn solid_border_ring() { /* 22 × 22, w 1 solid schwarz: (0,0), (21,21), (10,0) schwarz; (1,1), (10,10) weiß */ }
#[test] fn double_border_bands() { /* 48 × 28, w 4 double: Spalte 20, Zeilen 0..4 → schwarz, weiß, weiß, schwarz */ }
#[test] fn dashed_and_dotted_sides() {
    /* dashed w 1, Breite 42: Zeile 0 hat 9 Läufe mit R < 128; dotted w 2, Breite 44: Zeile 0 hat 12 Läufe, jeder 2 px breit */
}
#[test] fn three_d_border_colors() {
    /* #808080 w 4: inset oben/links 44, unten/rechts 212; outset umgekehrt;
       groove oben: Zeile 0 = 44, Zeile 3 = 212; ridge oben: Zeile 0 = 212, Zeile 3 = 44;
       #000 inset: oben 84, unten 168 (je ± 1) */
}
#[test] fn side_colors_meet_diagonally() {
    /* w 3, oben rot, links orange (255,165,0), 50 × 26: (2,0) rot, (0,2) orange, (1,1) gemischt (G zwischen 30 und 140) */
}
#[test] fn rounded_border_ring() { /* 48 × 48, w 4 solid, r=12: (0,0) weiß, (24,1) schwarz, (24,10) weiß, (1,24) schwarz */ }
#[test] fn items_outside_band_are_culled() {
    /* 1000 Rechtecke 10 hoch untereinander bei y = 0, 20, 40 …; Band 100 × 50 ab top 10000 → stats.items ≤ 4 */
}
#[test] fn invalid_items_draw_nothing() {
    /* NaN-Rechteck, Breite ∞ → nichts gemalt, kein Panic; 1e30 × 1e30 ab (-1e30, -1e30) → ganzes Band gefüllt;
       Radius 1e30 → Ellipse, kein Panic; Rahmenbreite 1e6 → kein Panic; Pixmap 1 × 1; Skalierung 0 und NaN → nichts gemalt */
}
#[test] fn dump_format() {
    /* push Rect (0,0,10,5) rot → "canvas #00000000\nrect 0,0 10x5 #ff0000ff"; Radien [[10,10];4] → " r=10";
       Border gleichförmig 1 solid schwarz → "border 0,0 22x22 1 solid #000000ff" */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-paint --test raster`
Expected: Kompilierfehler (Crate fehlt)

- [ ] **Step 3: `list.rs`, `path.rs`, `border.rs`, `raster.rs` implementieren (Text und Gruppen folgen in Task 4; `render` überspringt sie hier)**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-paint`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add Cargo.toml Cargo.lock crates/nexus-paint
git commit -m "feat(paint): display list, snapped rects, rounded rects and all border styles"
```

---

### Task 4: Rasterung von Text, Dekorationen und Deckkraft-Gruppen

**Files:**
- Modify: `crates/nexus-paint/src/raster.rs`, `src/path.rs`
- Test: `crates/nexus-paint/tests/text_raster.rs`

**Interfaces:**
- Consumes: `GlyphCache::{get, outline}`, `GlyphImage`, `PathCmd` (Task 2); `Item::{Text, Decoration, PushOpacity, PopOpacity}` (Task 3).
- Produces: `render` zeichnet jetzt alle Items.

Regeln:
- Glyphe: gx = (x + g.x)·s, gy = (y + g.y)·s − top; x₀ = floor(gx), subpx = round((gx − x₀)·4) (4 → x₀ + 1, subpx 0); y₀ = round(gy). Maske an (x₀ + left, y₀ − top_glyph). Mischen selbst geschrieben auf den RGBA-Bytes der Pixmap (vormultipliziert, source-over): a' = Deckung · Farb-α / 255; dst = Farbe · a' + dst · (255 − a') / 255. Farbbilder: source-over des vormultiplizierten Bildes. Abgeschnitten an den Bandgrenzen.
- size·s > `MAX_MASK_SIZE`: `GlyphCache::outline` → tiny-skia-Pfad, mit Verschiebung (gx, gy) gefüllt, geglättet, Non-Zero.
- Dekoration: Formeln unter „Chrome-Referenzwerte“ mit fs = font_size·s, B = snap(baseline), A = ascent·s, C = B − A; x von snap(x) bis snap(x + width).
- Gruppe: Bei `PushOpacity` wird eine transparente Pixmap in Bandgröße aus einem Vorrat genommen. Die Items bis `end` landen darin, dann wird sie mit `PixmapPaint { opacity: alpha, .. }` auf die darunterliegende Ebene gezeichnet. Ab 8 aktiven Ebenen keine neue Ebene: Das Alpha wird bis zum passenden Pop in alle Farben multipliziert.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn glyphs_land_on_their_boxes() {
    /* Text bei (10, 20), Größe 10, Glyphen [66@0, 67@10], schwarz, Pixmap 60 × 30:
       (11,13), (18,19), (21,15) schwarz; (10,15), (19,15), (11,12), (11,20) weiß */
}
#[test] fn subpixel_text_position() { /* x = 10.25: (11,15) zwischen 40 und 90 (Deckung ≈ 0.75), (19,15) zwischen 170 und 215 */ }
#[test] fn text_scales_with_hidpi() { /* Skalierung 2, Pixmap 120 × 60, sonst wie oben: (22,26) und (37,39) schwarz; (21,30), (38,30) und (22,25) weiß */ }
#[test] fn text_color_alpha_blends() { /* Farbe (0,0,0,128): (11,15) = 127 ± 1 */ }
#[test] fn underline_geometry() {
    /* Unterstreichung x 0, Breite 30, Grundlinie 8, asc 8, fs 10 → Zeile 9 schwarz (x 0–29), Zeilen 8 und 10 weiß;
       fs 20, Grundlinie 16 → Zeilen 17–18; fs 32, Grundlinie 26 → Zeilen 28–30;
       Skalierung 2, fs 16, Grundlinie 14 → Geräte-Zeilen 30–32 */
}
#[test] fn overline_and_line_through_geometry() {
    /* Überstreichung fs 10, Grundlinie 28, asc 8 → Zeile 19; fs 32, Grundlinie 46, asc 26 → Zeilen 17–19;
       Durchstreichung fs 10, Grundlinie 8, asc 8 → Zeile 5; fs 32, Grundlinie 26, asc 26 → Zeilen 16–18 */
}
#[test] fn opacity_groups_composite_once() {
    /* push 0.5; zwei überlappende schwarze Rechtecke (0,0,20,10), (10,0,20,10); pop:
       (5,5), (15,5) und (25,5) haben denselben Wert 127 ± 1 */
}
#[test] fn nested_opacity_is_capped() {
    /* 5000 verschachtelte push 0.99 … pop um ein Rechteck: kein Panic, stats.max_layers ≤ 8, Pixel endlich */
}
#[test] fn huge_glyphs_use_paths() {
    /* Größe 600, Glyphe 66 bei (0, 500), Pixmap 1000 × 1000: (60,80) und (539,499) schwarz, (59,300) und (300,500) weiß;
       Größe 10000 bei (0, 9000) in Pixmap 100 × 100: kein Panic, endet; cache.bytes() bleibt 0 */
}
#[test] fn missing_glyphs_are_skipped() { /* Glyphe 60000 und Leerzeichen 1: nichts gemalt, kein Panic */ }
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-paint --test text_raster`
Expected: FAIL (Text und Gruppen werden noch übersprungen)

- [ ] **Step 3: Text, Dekoration, Gruppen und Pfad-Glyphen in `raster.rs`/`path.rs`**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-paint`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add crates/nexus-paint/src/raster.rs crates/nexus-paint/src/path.rs crates/nexus-paint/tests/text_raster.rs
git commit -m "feat(paint): glyph blitting, decorations and opacity layers"
```

---

### Task 5: `Frame` – volles Bild, Scrollen durch Verschieben, XRGB und PNG

**Files:**
- Create: `crates/nexus-paint/src/frame.rs`
- Modify: `crates/nexus-paint/src/lib.rs`
- Test: `crates/nexus-paint/tests/frame.rs`

**Interfaces:**
- Consumes: `render`, `DisplayList::canvas` (Task 3/4).
- Produces:
  - `pub struct Frame`; `impl Frame { pub fn new(width: u32, height: u32, scale: f32) -> Option<Frame>; pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> bool; pub fn invalidate(&mut self); pub fn render(&mut self, list: &DisplayList, scroll: f32, fonts: &Fonts, glyphs: &mut GlyphCache) -> FrameStats; pub fn top(&self) -> Option<i32>; pub fn width(&self) -> u32; pub fn height(&self) -> u32; pub fn scale(&self) -> f32; pub fn rgba(&self) -> &[u8]; pub fn copy_xrgb(&self, out: &mut [u32]); pub fn save_png(&self, path: &Path) -> Result<(), String> }`
  - `#[derive(Clone, Copy, Debug, Default)] pub struct FrameStats { pub full: bool, pub rows: u32, pub items: u32, pub ms: f64 }`
  - `pub fn device_scroll(scroll: f32, scale: f32) -> i32` = `snap(max(scroll, 0), scale)`.

Ablauf von `render`: neue Oberkante t = `device_scroll(scroll, scale)`. Ungültig, neue Größe oder |t − alt| ≥ Höhe → volles Bild: Band = ganze Pixmap, weiß füllen, Leinwandfarbe darüber, `render(list, band, t, …)`. Sonst d = t − alt: Zeilen mit `copy_within` um d verschieben, freigelegtes Band (|d| Zeilen) über `PixmapMut::from_bytes` auf dem Zeilenausschnitt weiß + Leinwand füllen und mit seiner Dokument-Oberkante rendern. `copy_xrgb`: `(r << 16) | (g << 8) | b` (die Pixmap ist nach dem weißen Grund deckend). `new`/`resize` lehnen 0 und mehr als 16 384 Pixel pro Seite ab.

- [ ] **Step 1: Failing tests schreiben**

```rust
// Helfer: fn sample_list() -> DisplayList mit Rechtecken, abgerundetem Rechteck, Rahmen, Text und Unterstreichung
// verteilt über y = 0 … 2000, Leinwand hellgrau
#[test] fn shifted_frames_match_full_frames() {
    /* für scale in [1.0, 1.5, 2.0]: Frame 200 × 100; render(0); render(37) → full == false, rows == snap(37)-Differenz;
       Vergleichs-Frame frisch render(37) → full == true; alle Bytes gleich bis auf ≤ 2 pro Kanal;
       ebenso danach render(12) (nach oben) */
}
#[test] fn big_jumps_render_full() { /* render(0); render(5000) → full == true */ }
#[test] fn scroll_is_quantized() { /* device_scroll(10.3, 1.5) == 15; device_scroll(-4.0, 1.0) == 0 */ }
#[test] fn canvas_and_white_base() { /* Leinwand (0,0,255,128): leere Fläche = (127,127,255) ± 1; Leinwand transparent → weiß */ }
#[test] fn xrgb_and_png() {
    /* rotes Rechteck über allem: copy_xrgb → 0x00FF0000; save_png in Temp-Datei → beginnt mit "\x89PNG", IHDR-Breite/Höhe = Frame-Größe */
}
#[test] fn rejects_bad_sizes() { /* Frame::new(0, 10, 1.0) == None; new(20000, 10, 1.0) == None; resize auf 0 → false, Frame bleibt nutzbar */ }
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-paint --test frame`
Expected: Kompilierfehler (`Frame` fehlt)

- [ ] **Step 3: `frame.rs` implementieren**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-paint`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add crates/nexus-paint/src/frame.rs crates/nexus-paint/src/lib.rs crates/nexus-paint/tests/frame.rs
git commit -m "feat(paint): frame with scroll-by-shift band rendering, xrgb and png output"
```

---

### Task 6: Display-Liste aus dem Box-Baum – Boxen, Leinwand, Malreihenfolge

**Files:**
- Create: `crates/nexus-paint/src/build.rs`
- Modify: `crates/nexus-paint/Cargo.toml` (nexus-dom), `src/lib.rs`, `tests/common/mod.rs`; `crates/nexus-layout/src/tree.rs`, `src/inline.rs`, `src/dump.rs` (alle CRLF)
- Test: `crates/nexus-paint/tests/display.rs`, `crates/nexus-layout/tests/inline.rs`

**Interfaces:**
- Consumes: `BoxTree`, `LayoutBox`, `Geometry::border_box`, `InlineContent::{lines, frags, items, carried}`, `ComputedStyle::border_color`, `Document` (für `body`).
- Produces:
  - `nexus_layout::FragKind::Box { ib: u32, start: bool, end: bool }` statt `Box(u32)`: `start` = die Box beginnt auf dieser Zeile (linke Kante), `end` = sie endet hier (rechte Kante). `open(b, edge)` setzt `start = edge`, `close(edge)` setzt `end = edge` auf dem Fragment der Box.
  - `pub fn build_display_list(doc: &Document, tree: &BoxTree, fonts: &Fonts) -> DisplayList` (Text folgt in Task 7).
  - Test-Helfer: `pub fn list(html: &str) -> String` (M3-`BASE` + html, Viewport 800 × 600, `dump`), `pub fn paint(html: &str, w: u32, h: u32, scale: f32) -> Pixmap` (Layout mit Viewport w/scale × h/scale, Frame bei Scroll 0).

Regeln:
- Rahmenbreiten aus `geo.border`, Farben über `ComputedStyle::border_color`, Stile aus `reset.border_style`. Inline-Box-Fragmente: Rechteck = Fragment (relativ zur Content-Box des IFC-Besitzers). Linke Rahmenbreite nur bei `start`, rechte nur bei `end`. Hintergrund über das ganze Fragment, Radien wie bei Boxen.
- Malreihenfolge, Leinwand, Stapelkontexte, `visibility` und `opacity` wie unter „Entscheidungen des Planers“. Arbeitsstapel mit Aufgaben `Context(BoxId)` (Stapelkontext: eigene Liste positionierter Nachfahren; bei `opacity` < 1 eingerahmt von `push_opacity`/`pop_opacity`), `Backgrounds(BoxId)`, `Content(BoxId)`, `Frags { owner: BoxId, ifc: u32, next: u32 }` (fortsetzbar, damit atomare Boxen mitten in einer Zeile ganz gemalt werden) und `Deferred` (positionierte Boxen in Baumreihenfolge; die beim Malen einer positionierten Box gefundenen kommen vor die schon wartenden).
- `extent`: Breite = Viewport-Breite, Höhe = max(Unterkante der Margin-Box der Wurzel, größte `bounds`-Unterkante).

- [ ] **Step 1: Failing tests schreiben**

```rust
// crates/nexus-layout/tests/inline.rs
#[test] fn box_fragments_know_their_edges() {
    /* <div style="width:60px"><span id=s style="border:2px solid">bbb ccc</span></div> → zwei Box-Fragmente der span:
       (start, end) == (true, false) und (false, true); <span id=t>ab</span> → (true, true) */
}

// crates/nexus-paint/tests/display.rs
#[test] fn block_backgrounds() { /* <div style="background:#f00;height:10px"></div> → Zeile "rect 0,0 800x10 #ff0000ff" */ }
#[test] fn canvas_takes_root_or_body_background() {
    /* <body style="background:#f00"><div style="height:10px"></div> → erste Zeile "canvas #ff0000ff", keine Zeile mit "#ff0000ff" danach;
       <style>html{background:#00f}</style><body style="background:#f00"><div style="height:10px"></div> →
       "canvas #0000ffff" und "rect 0,0 800x10 #ff0000ff"; ohne Hintergründe → "canvas #00000000" */
}
#[test] fn borders_and_current_color() {
    /* <div style="width:20px;height:20px;border:1px solid #000"> → "border 0,0 22x22 1 solid #000000ff";
       style="color:#0f0;border:1px solid;width:5px;height:5px" → "#00ff00ff";
       style="border-top:2px dashed #f00;border-left:1px solid #000;width:5px;height:5px" →
       "border 0,0 6x7 2,0,0,1 dashed,none,none,solid #ff0000ff,#000000ff,#000000ff,#000000ff" */
}
#[test] fn border_radii() {
    /* width:40px;height:40px;border-radius:10px;background:#000 → "rect 0,0 40x40 #000000ff r=10";
       60 × 40 mit border-radius:50% → " r=30:20,30:20,30:20,30:20"; 40 × 40 mit 30px → " r=20" */
}
#[test] fn block_backgrounds_before_inline_content() {
    /* <div style="height:10px">a</div><div style="margin-top:-10px;height:10px;background:#f00"></div>
       → die rect-Zeile ist vorhanden (die Reihenfolge zum Text prüft Task 7, `block_backgrounds_under_text`) */
}
#[test] fn positioned_boxes_paint_last_in_tree_order() {
    /* <div style="height:10px;background:#f00;position:relative"></div><div style="height:10px;margin-top:-10px;background:#00f"></div>
       → "#0000ffff" vor "#ff0000ff";
       <div style="position:relative"><div style="position:relative;height:5px;background:#0f0"></div></div>
       <div style="position:relative;height:5px;background:#00f"></div> → "#00ff00ff" vor "#0000ffff" */
}
#[test] fn opacity_groups() {
    /* <div style="opacity:.5;height:10px;background:#f00"></div> → "push 0.5", rect, "pop" am Ende der Liste;
       opacity:0 → keine rect-Zeile; <div style="opacity:.5"><div style="position:relative;height:5px;background:#0f0">
       </div></div> → die grüne rect steht zwischen "push 0.5" und "pop" */
}
#[test] fn visibility_hidden() {
    /* <div style="visibility:hidden;height:10px;background:#f00"><div style="visibility:visible;height:5px;background:#00f">
       → keine "#ff0000ff", aber "#0000ffff" */
}
#[test] fn inline_boxes() {
    /* <span style="background:#f00">ab</span> → "rect 0,0 20x10 #ff0000ff";
       <div style="width:60px"><span style="border:2px solid #000">bbb ccc</span></div> → zwei border-Zeilen,
       Breiten "2,0,2,2" und "2,2,2,0" */
}
#[test] fn floats_and_inline_blocks_paint_atomically() {
    /* <div><span style="display:inline-block;width:10px;height:10px;background:#f00"><span style="display:block;
       background:#00f;height:5px"></span></span><span style="background:#0f0">x</span></div> → Reihenfolge rot, blau, grün;
       ebenso mit float:left statt display:inline-block */
}
#[test] fn extent_covers_document() {
    /* <div style="height:3000px"></div> (Body-Margin 0 aus BASE) → extent.height == 3000; leeres Dokument → extent.height ≥ 0 */
}
#[test] fn deep_nesting_on_small_stack() {
    /* Thread mit 1 MB Stack: 5000 verschachtelte <div style="border:1px solid;opacity:.99">, innen "x" → build_display_list läuft durch;
       600 verschachtelte <span style="display:inline-block;background:#f00">, innen "x" → läuft durch, Anzahl rect-Zeilen == 600 */
}
#[test] fn end_to_end_pixels() {
    /* paint("<div style=\"background:#00f;height:20px\"></div>", 40, 20, 1.0): (0,0) und (39,19) blau;
       Skalierung 2 mit 80 × 40: (79,39) blau */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-paint --test display; cargo test -p nexus-layout --test inline`
Expected: Kompilierfehler (`build_display_list` fehlt, `FragKind::Box` hat keine Felder)

- [ ] **Step 3: `FragKind::Box` in `nexus-layout` umbauen, `build.rs` implementieren**

- [ ] **Step 4: Tests und M3-Schutz laufen lassen**

Run: `cargo test --workspace`, dann `powershell -File corpus/probe/compare.ps1`
Expected: alle grün; `within 1px: 52 of 53`

- [ ] **Step 5: Commit**

```
git add crates/nexus-layout/src/tree.rs crates/nexus-layout/src/inline.rs crates/nexus-layout/src/dump.rs crates/nexus-layout/tests/inline.rs crates/nexus-paint/Cargo.toml crates/nexus-paint/src/build.rs crates/nexus-paint/src/lib.rs crates/nexus-paint/tests/common/mod.rs crates/nexus-paint/tests/display.rs Cargo.lock
git commit -m "feat(paint): display list from the box tree with canvas, paint order and opacity groups"
```

---

### Task 7: Display-Liste – Text, Dekorationen, Marker

**Files:**
- Create: `crates/nexus-paint/src/text.rs`
- Modify: `crates/nexus-paint/src/build.rs`
- Test: `crates/nexus-paint/tests/text.rs`

**Interfaces:**
- Consumes: `FragKind::Text { item, glyphs, spacing }`, `ItemKind::{Text, Open, Close}`, `ShapedRun { face, glyphs, rtl }`, `LineMetrics`, `InlineContent::carried`, `BoxTree::inline_boxes` (Kette über `parent`), `LayoutBox::marker`.
- Produces: `build_display_list` gibt jetzt Text- und Dekorations-Items aus.

Regeln:
- Ein Text-Fragment wird in Abschnitte je `ShapedRun` geteilt (Schnitt von `run.glyphs` mit `glyphs`), ein `Item::Text` pro Abschnitt. Ursprung x = Content-Box-x des Besitzers + Fragment-x + Stift, y = Content-Box-y + Fragment-y + `metrics.ascent`. Stift: Summe von `advance`, dazu `spacing` nach jeder Glyphe, deren Cluster-Zeichen `' '` oder `'\u{A0}'` ist. Das ist dieselbe Zählung wie in `inline.rs`. Glyphe bei Stift + `x_offset`, y = −`y_offset`. RTL-Abschnitte: Positionen in umgekehrter Glyphenreihenfolge vergeben.
- Größe = `font_size` des Text-Items (begrenzt wie in nexus-text); 0 → kein Item. Farbe = `inherited.color`, Alpha × Produkt der `opacity` der umschließenden Inline-Boxen.
- Dekorationen: Liste aus (Linien-Bits, Farbe) je Item. Block-Anteil: entlang der Kette der Block-Vorfahren im Fluss innerhalb der aktuellen Malwurzel, an atomaren Boxen, Floats und OOF-Boxen neu begonnen. Inline-Anteil: die Kette von `carried` plus `Open`/`Close` bis zum Item. Gleiche Einträge nur einmal. Je Text-Fragment: zuerst Unter- und Überstreichungen (x = Fragment-x, Breite = Fragment-Breite, Grundlinie und Ascent des Items, fs = Schriftgröße), dann der Text, dann die Durchstreichungen. Außen-Marker (`LayoutBox::marker`, eigener IFC) malen ihren Text ohne Dekoration, zusammen mit dem Inline-Inhalt ihres `li`.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn text_items() {
    /* <div>abc</div> → "text 0,8 Test-Regular 10 #000000ff [66@0 67@10 68@20]";
       <div style="color:#f00">a b</div> → "#ff0000ff [66@0 1@10 67@20]"; <div><b>a</b></div> → "Test-Bold" */
}
#[test] fn fallback_runs_split_items() {
    /* <div>aЖb</div> → drei text-Zeilen: "text 0,8 Test-Regular 10 #000000ff [66@0]",
       "text 10,8 Fallback-Regular 10 #000000ff [24@0]", "text 15,8 Test-Regular 10 #000000ff [67@0]" */
}
#[test] fn rtl_runs_in_visual_order() { /* <div>\u{5D0}\u{5D1}</div> → "text 0,8 Fallback-Regular 10 #000000ff [259@0 258@5]" */ }
#[test] fn justified_spaces() {
    /* <div style="width:100px;text-align:justify">aa bb cc dd ee</div> → erste text-Zeile beginnt mit
       "text 0,8 Test-Regular 10 #000000ff [66@0 66@10 1@20 67@40 67@50 1@60 68@80 68@90" */
}
#[test] fn aligned_and_atomic_text() {
    /* <div style="width:100px;text-align:center">ab</div> → "text 40,8 …";
       <div>a<span style="display:inline-block">b</span></div> → "text 10,8 Test-Regular 10 #000000ff [67@0]" */
}
#[test] fn block_backgrounds_under_text() {
    /* <div style="height:10px">a</div><div style="margin-top:-10px;height:10px;background:#f00"></div>
       → "rect 0,0 800x10 #ff0000ff" steht vor "text 0,8 Test-Regular 10 #000000ff [66@0]";
       <div style="position:relative;height:10px;background:#f00"></div><div style="margin-top:-10px">a</div>
       → die text-Zeile steht vor der rect-Zeile */
}
#[test] fn decorations_and_order() {
    /* <div style="text-decoration:underline">ab</div> → "underline 0,8 20 asc=8 fs=10 #000000ff" vor der text-Zeile;
       text-decoration:line-through → die line-through-Zeile nach der text-Zeile; overline vor dem Text */
}
#[test] fn decorations_propagate_with_their_color() {
    /* <div style="text-decoration:underline;color:#f00">a<span style="color:#00f">b</span></div> →
       zwei underline-Zeilen, beide "#ff0000ff"; Text b "#0000ffff";
       <u style="color:#f00">a<s style="color:#00f">b</s></u> → für b "underline … #ff0000ff" und "line-through … #0000ffff";
       <div style="text-decoration:underline"><p style="margin:0">a</p></div> → eine underline */
}
#[test] fn decorations_skip_atomics_floats_and_markers() {
    /* <div style="text-decoration:underline">a<span style="display:inline-block">b</span></div> → genau eine underline;
       <div style="text-decoration:underline"><span style="float:left">a</span>b</div> → genau eine underline;
       <ul style="margin:0;padding-left:40px;text-decoration:underline"><li>x</li></ul> → Marker
       "text 20,8 Test-Regular 10 #000000ff [192@0 1@10]" und genau eine underline (für x) */
}
#[test] fn hidden_and_transparent_text() {
    /* <div style="visibility:hidden">a</div> → keine text-Zeile; <span style="opacity:.5">a</span> → "#00000080" */
}
#[test] fn deep_decorations_on_small_stack() {
    /* Thread mit 1 MB Stack: 5000 verschachtelte <span style="text-decoration:underline">, innen "x" → läuft durch, ≥ 1 underline-Zeile */
}
#[test] fn painted_text_pixels() {
    /* paint("<div style=\"background:#00f;color:#fff\">ab</div>", 40, 20, 1.0): (0,0) blau, (1,1) weiß, (9,4) blau, (11,1) weiß;
       mit text-decoration:underline: (5,9) weiß (Unterstreichung Zeile 9) */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-paint --test text`
Expected: FAIL (keine text-Zeilen)

- [ ] **Step 3: `text.rs` implementieren und in den `Frags`-Schritt von `build.rs` einhängen**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-paint`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add crates/nexus-paint/src/text.rs crates/nexus-paint/src/build.rs crates/nexus-paint/tests/text.rs
git commit -m "feat(paint): text runs, justification, rtl runs, decorations and markers in the display list"
```

---

### Task 8: Engine – Datei öffnen, Zeichnen, Größenänderung, Scrollen

**Files:**
- Create: `crates/nexus-engine/src/scroll.rs`
- Modify: `crates/nexus-engine/Cargo.toml` (CRLF; nexus-paint), `crates/nexus-engine/src/lib.rs`
- Test: `crates/nexus-engine/tests/page.rs`

**Interfaces:**
- Consumes: `build_display_list`, `DisplayList::extent`, `Frame` (Task 5–7).
- Produces:
  - `pub fn open_file(path: &Path, device: &Device) -> Result<OpenedFile, String>`; `pub struct OpenedFile { pub page: Page, pub encoding: &'static str }`. Übernimmt aus nexus-shot: Binär-Erkennung (Fehlertext „not an HTML/text file“), `CorpusLoader` neben der Datei, `content-type.txt`.
  - `Page` + `pub display: Option<DisplayList>`, `pub layout_count: u32`, `pub device: Device` (das Gerät, für das zuletzt Stile berechnet wurden); `viewport` bleibt ein Feld (der Test in `page.rs` prüft es) und folgt jedem `resize`; `Timings` + `pub paint_ms: f64`.
  - `impl Page { pub fn paint(&mut self, fonts: &Fonts); pub fn resize(&mut self, device: &Device, fonts: &mut Fonts) -> bool; pub fn content_height(&self) -> f32 }`. `layout` zählt `layout_count` hoch. `resize` mit anderer Breite: Stile neu (`compute_styles` mit gespeicherten Sheets), `layout`, `paint`, Rückgabe `true`; nur andere Höhe: `device.height` merken, Rückgabe `false`.
  - `scroll.rs`: `pub struct Scroll`; `impl Scroll { pub const WHEEL: f32 = 100.0; pub const LINE: f32 = 40.0; pub fn new() -> Scroll; pub fn set_extent(&mut self, content: f32, view: f32); pub fn y(&self) -> f32; pub fn by(&mut self, dy: f32) -> bool; pub fn to(&mut self, y: f32) -> bool; pub fn page(&self) -> f32 }` (`page` = 0,875 × Fensterhöhe, mindestens `LINE`; Rückgabe = Position hat sich geändert; nicht endliche Werte ändern nichts).

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn open_file_reads_corpus_dirs() {
    /* Temp-Ordner: index.html "<link rel=stylesheet href=\"https://x.test/a.css\"><p id=a>hi",
       url.txt "https://x.test/", resources.txt "https://x.test/a.css\tcss/00.css", css/00.css "#a{color:red}"
       → page.stylesheets.len() == 1, encoding == "UTF-8"; Datei mit NUL-Bytes → Err mit "not an HTML" */
}
#[test] fn paint_builds_display_list() {
    /* Page::load("<div style=\"background:#f00;height:10px\">x</div>"), layout, paint mit Testschriften →
       display.is_some(), dump enthält "#ff0000ff" und eine text-Zeile; timings.paint_ms ≥ 0 */
}
#[test] fn scrolling_never_relayouts() {
    /* Seite mit <div style="height:5000px">; layout, paint; Frame 200 × 100; 20 render bei Scroll 0, 100, … 1900
       → layout_count == 1 */
}
#[test] fn resize_relayouts_on_width_change_only() {
    /* <style>@media (max-width: 500px){#a{width:10px}}</style><div id=a style="height:5px"></div>, Device 1280 × 800:
       resize(1280 × 600) → false, layout_count 1; resize(400 × 600) → true, layout_count 2, Rechteck #a Breite 10 */
}
#[test] fn content_height_of_page() { /* UA-Stile, <div style="height:3000px"></div> → content_height() == 3016 */ }
#[test] fn scroll_clamps_and_steps() {
    /* set_extent(3000, 800): by(100) → y 100; by(-500) → y 0 und false beim zweiten Mal; to(1e9) → y 2200;
       by(NaN) → false; page() == 700; set_extent(500, 800) → y 0 */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-engine`
Expected: Kompilierfehler (`open_file`, `paint`, `Scroll` fehlen)

- [ ] **Step 3: Engine erweitern, `scroll.rs` anlegen**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-engine`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add crates/nexus-engine/Cargo.toml crates/nexus-engine/src/lib.rs crates/nexus-engine/src/scroll.rs crates/nexus-engine/tests/page.rs Cargo.lock
git commit -m "feat(engine): open files, paint pages, resize and scroll state"
```

---

### Task 9: `nexus-shot` – PNG, Skalierung, Scroll-Messung

**Files:**
- Modify: `apps/nexus-shot/Cargo.toml` (CRLF; nexus-paint), `apps/nexus-shot/src/main.rs`
- Test: `apps/nexus-shot/tests/cli.rs`

**Interfaces:**
- Consumes: `open_file`, `Page::{layout, paint, content_height}`, `Frame`, `GlyphCache`, `DEFAULT_GLYPH_BUDGET`.
- Produces: Optionen `--png <datei>`, `--scale <s>` (endlich, 0,25–4, Standard 1), `--scroll <css-px>`, `--bench-scroll`; Statistikzeile ergänzt um `items= glyphs= paint_ms= raster_ms= first_paint_ms= glyph_kb=`.

Ablauf: `Instant` als Erstes in `main`. `Fonts::system()`, `open_file` mit `Device::DESKTOP`, `fonts.ready()`, `layout`, `paint`, ein `Frame` mit 1280·s × 800·s bei `--scroll`. `raster_ms` = dieses Bild, `first_paint_ms` = Prozessstart bis Ende dieses Bildes (inklusive Warten auf den Schrift-Scan, ohne PNG-Schreiben). `--png` speichert es. `--bench-scroll`: von 0 bis `content_height − 800` in Schritten von 100 CSS-px je ein `Frame::render` (Verschieben + Band), dann eine Zeile `bench frames=N median_ms=… max_ms=… full_ms=…` (`full_ms` = Median von 5 vollen Bildern). RAM wird nach dem ersten Bild gemessen.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn png_option_writes_viewport_image() { /* "<p>hi" --png out.png → Datei beginnt mit PNG-Signatur, IHDR 1280 × 800 */ }
#[test] fn scale_option_scales_png() { /* --scale 2 --png → 2560 × 1600; --scale 0 → Fehler, Exit-Code ≠ 0 */ }
#[test] fn stats_include_paint_times() { /* Statistikzeile enthält " items=", " paint_ms=", " raster_ms=", " first_paint_ms=", " glyph_kb=" */ }
#[test] fn bench_scroll_prints_frame_times() {
    /* Datei mit <div style="height:5000px"> --bench-scroll → eine Zeile beginnt mit "bench frames=" und enthält " max_ms=" */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-shot`
Expected: FAIL (`unknown option --png`)

- [ ] **Step 3: nexus-shot auf `open_file` umstellen und erweitern**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-shot`
Expected: alle grün (auch die M3-Tests)

- [ ] **Step 5: Commit**

```
git add apps/nexus-shot/Cargo.toml apps/nexus-shot/src/main.rs apps/nexus-shot/tests/cli.rs Cargo.lock
git commit -m "feat(shot): png output, scale, scroll position and scroll benchmark"
```

---

### Task 10: Fenster zeichnet die Seite

**Files:**
- Modify: `apps/nexus/Cargo.toml` (nexus-engine, nexus-paint, nexus-text, nexus-css), `apps/nexus/src/main.rs`

**Interfaces:**
- Consumes: `open_file`, `Page::{layout, paint, resize, content_height}`, `Scroll`, `Frame::{resize, invalidate, render, copy_xrgb}`, `GlyphCache`.

Verhalten:
- Start: `Instant`, `Fonts::system()`. In `resumed` das Fenster (logisch 1280 × 800) anlegen. `Device` = innere Größe / `scale_factor()`. Dann `open_file`, `layout`, `paint` und `request_redraw`.
- `RedrawRequested`: Frame auf innere Größe und Skalierung bringen, `render` bei `scroll.y()`, `copy_xrgb` in den softbuffer-Puffer, `present`. Die Zeit des ersten Bildes ab Prozessstart wird einmal gemerkt.
- `Resized` und `ScaleFactorChanged`: neues `Device`; `page.resize` → bei `true` `frame.invalidate()`; immer `scroll.set_extent` und `request_redraw`.
- `MouseWheel`: `LineDelta(_, y)` → `by(−y · WHEEL)`, `PixelDelta(p)` → `by(−p.y / scale)`. Tasten (nur gedrückt): Pfeil ↑/↓ ± `LINE`, Bild ↑/↓ und Leertaste (mit Umschalt aufwärts) ± `page()`, Pos1/Ende `to(0)`/`to(∞)`. Nur bei Änderung `request_redraw`.
- Titel jede Sekunde: `Nexus — <Datei> — RAM x MB — Bild y ms — erstes Bild z ms`; ohne Datei `Nexus — RAM x MB`; Fehler `Nexus — Fehler: …`.

- [ ] **Step 1: Ausgangslage bauen**

Run: `cargo build --release -p nexus`, dann `target/release/nexus corpus/blog/index.html`
Expected: Build ohne Fehler; das alte Fenster zeigt eine weiße Fläche und Knotenzahl und RAM im Titel (für den Vergleich in Step 4). Das Fenster hat keine automatischen Tests: Die Logik steckt in `Page`, `Scroll` und `Frame` (Task 5 und 8).

- [ ] **Step 2: `main.rs` umbauen**

- [ ] **Step 3: Bauen ohne Warnungen**

Run: `cargo build --release -p nexus`
Expected: keine Warnungen

- [ ] **Step 4: Von Hand prüfen**

Run: `target/release/nexus corpus/blog/index.html`
Expected: Seite sichtbar mit denselben Farben, Rahmen und unterstrichenen Links wie `nexus-shot --png` (Task 9). Mausrad und Bild ↓ scrollen flüssig bis zum Footer und nicht darüber hinaus, Pos1/Ende springen. Breiter/schmaler ziehen legt neu um, nur höher/niedriger nicht. Bei 150 % Windows-Skalierung ist der Text scharf. Titel zeigt RAM, Bildzeit und erstes Bild (< 300 ms).

- [ ] **Step 5: Commit**

```
git add apps/nexus/Cargo.toml apps/nexus/src/main.rs Cargo.lock
git commit -m "feat(app): window paints pages with scrolling, resize and HiDPI"
```

---

### Task 11: Chrome-Pixelvergleich (`paint.html`, `paint.ps1`)

**Files:**
- Create: `corpus/probe/paint.html`, `corpus/probe/paint.ps1`

**Interfaces:**
- Consumes: `nexus-shot --png` (Task 9).

`paint.html` (nur normaler Fluss, denn `top`/`left` gibt es erst in M7): `body { margin: 0 }`, jede Probe ein Block mit `id` und `margin-left: 10px`. Dekorationen: je ein 40 px hoher Block mit `white-space: pre` und zehn `&nbsp;` in Times 16, Arial 16, Arial 12, Consolas 13, Arial 20, Arial 24, Times 32 (underline) sowie Times 16, Arial 16, Times 32 (line-through, overline). Rahmen 40 × 20 mit `margin-bottom: 10px`: dashed 1, dotted 2, double 4, inset/outset/groove/ridge `#808080` 4, inset/outset `#000` 4, `border-color: red green blue orange` 3. Radien: 40 × 40 `border-radius: 10px` schwarz, 4px-Rahmen mit Radius 12, 60 × 40 mit 50 %. Einrasten: 30,4 × 10,6 und `margin-left: 60.5px; margin-top: 0.5px` 20 × 10, `border: 0.5px solid`. Text: „Hamburgefonstiv“ in Times 16 und Arial 16. Am Ende ein `<pre id="out">` mit 900 px Abstand nach oben und das Skript aus `flow.html`, das `id x y w h` aller `[id]` hineinschreibt.

`paint.ps1`: (1) Chrome `--dump-dom` wie `compare.ps1` → Rechtecke; (2) Chrome-Bild mit den Screenshot-Regeln oben (die Probe hat nur ihr eigenes Skript, das unterhalb des Bildes schreibt); (3) `cargo run --release -q -p nexus-shot -- corpus/probe/paint.html --png <temp>`; (4) je Probe das Rechteck ± 4 px aus beiden Bildern per `LockBits` lesen und Pixel zählen, die in einem Kanal um mehr als 64 abweichen. Eine Region passt, wenn höchstens 3 % ihrer Pixel abweichen; die Text-Proben werden nur gemeldet (Verhältnis der Tinten-Pixel Nexus/Chrome) und nicht gewertet. Ausgabe pro Abweichler, dann `regions within tolerance: N of M`; Exit 1, wenn N < M.

- [ ] **Step 1: Seite und Skript anlegen**

- [ ] **Step 2: Vergleich laufen lassen**

Run: `powershell -File corpus/probe/paint.ps1`
Expected: `regions within tolerance: M of M`. Bleibt eine Region aus nachvollziehbarem Grund draußen (z. B. Mischpixel der Ecken-Diagonale), kommt sie mit Begründung in `BASELINE.md` (Task 12), wie `cb-line` in M3.

- [ ] **Step 3: M3-Schutz**

Run: `powershell -File corpus/probe/compare.ps1`
Expected: `within 1px: 52 of 53`

- [ ] **Step 4: Commit**

```
git add corpus/probe/paint.html corpus/probe/paint.ps1
git commit -m "test(corpus): chrome pixel probe for decorations, borders, radii and snapping"
```

---

### Task 12: Blog-Artikel, Vergleichsbilder, Budgets, Baseline

**Files:**
- Create: `corpus/blog-post/` (von `fetch.ps1`), `corpus/compare/shoot.ps1`
- Modify: `corpus/fetch.ps1` (Parameter `-Only <name>`, Eintrag `blog-post = 'https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/'`), `.gitignore` (`/corpus/shots/`, `/corpus/*/chrome.html`), `corpus/BASELINE.md`

**Interfaces:**
- Consumes: `nexus-shot --png/--bench-scroll/--scale` (Task 9).

`shoot.ps1 [-Pages <namen>]` (Standard: alle Ordner mit `index.html` unter `corpus/` außer `probe`):
1. `corpus/<seite>/chrome.html` schreiben: Kopie von `index.html`, jedes `<link … href>`, dessen URL aufgelöst gegen `url.txt` in `resources.txt` steht, auf den lokalen Pfad umschreiben; alle `<script …>…</script>` und `<script …/>` entfernen; `<noscript>`- und `</noscript>`-Tags entfernen, ihren Inhalt behalten.
2. Chrome nach den Screenshot-Regeln oben → `corpus/shots/<seite>-chrome.png`; das Bild muss 1280 × 800 sein und darf nicht überwiegend schwarz sein (Prüfung auf ein dunkles Schema), sonst Abbruch.
3. `target/release/nexus-shot corpus/<seite>/index.html --png corpus/shots/<seite>-nexus.png`, Statistikzeile merken.
4. `corpus/shots/index.html`: pro Seite Überschrift, Statistikzeile, Nexus links und Chrome rechts in Originalgröße.

- [ ] **Step 1: Erlaubnis für den Seiten-Download einholen, dann holen**

Den Nutzer fragen. Danach: `powershell -ExecutionPolicy Bypass -File corpus/fetch.ps1 -Only blog-post`. Liefert die URL 404, den neuesten Release-Beitrag von `https://blog.rust-lang.org/releases/` nehmen und das in `BASELINE.md` vermerken.
Expected: `corpus/blog-post/index.html`, `css/*.css`, `resources.txt`, `url.txt`, `content-type.txt`; die anderen Korpus-Ordner unverändert (`git status` zeigt dort nichts)

- [ ] **Step 2: Vergleichsbilder erzeugen**

Run: `cargo build --release -p nexus-shot`, dann `powershell -File corpus/compare/shoot.ps1`
Expected: 6 Bildpaare und `corpus/shots/index.html`, Chrome-Bilder hell

- [ ] **Step 3: Budgets messen**

Run: je Seite dreimal `target/release/nexus-shot corpus/<seite>/index.html --bench-scroll`, außerdem einmal mit `--scale 2 --bench-scroll`
Expected: Median `ram_mb` < 80, `first_paint_ms` < 300, `max_ms` < 16 bei Skalierung 1 auf allen Seiten. Fällt ein Wert durch, den Grund mit `--bench-scroll` und den Teilzeiten eingrenzen und beheben, bevor Task 12 abgeschlossen wird.

- [ ] **Step 4: Augenvergleich**

`corpus/shots/index.html` öffnen und dem Nutzer zeigen. `blog-post` muss erkennbar richtig aussehen: gleiche Farben und Flächen, Überschriften, Absätze, Codeblöcke mit Hintergrund und Rahmen, unterstrichene Links, Footer. Bekannte Lücken: Flex-Navigation untereinander, Tabellen, Bilder, Web-Fonts (Fira Sans → Arial), ClearType. Das Urteil des Nutzers kommt in `BASELINE.md`.

- [ ] **Step 5: `BASELINE.md`, Abschnitt „M4“**

Tabelle pro Seite (Median aus 3 Läufen): items, glyphs, paint_ms, raster_ms, first_paint_ms, Scroll median/max bei Skalierung 1 und 2, glyph_kb, ram_mb. Dazu das Ergebnis von `paint.ps1` mit begründeten Abweichern, die Binärgröße von `nexus.exe` und `nexus-shot.exe` vor und nach M4 und das Urteil aus Step 4.

- [ ] **Step 6: Commit**

```
git add corpus/fetch.ps1 corpus/blog-post corpus/compare/shoot.ps1 .gitignore corpus/BASELINE.md
git commit -m "test(corpus): blog article page, chrome reference shots, comparison page and M4 baseline"
```

---

## Abnahme für M4

- `cargo test --workspace` ist grün. `cargo build --workspace --release` läuft ohne Warnungen.
- `powershell -File corpus/probe/paint.ps1`: alle Regionen in der Toleranz oder begründet in `BASELINE.md`. `compare.ps1` bleibt bei 52 von 53.
- Budgets auf allen 6 Korpus-Seiten (Release, Skalierung 1): RAM unter 80 MB, `first_paint_ms` unter 300, `max_ms` beim Scrollen unter 16, `layout_count` bleibt beim Scrollen 1 (Test `scrolling_never_relayouts`).
- `corpus/shots/index.html` zeigt `blog-post` neben Chrome erkennbar richtig; der Nutzer hat das bestätigt. Die Lücken der Index-Seite (Tabellen, Flex) stehen in `BASELINE.md`.
- Das Fenster öffnet Korpus-Seiten, scrollt flüssig, legt bei Breitenänderung neu um und zeichnet bei HiDPI scharf.
