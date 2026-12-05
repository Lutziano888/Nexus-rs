# Nexus M3: Block- und Inline-Layout mit Text – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Text fließt richtig. Aus DOM und berechneten Stilen entsteht ein Box-Baum, der mit Block-Layout (Breiten, Höhen, Margin-Collapsing, `box-sizing`) und Inline-Layout (Shaping, Schrift-Fallback, Zeilenumbruch, `line-height`, `vertical-align`, `text-align`) Positionen bekommt, die auf einer Chrome-Messseite zu mindestens 90 % auf 1 px genau stimmen.

**Architecture:** Neues Crate `nexus-text` (Schriftsuche über fontdb, eigene Familien-Auflösung mit Chrome-Standardschriften, Shaping mit rustybuzz, Fallback pro Zeichen). Neues Crate `nexus-layout` (Box-Baum als Arena, iterativ aus dem DOM gebaut; Layout rekursiv über Boxen auf einem eigenen Thread mit 64 MiB Stack und Tiefenlimit 512). Präsentations-Attribute (`bgcolor`, `width`, `align` …) kommen als Autoren-Deklarationen mit Spezifität 0 in die Kaskade von `nexus-css`. Tabellen, Flex und Grid werden bis M7–M9 als Blöcke gelegt, Floats als oben ausgerichtete Inline-Blöcke, absolut positionierte Boxen an ihrer statischen Position.

**Tech Stack:** Rust 1.95, Edition 2024 · fontdb 0.24.0 · rustybuzz 0.20.1 · unicode-script 0.5.9 · unicode-linebreak 0.1.5 · nexus-dom, nexus-css (M1/M2)

**Spec:** `docs/superpowers/specs/2026-12-04-nexus-engine-design.md`

**Umfang:** Meilenstein M3 („Block-Layout, Margin-Collapsing, `box-sizing`, Inline-Layout mit Zeilenumbruch und Shaping, Schrift-Fallback“). Dazu die Präsentations-Attribute aus HTML, weil die Korpus-Seiten (Hacker News: `bgcolor`, `width`, `align`) ohne sie nicht richtig fließen. Kein Zeichnen (M4), keine Bilder (M6), keine Floats/Positionierung/Tabellen/Flex/Grid im eigentlichen Sinn (M7–M9).

## Global Constraints

- Windows 11, Rust 1.95 stable. Build ohne CMake und NASM. Nur stabile Crate-Versionen.
- Neue Abhängigkeiten genau so: `fontdb = { version = "0.24.0", default-features = false, features = ["std", "fs", "memmap"] }`, `rustybuzz = "0.20.1"`, `unicode-script = "0.5.9"`, `unicode-linebreak = "0.1.5"`. Kein swash und kein unicode-bidi in M3.
- Standardschriften (Spec §9): serif = Times New Roman, sans-serif = Arial, monospace = Consolas. Startschrift `serif` 16px.
- Kein rekursiver Abstieg über den DOM-Baum. Rekursion über Boxen gibt es nur innerhalb von `nexus_layout::layout`, das auf einem eigenen Thread mit 64 MiB Stack läuft. Der Box-Baum ist höchstens 512 Boxen tief.
- Eine kaputte Seite führt nie zu Panic, NaN oder Endlosschleife. Jede Länge im Layout ist endlich und auf ±33 554 428 px begrenzt. Schriftgrößen werden in `nexus-text` (`metrics`, `shape`) und in `LineMetrics` auf [0, 10 000] begrenzt (wie Blinks `kMaximumAllowedFontSize`), nicht endlich → 0.
- Tests hängen nicht von installierten Schriften ab. Sie nutzen die eingebauten Testschriften. Nur Tests mit `#[cfg(windows)]` prüfen echte Systemschriften gegen Chrome-Werte.
- Keine Debug-Ausgaben auf stdout in Bibliotheks-Crates.
- RAM-Ziel: unter 80 MB pro Korpus-Seite (Spec §6). Schriftdateien werden gemappt, nicht kopiert.
- Layout rechnet in `f32`-CSS-Pixeln (Spec §5.4).

## Review Focus

1. **Riesiger unumbrechbarer Text:** 100 000 × `a` ohne Leerzeichen, danach 20 000 × `b `. Laufzeit linear, das lange Wort läuft über, die übrigen Zeilen brechen normal. Getestet in Task 6 (`huge_unbreakable_text_is_linear`, 4001 Zeilen).
2. **Tiefe Verschachtelung:** 5000 verschachtelte `<div>` bzw. `<span>` und 600 verschachtelte Inline-Blöcke auf einem Thread mit 1 MB Stack. Kein Stack-Overflow, das innerste `x` erscheint. Offene Inline-Boxen verwaltet das Inline-Layout mit einem eigenen Stack, nicht rekursiv. Getestet in Task 4, 5, 6 und 7.
3. **Text, den keine Schrift kann, leerer Text, Schriftgröße 0/NaN/negativ:** `.notdef` mit endlicher Breite, keine Panik, kein NaN. Getestet in Task 3.
4. **Extreme CSS-Werte:** `width:1e30px`, `height:1e40px`, große negative Margins, `line-height:0`, `letter-spacing:-1000px`, `font-size:0` und `font-size:1e38px`, Breite 0. Die Geometrie bleibt endlich, das Layout kommt voran. Getestet in Task 5 und 6.
5. **Gemischte `white-space`-Modi:** `pre` mit Tabs und CR/LF, `nowrap` innerhalb von `normal`, `pre-wrap`, `pre-line`, `<br>` mit Leerzeichen davor und danach. Getestet in Task 4 und 6.

## Entscheidungen des Planers (gelten für alle Tasks)

- **Bidi:** Keine Umordnung. RTL-Läufe (Hebräisch, Arabisch) werden RTL geshapt, ihre Glyphen in logischer Reihenfolge gespeichert, die Lauf-Reihenfolge bleibt logisch. unicode-bidi kommt später.
- **Shaping pro Text-Item:** Über Elementgrenzen hinweg wird nicht geshapt (kein Kerning zwischen `<b>A</b>V`).
- **Zeilenmetriken:** Nur die erste (primäre) Schrift einer Familienliste bestimmt Ascent, Descent und `line-height: normal`. Fallback-Schriften ändern die Zeilenhöhe nicht.
- **Schriftmetriken wie DirectWrite (Chrome unter Windows):** Ascent = OS/2 `usWinAscent`, Descent = `usWinDescent`, Line-Gap = max(0, (hhea-Ascender − hhea-Descender + hhea-LineGap) − (usWinAscent + usWinDescent)). Mit gesetztem `USE_TYPO_METRICS`-Bit die sTypo-Werte, ohne OS/2-Tabelle die hhea-Werte. Gemessen: Consolas 13 px Span 15 (hhea gäbe 13), Calibri 16 px Zeile 19 (hhea gäbe 20), Yu Gothic 16 px Zeile 26 / Span 21.
- **Blink-Rundung:** Ascent, Descent und Line-Gap werden einzeln auf ganze px gerundet; `normal` = Summe. Textbreiten in Fragmenten werden auf 1/64 px aufgerundet, Zentrier-Versätze auf 1/64 px abgerundet.
- **`ex`/`ch`:** bleiben `0.5em` (Entscheidung aus M2), obwohl jetzt Metriken da wären. Die Kaskade läuft vor dem Schriftladen.
- **`min()`/`max()`/`clamp()` mit Prozent:** bleiben in M3 wie in M2 (0 bzw. `auto`). Im Korpus nutzt das nur die Nachrichtenseite an wenigen Stellen.
- **Bilder** haben ohne CSS-/Attribut-Größe 0 × 0, bis M6 Bilder lädt. Mit nur einer Angabe gibt es kein Seitenverhältnis.
- **Formulare:** `input`, `textarea`, `select`, `meter`, `progress` sind ersetzte Elemente mit fester natürlicher Größe (Task 7). `button` bleibt ein normaler Inline-Block mit Inhalt.
- **Floats** werden bis M7 als atomare Inline-Boxen mit `vertical-align: top` gelegt. Leerraum zwischen Floats verschwindet, wenn ein Inline-Kontext nur Floats, OOF-Boxen und Leerraum enthält.
- **`position: absolute/fixed`** liegt an der statischen Position (Shrink-to-fit), `top/left/right/bottom` werden bis M7 ignoriert. `position: relative` verschiebt nur Block- und atomare Boxen, keine Inline-Elemente.
- **Tabellen, Flex, Grid** sind bis M7–M9 Block-Boxen und BFC-Wurzeln. `display: table`/`inline-table` mit `width: auto` bekommt Shrink-to-fit-Breite. `table-column(-group)` erzeugt keine Box.
- **Tiefenlimit:** Ab Box-Tiefe 512 werden Elemente wie `display: contents` behandelt; ihr Inhalt fließt in die tiefste Box.
- **CR (U+000D)** direkt vor LF fällt weg (CRLF = ein Zeilenumbruch); sonst wird CR wie ein Leerzeichen behandelt (CSS Text 3 §4.1).
- **Marker-Text** (`::marker`) hat wie in Chrome `white-space: pre`: das Leerzeichen in `"• "` und `"3. "` bleibt erhalten, auch am Ende des Marker-IFC.

## Chrome-Referenzwerte (Chrome, Windows 11, 1280 × 800, gemessen am 2026-12-05)

Diese Werte prüft die Messseite in Task 8 automatisch; die `#[cfg(windows)]`-Tests in Task 2/3 nutzen einen Teil davon.

| Fall | Chrome |
|---|---|
| Einzeilige `div`-Höhe: Times 16 / Arial 16 / Consolas 13 / Segoe UI 16 / Georgia 16 / Verdana 16 | 18 / 18 / 15 / 21 / 19 / 19 |
| Times 13 / Times 20 / Arial 13.333 / Arial 10 / `h1` (Times 32 fett) | 16 / 23 / 15 / 11 / 37 |
| Breite „AVATAR Wolf quickly“ Times 16 / Arial 16 | 146.78125 / 148.78125 |
| Arial 16 „iiiiiiiiii“ · Consolas 13 „0123456789“ | 35.546875 · 71.484375 |
| Times 16 „a b“ / „ab“ / „Hello world“ | 19.109375 / 15.109375 / 76.875 |
| `letter-spacing:2px` „abc“ · `word-spacing:5px` „a b c“ (Times 16) | 28.203125 · 40.203125 |
| Höhe `<span>` Times 16 | 17 |
| Absatz 600 px Lorem (5 Zeilen Times) / Arial / Times `line-height:1.5` (3 Zeilen) | 90 / 108 / 72 |
| `<div><br></div>` / `<div><span></span></div>` / `<div>   </div>` | 18 / 0 / 0 |
| Inline-Block 10 × 50 auf Grundlinie → Zeile | 54 |
| Inline-Block „two<br>lines“ → Zeile, Breite | 36, 30.21875 |
| Times 16 + `<span>` 32 px → Zeile | 37 |
| `<sup>` / `<sub>` → Zeile | 22.328125 / 22.1875 |
| `vertical-align: middle` Inline-Block 30 px hoch → Zeile | 30 |
| `<img width=20 height=40>` → Zeile · `<svg>` ohne Größe | 44 · 300 × 150 (div 154) |
| `<input>` Standard · Checkbox | 177 × 21 · 13 × 13 bei x + 4 |
| `ul li` | x + 40, je 18 hoch |
| `pre` 3 Zeilen Consolas 13 | 45 |
| 50 px breit: `nowrap` „aaa bbb ccc ddd“ / normal / langes Wort + „b“ | 18 / 36 / 36 |
| Margins 20 und 30 zwischen Geschwistern | 30 |
| Consolas 13 Zeile / Span · Calibri 16 Zeile / Span · Yu Gothic 16 Zeile / Span (y + 2) | 15 / 15 · 19 / 19 · 26 / 21 |

Abgeleitete Regeln: `line-height: normal` = round(Ascent) + round(Descent) + round(LineGap) mit den DirectWrite-Metriken (siehe Entscheidungen); Inhaltsbereich einer Inline-Box = round(Ascent) + round(Descent); halbes Leading oben = `floor(L/2)`, unten = `L − floor(L/2)` mit L = line-height − Inhaltsbereich; `super` hebt um `floor64(eltern_fs/3 + 1)`, `sub` senkt um `floor64(eltern_fs/5 + 1)` (floor64 = auf 1/64 px abrunden).

## Dateistruktur

```
Cargo.toml                           + fontdb, rustybuzz, unicode-script, unicode-linebreak, nexus-text, nexus-layout;
                                       [profile.dev.package.*] opt-level 2 für rustybuzz, ttf-parser, fontdb
crates/nexus-css/src/hints.rs        (T1) Präsentations-Attribute, parse_legacy_color
crates/nexus-css/src/cascade.rs      (T1) Hinweise in der Kaskade
crates/nexus-css/src/ua.css          (T7) Checkbox/Radio-Regel
crates/nexus-text/
  src/lib.rs                         Re-Exports
  src/fonts.rs                       Fonts, Family, GroupId, FaceId, FontMetrics, Familien-Auflösung, Fallback-Liste
  src/store.rs                       prozessweiter Speicher Pfad → &'static [u8] (gemappt, nie freigegeben)
  src/testfont.rs                    Generator für Testschriften (auch Notfall-Schrift)
  src/shape.rs                       Itemisierung nach Schrift und Skript, Shaping, Spacing
  src/lib.rs                         + break_opportunities (T6)
  tests/fonts.rs tests/shape.rs
crates/nexus-layout/
  src/lib.rs                         Re-Exports
  src/tree.rs                        BoxTree und Datentypen, Abfragen
  src/build.rs                       Box-Baum-Aufbau (iterativ)
  src/text.rs                        Whitespace-Verarbeitung, text-transform, LineMetrics
  src/marker.rs                      Listen-Zähler, Marker-Text
  src/dump.rs                        dump_boxes, dump
  src/layout.rs                      layout(): Thread, Wurzel, absolute Koordinaten, relative Verschiebung
  src/block.rs                       Block-Layout, Margin-Collapsing
  src/inline.rs                      Umbruch, Zeilenboxen, vertical-align, text-align
  src/atomic.rs                      Inline-Blöcke, ersetzte Elemente, Shrink-to-fit, intrinsische Breiten, Marker-Platz
  tests/common/mod.rs tests/box_tree.rs tests/block.rs tests/inline.rs tests/atomic.rs
crates/nexus-engine/src/lib.rs       (T8) Page::layout, Timings
apps/nexus-shot/src/main.rs          (T8) --layout, --rects, Statistik
corpus/probe/flow.html               (T8) Chrome-Messseite
corpus/probe/compare.ps1             (T8) Vergleich Chrome ↔ Nexus
corpus/BASELINE.md                   (T8) Abschnitt M3
```

---

### Task 1: Präsentations-Attribute (`nexus-css`)

**Files:**
- Create: `crates/nexus-css/src/hints.rs`
- Modify: `crates/nexus-css/src/cascade.rs` (`compute_styles`, `Styler::compute`, neue Funktion neben `apply_block`), `crates/nexus-css/src/lib.rs`
- Test: `crates/nexus-css/tests/hints.rs`

**Interfaces:**
- Consumes: `PropertyDeclaration` und die Wert-Typen aus `properties.rs`/`values.rs` (`Size::Lp(LengthPercentage::Length(Length::Px(v)))`, `LengthPercentage::Percent(v)`, `Color::Rgba(..)`, `FontSize::Keyword(n)`, `Arc<[FontFamily]>` …).
- Produces: `pub fn parse_legacy_color(s: &str) -> Option<Rgba>` (re-exportiert); `pub(crate) fn presentational_hints(doc: &Document, el: NodeId, out: &mut Vec<PropertyDeclaration>)`; `Styler::compute(parent, rules, hints: &[PropertyDeclaration], inline, el, is_root)`.

Einordnung in die Kaskade: Die Hinweise wirken wie Autoren-Deklarationen mit Spezifität 0. Sie werden **nach** dem `ua_decls`-Schnappschuss und **vor** den normalen Autoren-Regeln angewendet. `revert` in Autoren-CSS fällt damit auf das UA-Sheet zurück und überspringt die Hinweise, wie in Chrome. Der schnelle Pfad in `compute` gilt nur, wenn auch `hints` leer ist. Pseudo-Elemente bekommen keine Hinweise. Die Deklarationen werden direkt als typisierte Werte gebaut, nie über CSS-Text (keine Einschleusung über Attributwerte).

Zuordnung (HTML-Spec §15 „Rendering“, nur was M2-Eigenschaften abbilden können):

| Attribut | Elemente | Wirkung |
|---|---|---|
| `bgcolor` | body, table, thead, tbody, tfoot, tr, td, th | `background-color` (Legacy-Farbe) |
| `text` | body | `color` |
| `marginwidth`/`leftmargin`/`rightmargin`, `marginheight`/`topmargin`/`bottommargin` | body | jeweilige Margins, nicht-negative Ganzzahl in px |
| `color`, `face`, `size` | font | `color`; `font-family` (Komma-Liste, generische Namen erkannt); Legacy-Größe: optional `+`/`-`, Ziffern, relativ zu 3, auf 1–7 begrenzt → `FontSize::Keyword(n)` |
| `width`, `height` | img, iframe, video, canvas, embed, object, svg, table, td, th, hr (nur width), col (nur width) | Dimension: führende Ziffern (mit Dezimalteil) → px, mit `%` → Prozent; bei table/td/th wird 0 ignoriert |
| `align` | div, p, h1–h6, caption, legend | `text-align` (left/right/center/justify; `middle` = center) |
| `align` | td, th, tr, thead, tbody, tfoot | `text-align` wie oben |
| `align` | table | `center` → Margin links/rechts `auto`; `left`/`right` → `float` |
| `align` | img, object, iframe, embed | `left`/`right` → `float`; `top` → `vertical-align: top`; `middle`/`absmiddle`/`center` → `middle`; `bottom`/`baseline` → `baseline`; `texttop` → `text-top`; `absbottom` → `bottom` |
| `align` | hr | `left` → Margin links 0, rechts `auto`; `right` → umgekehrt; `center` → beide `auto` |
| `valign` | td, th, tr, thead, tbody, tfoot, col | `vertical-align` top/middle/bottom/baseline |
| `nowrap` | td, th | `white-space: nowrap` |
| `border` | table | alle `border-*-width` in px (ungültig → 1), Stil `outset`, wenn > 0 |
| `border` | img | `border-*-width` px, Stil `solid` |
| `hspace` / `vspace` | img | Margin links+rechts / oben+unten in px |
| `type` | ol, li | `1` decimal, `a` lower-alpha, `A` upper-alpha, `i` lower-roman, `I` upper-roman (Groß/Klein zählt) |
| `type` | ul, li | `disc`/`circle`/`square` (Groß/Klein egal) |
| `clear` | br | `left`/`right`/`all`/`both` → `clear` |

Legacy-Farbe nach dem HTML-Algorithmus „rules for parsing a legacy colour value“: leer oder `transparent` → keine; Farbnamen wie in CSS; `#rgb` mit genau 4 Zeichen; sonst Nicht-Hex-Zeichen → `0`, auf Länge 128 kürzen, auf ein Vielfaches von 3 auffüllen, in drei Teile teilen, führende Nullen kürzen solange Länge > 2, auf 2 Zeichen kürzen.

- [ ] **Step 1: Failing tests schreiben**

Helfer: `fn styled(html: &str, id: &str) -> ComputedStyle` parst `html`, ruft `compute_styles(&doc, &[ua_stylesheet(), &author], &Device::DESKTOP)` mit den `<style>`-Inhalten als Autoren-Sheet auf und gibt den Stil des Elements mit `id` zurück.

```rust
#[test] fn legacy_colors() {
    assert_eq!(parse_legacy_color("red"), Some(Rgba { r: 255, g: 0, b: 0, a: 255 }));
    assert_eq!(parse_legacy_color("#f00"), Some(Rgba { r: 255, g: 0, b: 0, a: 255 }));
    assert_eq!(parse_legacy_color("  #0a0b0c "), Some(Rgba { r: 10, g: 11, b: 12, a: 255 }));
    assert_eq!(parse_legacy_color("chucknorris"), Some(Rgba { r: 192, g: 0, b: 0, a: 255 }));
    assert_eq!(parse_legacy_color("fff"), Some(Rgba { r: 15, g: 15, b: 15, a: 255 }));
    assert_eq!(parse_legacy_color("transparent"), None);
    assert_eq!(parse_legacy_color(""), None);
}
#[test] fn bgcolor_maps_to_background() { /* <table id=t bgcolor=red><tr><td id=c bgcolor="#00ff00">; <body id=b bgcolor=ff6600> → background_color (255,0,0) / (0,255,0) / (255,102,0) */ }
#[test] fn font_element() {
    /* <font id=a color=blue size=5 face="Arial, Verdana, sans-serif"> → color (0,0,255), font_size 24,
       font_family [Named("Arial"), Named("Verdana"), Generic(SansSerif)];
       size="+1" → 18; size=-2 → 10; size=9 → 48; size=0 → 10; size=x → 16 (kein Hinweis) */
}
#[test] fn dimensions() {
    /* img width=20 height=40 → width Lp(20px), height Lp(40px); img width="50%" → Lp(50%);
       img width="100px" → 100px; img width=abc → Auto; table width=0 → Auto; td width=0 → Auto;
       img width=0 → Lp(0px); svg width=24 height=24 → 24px/24px */
}
#[test] fn align_and_valign() {
    /* div align=center → TextAlign::Center; p align=right → Right; td align=middle → Center;
       table align=center → margin[1] = margin[3] = Auto; table align=left → Float::Left;
       img align=right → Float::Right; img align=middle → VerticalAlignC::Middle;
       td valign=top → VerticalAlignC::Top; td nowrap → WhiteSpace::Nowrap;
       hr align=left → margin[3] = 0px, margin[1] = Auto */
}
#[test] fn author_css_beats_hints() {
    /* <style>#a{width:5px}</style><img id=a width=20> → 5px;
       <img id=b width=20 style="width:7px"> → 7px;
       <style>#c{width:revert}</style><img id=c width=20> → Auto */
}
#[test] fn misc_hints() {
    /* <body id=b marginwidth=0 marginheight=0 text=red> → margins 0, color (255,0,0);
       img hspace=5 vspace=6 → margin 6 5 6 5; table border=2 → border_width [2;4], border_style Outset;
       table border=x → 1; img border=3 → 3, Solid; ol type=a → LowerAlpha; ol type=I → UpperRoman;
       ul type=SQUARE → Square; li type=i → LowerRoman; br clear=all → Clear::Both */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-css --test hints`
Expected: Kompilierfehler (`parse_legacy_color` fehlt)

- [ ] **Step 3: `hints.rs` implementieren und in `cascade.rs` einbauen**

`compute_styles` hält einen wiederverwendeten `Vec<PropertyDeclaration>`, leert ihn pro Element und füllt ihn mit `presentational_hints`. Elemente ohne Attribute kosten nur einen Vergleich. Neue Funktion `apply_decls(decls, hints: &'x [PropertyDeclaration])` analog zu `apply_block`.

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-css`
Expected: alle grün (die M2-Tests eingeschlossen)

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(css): presentational hints from HTML attributes"
```

---

### Task 2: `nexus-text` – Schriften, Familien, Metriken, Testschriften

**Files:**
- Create: `crates/nexus-text/Cargo.toml` (fontdb, rustybuzz), `src/lib.rs`, `src/fonts.rs`, `src/store.rs`, `src/testfont.rs`
- Modify: `Cargo.toml` (Workspace-Abhängigkeiten, `nexus-text`-Pfad, `[profile.dev.package.rustybuzz]`, `[profile.dev.package.ttf-parser]`, `[profile.dev.package.fontdb]` je `opt-level = 2`)
- Test: `crates/nexus-text/tests/fonts.rs`

**Interfaces:**
- Produces:
  - `pub struct Fonts`; `Fonts::system() -> Fonts` (startet den Scan der Systemschriften auf einem `std::thread` und kehrt sofort zurück); `Fonts::from_static(fonts: &[&'static [u8]], default_family: &str) -> Fonts` (nur diese Schriften; alle generischen Familien → `default_family`; Fallback-Liste = alle Schriften in Reihenfolge).
  - `fn ready(&mut self)` (wartet auf den Scan; jede Abfrage ruft es selbst auf).
  - `pub enum Family<'a> { Name(&'a str), Serif, SansSerif, Monospace, Cursive, Fantasy, SystemUi }`.
  - `fn group(&mut self, families: &[Family<'_>], weight: u16, italic: bool) -> GroupId` (zwischengespeichert, gleiche Eingabe → gleiche Id).
  - `fn primary(&self, group: GroupId) -> FaceId`; `fn metrics(&self, face: FaceId, size: f32) -> FontMetrics`; `fn face_name(&self, face: FaceId) -> &str` (PostScript-Name); `fn loaded_faces(&self) -> usize`.
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct GroupId(u32)`, ebenso `FaceId(u32)`.
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct FontMetrics { pub ascent: f32, pub descent: f32, pub line_gap: f32, pub x_height: f32 }` (ungerundet, `descent` positiv, Quelle wie DirectWrite – siehe Entscheidungen des Planers –, `x_height` aus OS/2 `sxHeight` oder 0.5 em; `size` auf [0, 10 000] begrenzt, nicht endlich → 0).
  - `pub mod testfont`: `build(family: &str, postscript: &str, weight: u16, italic: bool, ranges: &[(u32, u32)], advance_em: f32) -> Vec<u8>`; `test()`, `test_bold()`, `fallback() -> &'static [u8]` (je einmal gebaut, `OnceLock`).

Auflösung einer Familie: Kleinbuchstaben-Map (alle Familiennamen der Datenbank → kanonischer Name), dann Aliasse `times` → Times New Roman, `helvetica` → Arial, `courier` → Courier New. Generisch: serif → Times New Roman, sans-serif → Arial, monospace → Consolas, cursive → Comic Sans MS, fantasy → Impact, system-ui → Segoe UI. Dann `fontdb::Query` mit Gewicht und Stil (fontdb wählt nach CSS-Regeln innerhalb der Familie). Eine Gruppe enthält die gefundenen Schriften ohne Doppelte, in Reihenfolge. Findet sich keine: serif, dann die erste Schrift der Datenbank, und bei leerer Datenbank `testfont::test()` als Notfall-Schrift.

Schriftdaten: `make_shared_face_data` mappt die Datei. Das `Arc` wird absichtlich nie freigegeben (`Box::leak`), damit `rustybuzz::Face<'static>` im Cache liegen kann. Ein prozessweiter Speicher `Mutex<HashMap<PathBuf, &'static [u8]>>` sorgt dafür, dass jede Datei höchstens einmal gemappt wird, auch über mehrere `Fonts`. Schriften werden erst beim ersten Gebrauch geladen (`FaceId` in Ladereihenfolge).

Testschrift: `units_per_em` 1000, Ascender 800, Descender −200, LineGap 0, sxHeight 500, `.notdef` (Glyph 0) 1 em breit, alle anderen Glyphen `advance_em`. Tabellen: `head`, `hhea`, `maxp` (0.5), `OS/2` (Version ≥ 2: usWeightClass, fsSelection mit Italic/Bold/Regular-Bit, sTypo-/usWin-Werte passend, sxHeight), `hmtx`, `cmap` (Format 12, Plattform 3 Encoding 10, Glyphen ab 1 fortlaufend über `ranges`), `name` (IDs 1, 2, 4, 6; Plattform 3, Encoding 1, Sprache 0x0409, UTF-16BE), `post` (Version 3). Ohne Umrisse; M4 ergänzt Kästchen-Glyphen.
- `test()`: „Test“ / „Test-Regular“, 400, U+0020–U+007E, U+00A0–U+00FF, U+2022, U+25AA, U+25E6, Breite 1 em.
- `test_bold()`: „Test“ / „Test-Bold“, 700, gleiche Zeichen.
- `fallback()`: „Fallback“ / „Fallback-Regular“, 400, U+0020, U+0400–U+04FF, U+05D0–U+05EA, Breite 0.5 em.

- [ ] **Step 1: Failing tests schreiben**

```rust
fn statics() -> Fonts { Fonts::from_static(&[testfont::test(), testfont::test_bold(), testfont::fallback()], "Test") }

#[test] fn testfont_parses() {
    /* rustybuzz::ttf_parser::Face::parse(test(), 0): units_per_em 1000, glyph_index('A') Some, glyph_index('Ж') None,
       glyph_hor_advance(glyph 'A') 1000; fallback(): 'Ж' und 'א' vorhanden, Breite 500 */
}
#[test] fn families_resolve_case_insensitive() {
    let mut f = statics();
    let g = f.group(&[Family::Name("tEsT")], 400, false);
    assert_eq!(f.face_name(f.primary(g)), "Test-Regular");
    /* 700 → "Test-Bold"; [Name("Nope")] → "Test-Regular"; [Serif] → "Test-Regular";
       [Name("Fallback"), Name("Test")] → "Fallback-Regular" */
}
#[test] fn metrics_scale_with_size() {
    /* metrics(primary, 10.0) == FontMetrics { ascent: 8.0, descent: 2.0, line_gap: 0.0, x_height: 5.0 } */
}
#[test] fn groups_are_cached() { /* gleiche Eingabe → gleiche GroupId; loaded_faces() wächst beim zweiten Aufruf nicht */ }
#[test] fn empty_database_uses_last_resort() {
    /* Fonts::from_static(&[], "X"): group(&[Serif], 400, false) → face_name == "Test-Regular" */
}
#[cfg(windows)]
#[test] fn system_defaults_match_chrome() {
    /* Fonts::system(): Serif → "TimesNewRomanPSMT", SansSerif → "ArialMT", Monospace → "Consolas",
       Name("times") → "TimesNewRomanPSMT", Name("Helvetica") → "ArialMT", Name("courier") → "CourierNewPSMT",
       Name("SEGOE UI") → "SegoeUI", Serif 700 → "TimesNewRomanPS-BoldMT";
       metrics(Times, 16): ascent 14.2578125, descent 3.4609375, line_gap 0.6796875, x_height 7.15625 (je ±1e-4);
       metrics(Consolas, 13): ascent 11.958984375, descent 3.2626953125, line_gap 0 (DirectWrite, nicht hhea) */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-text --test fonts`
Expected: Kompilierfehler (Crate leer)

- [ ] **Step 3: `store.rs`, `testfont.rs`, `fonts.rs` implementieren**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-text`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(text): font database, family resolution, metrics, test fonts"
```

---

### Task 3: `nexus-text` – Shaping mit Schrift-Fallback

**Files:**
- Create: `crates/nexus-text/src/shape.rs`
- Modify: `crates/nexus-text/Cargo.toml` (unicode-script), `src/lib.rs`, `src/fonts.rs` (Fallback pro Zeichen, ShapePlan-Cache)
- Test: `crates/nexus-text/tests/shape.rs`

**Interfaces:**
- Consumes: `Fonts`, `GroupId`, `FaceId` aus Task 2.
- Produces:
  - `#[derive(Clone, Copy, Debug)] pub struct ShapeStyle { pub group: GroupId, pub size: f32, pub letter_spacing: f32, pub word_spacing: f32 }`
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Glyph { pub id: u16, pub cluster: u32, pub advance: f32, pub x_offset: f32, pub y_offset: f32 }`
  - `#[derive(Clone, Debug, PartialEq)] pub struct ShapedRun { pub face: FaceId, pub start: u32, pub end: u32, pub glyphs: Range<u32>, pub rtl: bool }`
  - `impl Fonts { pub fn shape(&mut self, text: &str, base: u32, style: &ShapeStyle, runs: &mut Vec<ShapedRun>, glyphs: &mut Vec<Glyph>) }` – hängt an; `base` ist der Byte-Versatz von `text` im Gesamttext, `cluster`/`start`/`end` sind absolute Byte-Positionen, `glyphs` indiziert in den gemeinsamen Glyphen-Vektor.

Itemisierung: pro Zeichen die erste Schrift der Gruppe, die es abdeckt (`glyph_index`), sonst die erste aus der Fallback-Liste (Windows: Segoe UI, Segoe UI Symbol, Segoe UI Emoji, Microsoft YaHei, Yu Gothic, Malgun Gothic, Nirmala UI, Leelawadee UI, Ebrima, Gadugi, Segoe UI Historic, Microsoft Himalaya, Mongolian Baiti, Myanmar Text, Sylfaen), sonst die primäre Schrift (`.notdef`). Zeichen mit Skript `Inherited`, ZWJ/ZWNJ, Variation Selectors, U+200B, U+00AD, U+2060, U+FEFF bleiben bei der Schrift des vorigen Zeichens. Ein neuer Lauf beginnt bei Schriftwechsel oder bei einem anderen echten Skript (`Common`/`Inherited` trennen nicht). Der Cache Zeichen → Schrift pro Gruppe hat höchstens 4096 Einträge und wird geleert, wenn er voll ist.

Shaping pro Lauf: `UnicodeBuffer::push_str`, `guess_segment_properties`, `ShapePlan` aus einem Cache pro (FaceId, Skript, Richtung), `shape_with_plan`, Werte × `size / units_per_em`. RTL-Glyphen werden nach dem Shaping umgedreht (logische Reihenfolge). `letter_spacing` kommt auf die letzte Glyphe jedes Clusters, auch am Ende; `word_spacing` zusätzlich auf Cluster aus U+0020 oder U+00A0. Größe nicht endlich oder ≤ 0 → alle Werte 0. Spacing nicht endlich → 0; negatives Spacing ist erlaubt.

- [ ] **Step 1: Failing tests schreiben**

```rust
// Helfer: statics() wie in Task 2; fn st(f: &mut Fonts, size, ls, ws) -> ShapeStyle mit Gruppe [Name("Test")]
#[test] fn ascii_advances_are_one_em() { /* "abc", base 0, size 10 → 1 Lauf, Breiten [10,10,10], Cluster [0,1,2], face_name "Test-Regular" */ }
#[test] fn base_offsets_clusters() { /* "ab", base 100 → Cluster [100,101], Lauf start 100, end 102 */ }
#[test] fn fallback_splits_runs() {
    /* "aЖ Жb" → 5 Läufe (Test, Fallback, Test, Fallback, Test), Breiten [10, 5, 10, 5, 10] */
}
#[test] fn spacing() { /* "a b", letter 2, word 5 → [12, 17, 12] */ }
#[test] fn notdef_for_uncovered() { /* "\u{4E00}" → 1 Glyphe, id 0, Breite 10, Lauf-Schrift "Test-Regular" */ }
#[test] fn degenerate_inputs() {
    /* "" → keine Läufe; Größe 0, NaN, -5 → alle Breiten 0; letter_spacing NaN → wie 0;
       Größe 1e38 → wie 10 000 (jede Breite 10 000); "\u{200B}" → Breite 0 */
}
#[test] fn rtl_runs_keep_logical_order() {
    /* "a\u{5D0}\u{5D1}\u{5D2}\u{5D3}" → Lauf 2 rtl == true, Cluster [1,3,5,7], Breiten je 5 */
}
#[cfg(windows)]
#[test] fn system_shaping_matches_chrome() {
    /* ceil64(Summe) mit ceil64(x) = (x*64).ceil()/64: Times 16 "AVATAR Wolf quickly" == 146.78125;
       Arial 16 "iiiiiiiiii" == 35.546875; Times 16 "AV" < "A" + "V" (Kerning);
       Times 16 "中文✓" → keine Glyphe mit id 0 */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-text --test shape`
Expected: Kompilierfehler (`ShapeStyle` fehlt)

- [ ] **Step 3: `shape.rs` und Fallback in `fonts.rs` implementieren**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-text`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(text): shaping with per-character font fallback"
```

---

### Task 4: `nexus-layout` – Box-Baum

**Files:**
- Create: `crates/nexus-layout/Cargo.toml` (nexus-dom, nexus-css, nexus-text), `src/lib.rs`, `src/tree.rs`, `src/build.rs`, `src/text.rs`, `src/marker.rs`, `src/dump.rs`
- Modify: `Cargo.toml` (`nexus-layout`-Pfad)
- Test: `crates/nexus-layout/tests/common/mod.rs`, `tests/box_tree.rs`

**Interfaces:**
- Consumes: `StyleMap::{get, before, after}`, `ComputedStyle`, `Fonts::{group, primary, metrics, shape}`.
- Produces (in `tree.rs`, alles `pub`):
  - `pub fn build_box_tree(doc: &Document, styles: &StyleMap, fonts: &mut Fonts) -> BoxTree`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct BoxId(pub u32)`
  - `pub struct BoxTree { pub boxes: Vec<LayoutBox>, pub inlines: Vec<InlineContent>, pub root: Option<BoxId>, by_node: HashMap<NodeId, BoxId> }` mit `fn box_of(&self, node: NodeId) -> Option<BoxId>`, `fn get(&self, id: BoxId) -> &LayoutBox`, `fn dump_boxes(&self, doc: &Document, node: NodeId) -> String`
  - `pub struct LayoutBox { pub source: Source, pub kind: BoxKind, pub level: Level, pub style: ComputedStyle, pub children: Children, pub marker: Option<BoxId>, pub geo: Geometry }`
  - `pub enum Source { Element(NodeId), Before(NodeId), After(NodeId), Marker(NodeId), Anonymous }`
  - `pub enum BoxKind { Flow, Replaced { natural_w: f32, natural_h: f32 } }` (in Task 4 immer 0 × 0, Task 7 füllt sie)
  - `pub enum Level { Block, Atomic, Float, OutOfFlow, Marker }`
  - `pub enum Children { Empty, Blocks(Vec<BoxId>), Inline(u32) }`
  - `#[derive(Clone, Copy, Debug, Default)] pub struct Geometry { pub x: f32, pub y: f32, pub width: f32, pub height: f32, pub margin: [f32; 4], pub border: [f32; 4], pub padding: [f32; 4] }` (x/y = linke obere Ecke der Border-Box, width/height = Content-Box; Task 5 füllt sie)
  - `pub struct InlineContent { pub text: String, pub items: Vec<InlineItem>, pub runs: Vec<ShapedRun>, pub glyphs: Vec<Glyph>, pub strut: LineMetrics, pub lines: Vec<LineBox>, pub frags: Vec<Fragment> }` (`lines`/`frags` leer bis Task 6; `LineBox`/`Fragment` siehe Task 6, die Typen werden hier schon angelegt)
  - `pub struct InlineItem { pub kind: ItemKind, pub start: u32, pub end: u32 }` (Byte-Bereich in `text`)
  - `pub enum ItemKind { Text { style: ComputedStyle, metrics: LineMetrics, runs: Range<u32> }, Open { style: ComputedStyle, source: Source, metrics: LineMetrics, cont: bool }, Close { open: u32, cont: bool }, Atomic(BoxId), OutOfFlow(BoxId), Break(LineMetrics) }`
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct LineMetrics { pub ascent: f32, pub descent: f32, pub line_height: f32, pub x_height: f32, pub font_size: f32 }` – Ascent/Descent gerundet (Blink), `line_height` aufgelöst (`normal` = round(asc)+round(desc)+round(gap), Zahl × font_size, px)

Aufbau (iterativ mit eigenem Stack, kein rekursiver Abstieg):
- Frames: `Block` (Box-Container mit offenem IFC-Builder), `Inline` (offenes Inline-Element), `Contents` (nur Ende markieren).
- Einordnung je Element in dieser Reihenfolge: `position: absolute/fixed` → OutOfFlow (blockifiziert); `float` ≠ none → Float (blockifiziert); dann `display`. Block-Ebene: block, flow-root, list-item, table, flex, grid und alle Tabellen-Teile außer Spalten. Atomar: inline-block, inline-table, inline-flex, inline-grid. `inline` → Open/Close-Items. `none` (kein Stil in der StyleMap) → überspringen; `contents` und Tiefe ≥ 512 → nur Kinder.
- Ersetzte Elemente: img, svg, iframe, video, canvas, embed, object, input (außer hidden), textarea, select, meter, progress. Ihre Kinder werden nicht durchlaufen.
- Floats und OOF-Boxen landen immer als Item im aktuellen IFC (Float als `Atomic`, OOF als `OutOfFlow`), außer OOF direkt in einem Block ohne offenen Inline-Inhalt: dann Block-Kind mit `Level::OutOfFlow`.
- Block-Kind in einem Container mit Inline-Inhalt → der bisherige Inline-Inhalt wird zu einer anonymen Block-Box. Block innerhalb eines Inline-Elements → alle offenen Inline-Elemente werden mit `Close { cont: true }` geschlossen, der Block folgt als Geschwister, danach öffnen sie mit `Open { cont: true }` neu.
- Ein IFC, der nur kollabierbaren Leerraum enthält, entfällt. Enthält er außer Leerraum nur Floats und OOF-Items, entfällt der Leerraum.
- Whitespace (CSS Text 3 Phase I) über Elementgrenzen hinweg im selben IFC: CR direkt vor LF fällt zuerst weg; `normal`/`nowrap` kollabieren Leerzeichen, Tabs, Zeilenumbrüche und CR zu einem Leerzeichen; `pre`/`pre-wrap`/`break-spaces` behalten Leerzeichen und machen aus `\n` ein `Break`-Item; `pre-line` kollabiert Leerzeichen, behält `\n` und entfernt Leerzeichen um sie herum. Kollabierbarer Leerraum am IFC-Anfang und nach einem `Break` fällt weg, am IFC-Ende beim Abschluss. Tabs in erhaltendem Leerraum → Leerzeichen bis zur nächsten Spalte, die ein Vielfaches von 8 ist (Spalte zählt ab letztem `Break`). `Break`-Items stehen als `\n` im Text.
- `text-transform` nach dem Kollabieren: uppercase/lowercase pro Zeichen; capitalize: Buchstabe nach Nicht-Buchstabe/Ziffer (oder am IFC-Anfang) groß.
- `<br>` → `Break` mit den Metriken des br; `<wbr>` → Text `\u{200B}`; atomare Boxen → `\u{FFFC}` im Text; OOF → Item der Länge 0.
- `::before`/`::after` aus `StyleMap::before/after`: Inhalt = verbundene `ContentC::Items`; Inline als Open/Close mit `Source::Before/After`, Block als Block-Box.
- Listen: `display: list-item` mit `list-style-type` ≠ none bekommt einen Marker. Zähler pro Listen-Besitzer (nächstes Vorfahren-`ol`/`ul`/`menu`/`dir`, sonst Elternelement): Start 1, `ol start`, `reversed` (Start = Anzahl der `li`-Kinder, rückwärts), `li value` setzt den Wert für dieses und die folgenden. Texte: disc `"• "`, circle `"◦ "`, square `"▪ "`, decimal `"3. "`, lower/upper-alpha `"ab. "`/`"AB. "` (bijektive Basis 26), lower/upper-roman `"iv. "`/`"IV. "` (bis 3999, darüber dezimal). `outside` → eigene Box mit `Source::Marker`, `Level::Marker`, eigenem IFC, im Feld `marker` der li-Box; `inside` → Text am Anfang des li-IFC. Marker-Text wird wie `white-space: pre` behandelt (nichts kollabiert oder abgeschnitten).
- Anonyme Boxen: Stil = vererbter Teil des Elternstils + ein einmal pro Aufbau erzeugtes `Arc<ResetStyle>` mit `display: block`.
- Shaping: Jedes Text-Item wird beim Abschluss des IFC mit `Fonts::shape` geshapt. Gruppe und `LineMetrics` werden pro `Arc<InheritedStyle>` (Zeiger) gemerkt.

Dump-Format (`dump_boxes`, ab der Hauptbox von `node`): eine Zeile pro Box, 2 Leerzeichen Einzug pro Ebene, Zeilen mit `\n` verbunden, kein `\n` am Ende. Zeile = `anon` für anonyme Blöcke, sonst `<ebene>[ replaced] <name>` mit Ebene `block`/`atomic`/`float`/`oof` und Name = Tag bzw. `tag::before`/`tag::after`; dann ` marker="…"` bei Außen-Marker; dann ` "…"` bei Inline-Inhalt. Inline-Inhalt: Text wörtlich (U+200B als `\u{200b}`, U+00AD als `\u{ad}`), Open `[name]` bzw. `[~name]`, Close `[/name]` bzw. `[/name~]`, Atomic/Float `<name>`, OutOfFlow `<oof name>`, Break `⏎`. Kind-Zeilen: Block-Kinder in Reihenfolge; bei Inline-Inhalt die Boxen der Atomic-/Float-/OOF-Items in Item-Reihenfolge.

- [ ] **Step 1: Test-Helfer und failing tests schreiben**

`tests/common/mod.rs` (`#![allow(dead_code)]`): `pub const BASE: &str = "<style>body{margin:0;font-size:10px}</style>";` · `pub fn fonts() -> Fonts` (`from_static(&[test(), test_bold(), fallback()], "Test")`) · `pub fn boxes(html: &str, id: &str) -> String` (BASE + html parsen, `compute_styles` mit UA-Sheet und `<style>`-Inhalten, `build_box_tree`, `dump_boxes` ab `#id`). Mit der Testschrift ist bei 10 px jedes Zeichen 10 px breit und eine Zeile 10 px hoch (Ascent 8, Descent 2).

```rust
#[test] fn blocks_and_text() {
    assert_eq!(boxes("<div id=a><p>a  b <b> c</b> d</p><p>e</p></div>", "a"),
               "block div\n  block p \"a b [b]c[/b] d\"\n  block p \"e\"");
}
#[test] fn anonymous_blocks_wrap_inline_runs() { /* "<div id=a>x<p>y</p>z</div>" → "block div\n  anon \"x\"\n  block p \"y\"\n  anon \"z\"" */ }
#[test] fn whitespace_only_runs_are_dropped() { /* "<div id=a>\n  <p>y</p>\n  </div>" → "block div\n  block p \"y\"" */ }
#[test] fn block_in_inline_splits() {
    /* "<div id=a><span>x<p>y</p>z</span></div>" →
       "block div\n  anon \"[span]x[/span~]\"\n  block p \"y\"\n  anon \"[~span]z[/span]\"" */
}
#[test] fn display_none_and_contents() {
    /* "<div id=a><span style=\"display:none\">x</span><section style=\"display:contents\"><p>y</p></section></div>"
       → "block div\n  block p \"y\"" */
}
#[test] fn br_and_wbr() { /* "<div id=a>a<br> b<wbr>c</div>" → "block div \"a⏎b\\u{200b}c\"" */ }
#[test] fn preserved_white_space() {
    /* "<pre id=a>a\tb  c\nd</pre>" → "block pre \"a       b  c⏎d\"";
       "<div id=b style=\"white-space:pre-line\">a  b\n c</div>" → "block div \"a b⏎c\"" */
}
#[test] fn text_transform() {
    /* "<p id=a style=\"text-transform:uppercase\">abc <span style=\"text-transform:capitalize\">hello world</span></p>"
       → "block p \"ABC [span]Hello World[/span]\"" */
}
#[test] fn pseudo_elements() {
    /* "<style>#a::before{content:\"<\"}#a::after{content:\">\";display:block}</style><div id=a>x</div>" →
       "block div\n  anon \"[div::before]<[/div::before]x\"\n  block div::after \">\"" */
}
#[test] fn list_markers() {
    /* "<ol id=a start=3><li>x</li><li value=7>y</li><li>z</li></ol>" →
       "block ol\n  block li marker=\"3. \" \"x\"\n  block li marker=\"7. \" \"y\"\n  block li marker=\"8. \" \"z\"";
       ol reversed mit 3 li → "3. ", "2. ", "1. "; ol type=i start=4 → "iv. ";
       style="list-style-type:upper-alpha" start=28 → "AB. "; ul style="list-style-position:inside" → block li "• x";
       list-style-type:none → kein marker */
}
#[test] fn replaced_and_atomic() {
    /* "<div id=a>x<img><span style=\"display:inline-block\">y</span><svg></svg></div>" →
       "block div \"x<img><span><svg>\"\n  atomic replaced img\n  atomic span \"y\"\n  atomic replaced svg" */
}
#[test] fn floats_and_out_of_flow() {
    /* "<div id=a>x<div style=\"float:left\">f</div><div style=\"position:absolute\">o</div>y</div>" →
       "block div \"x<div><oof div>y\"\n  float div \"f\"\n  oof div \"o\"";
       "<div id=b><div style=\"float:left\">a</div> <div style=\"float:left\">b</div></div>" →
       "block div \"<div><div>\"\n  float div \"a\"\n  float div \"b\"" */
}
#[test] fn tables_flex_grid_are_blocks() {
    /* "<table id=a><tr><td>x</td></tr></table>" → "block table\n  block tbody\n    block tr\n      block td \"x\"";
       "<div id=b><span style=\"display:inline-flex\">x</span></div>" → "block div \"<span>\"\n  atomic span \"x\"" */
}
#[test] fn deep_nesting_is_capped() {
    /* Thread mit 1 MB Stack: 5000 verschachtelte <div>, innen "x": build + dump_boxes ab dem äußersten div
       laufen durch; Zeilenzahl ≤ 512; der Dump enthält "\"x\"".
       Ebenso 5000 verschachtelte <span>: eine einzige Zeile mit 5000 × "[span]" */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-layout --test box_tree`
Expected: Kompilierfehler (Crate leer)

- [ ] **Step 3: `tree.rs`, `text.rs`, `marker.rs`, `build.rs`, `dump.rs` implementieren**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-layout`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(layout): box tree with anonymous boxes, white-space processing and list markers"
```

---

### Task 5: Block-Layout und Margin-Collapsing

**Files:**
- Create: `crates/nexus-layout/src/layout.rs`, `src/block.rs`
- Modify: `src/tree.rs` (`Rect`, `element_rects`, `dump`), `src/dump.rs`, `src/lib.rs`, `tests/common/mod.rs`
- Test: `crates/nexus-layout/tests/block.rs`

**Interfaces:**
- Consumes: `BoxTree`, `LayoutBox`, `Geometry` aus Task 4.
- Produces:
  - `pub fn layout(tree: &mut BoxTree, viewport_w: f32, viewport_h: f32)` – läuft in `std::thread::scope` auf einem Thread mit 64 MiB Stack; schlägt das Starten fehl, direkt auf dem aktuellen Thread. Danach stehen alle `Geometry` in absoluten Koordinaten.
  - `#[derive(Clone, Copy, Debug, PartialEq)] pub struct Rect { pub x: f32, pub y: f32, pub width: f32, pub height: f32 }`
  - `impl Geometry { pub fn border_box(&self) -> Rect; pub fn content_box(&self) -> Rect }`
  - `impl BoxTree { pub fn element_rects(&self) -> HashMap<NodeId, Rect>` (Border-Boxen aller Elemente mit eigener Box; Task 6 ergänzt Inline-Elemente) `; pub fn dump(&self, doc: &Document, node: NodeId) -> String }` – wie `dump_boxes`, jede Zeile mit ` x,y wxh` (Border-Box, `{}`-Format) direkt nach Ebene und Name, z. B. `block div 0,0 100.5x20`, `anon 0,0 800x10 "x"`.
  - Intern für Task 6/7: `fn layout_inline(&mut self, ifc, container: BoxId, avail_w: f32) -> f32` (Höhe; in Task 5 ein Stub, der 0 liefert) und `fn layout_atomic(...)` (Task 7).
  - Test-Helfer: `pub struct Laid { pub doc: Document, pub styles: StyleMap, pub tree: BoxTree }`, `pub fn lay(html: &str) -> Laid` (Viewport 800 × 600), `pub fn lay_w(html: &str, w: f32) -> Laid`, `pub fn el(l: &Laid, id: &str) -> NodeId`, `pub fn rect(l: &Laid, id: &str) -> (f32, f32, f32, f32)`.

Ablauf:
- Wurzel (`html`): Containing Block = Viewport (Breite und definite Höhe). Positionen während des Layouts relativ zur Content-Box des Elternteils; am Ende ein iterativer Durchlauf (eigener Stack, Kinder nach Baumstruktur, nicht nach Index) zu absoluten Koordinaten, dabei `position: relative` (`left`, sonst `-right`; `top`, sonst `-bottom`; Prozent gegen Breite bzw. definite Höhe des Containing Blocks) für Block- und atomare Boxen.
- Breiten (CSS 2.1 §10.3.3): Padding und Margins in Prozent gegen die Breite des Containing Blocks; `box-sizing: border-box` zieht Padding und Border ab (nicht unter 0); `min-width`/`max-width` (min gewinnt); `auto`-Margins teilen den Rest, nie negativ; überbestimmt → Margin rechts passt sich an.
- Höhen (§10.6.3): `auto` = Inhalt; Prozent nur gegen eine definite Höhe des Containing Blocks (Viewport für die Wurzel), sonst `auto`; `min-height`/`max-height` ebenso.
- Margin-Collapsing mit Margin-Struts `{ pos: f32, neg: f32 }` (Wert = größte positive + kleinste negative): Geschwister; Elternteil mit erstem Kind (ohne Border/Padding oben, keine BFC-Wurzel); Elternteil mit letztem Kind (Höhe `auto`, ohne Border/Padding unten, keine BFC-Wurzel); leere Boxen (keine Zeilen, kein Border/Padding, Höhe `auto`/0, `min-height` 0) lassen Margins durch. BFC-Wurzeln: Wurzel, flow-root, inline-block, Floats, OOF, `overflow` ≠ visible, table, flex, grid und deren Tabellen-Teile.
- OOF-Block-Kinder: Position = aktueller Cursor + Strut, nehmen keinen Platz ein. Breite bis Task 7 wie ein Block.
- Jede aufgelöste Länge geht durch `clamp_len(v)`: nicht endlich → 0, sonst auf ±33 554 428 begrenzt.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn auto_width_fills_container() { /* <div id=a style="margin:0 10px;padding:5px;border:2px solid"> → (10, 0, 780, 14) */ }
#[test] fn auto_margins_center() { /* <div style="width:200px"><div id=a style="width:100px;margin:0 auto;height:10px"> → x 50 */ }
#[test] fn over_constrained_ignores_margin_right() { /* width:150px; margin-left:100px; margin-right:100px in 200 → x 100, w 150 */ }
#[test] fn auto_margins_never_negative() { /* width:300px; margin:0 auto in 200 → x 0 */ }
#[test] fn box_sizing() {
    /* width:100px;padding:10px;border:5px solid;box-sizing:border-box → w 100; ohne border-box → 130;
       width:10px;padding:10px;box-sizing:border-box → w 20 */
}
#[test] fn min_max_width() { /* width:50%;max-width:300px → 300; width:100px;min-width:500px;max-width:200px → 500 */ }
#[test] fn percentage_heights() {
    /* <div style="height:200px"><div id=a style="height:50%"> → h 100; ohne Elternhöhe → 0;
       <style>html,body{height:100%}</style><div id=c style="height:50%"> → 300 */
}
#[test] fn sibling_margins_collapse() { /* mb 20 / mt 30 → b.y 40; mb 20 / mt -5 → 25; mb -10 / mt -20 → -10 */ }
#[test] fn parent_and_first_child_collapse() {
    /* <div id=p style="margin-top:10px"><div id=c style="margin-top:20px;height:5px"> → p.y 20, c.y 20;
       mit padding-top:1px am Elternteil → p.y 10, c.y 31 */
}
#[test] fn parent_and_last_child_collapse() { /* <div id=p><div style="height:5px;margin-bottom:20px"></div></div><div id=n style="height:1px"> → p.h 5, n.y 25 */ }
#[test] fn empty_block_collapses_through() {
    /* <div style="height:1px"></div><div id=e style="margin:10px 0 30px"></div><div id=n style="height:1px;margin-top:20px"> → n.y 31 */
}
#[test] fn bfc_root_contains_margins() { /* display:flow-root bzw. overflow:hidden mit Kind margin-top:20px;height:5px → p.y 0, p.h 25 */ }
#[test] fn out_of_flow_takes_no_space() {
    /* <div style="height:10px"></div><div id=o style="position:absolute;height:50px"></div><div id=n style="height:1px"> → o.y 10, n.y 10 */
}
#[test] fn relative_offsets() { /* <div id=a style="position:relative;left:10px;top:5px;height:10px"></div><div id=b style="height:1px"> → a (10,5), b.y 10 */ }
#[test] fn extreme_values_stay_finite() {
    /* <div id=a style="width:1e30px;height:1e40px;margin-left:-1e40px;padding:1e30px"> → alle vier Werte endlich, w ≥ 33554428;
       Thread mit 1 MB Stack: 5000 verschachtelte <div> mit "x" → build + layout laufen durch, äußerstes div endlich */
}
#[test] fn dump_shows_geometry() { /* <div id=a style="width:100.5px;height:20px"> → tree.dump(&doc, a) == "block div 0,0 100.5x20" */ }
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-layout --test block`
Expected: Kompilierfehler (`layout` fehlt)

- [ ] **Step 3: `layout.rs` und `block.rs` implementieren**

Margin-Collapsing (das Verfahren, das die Tests festlegen, aber nicht vorgeben):
```
layout_flow(box) -> { content_height, top_strut (entweicht nach oben, falls Elternteil-erstes-Kind), bottom_strut, collapsed_through }
für jedes Kind c:
    strut.add(c.margin_top)
    r = layout(c)                       // rekursiv
    wenn c erstes-Kind-kollabiert: strut.merge(r.top_strut)
    wenn r.collapsed_through: c.y = cursor + strut.sum(); strut.add(c.margin_bottom); strut.merge(r.bottom_strut); weiter (Cursor bleibt)
    wenn noch kein Inhalt und box kollabiert mit erstem Kind: top_strut = strut; c.y = 0
    sonst: c.y = cursor + strut.sum()
    cursor = c.y + border_box_höhe(c); strut = Strut(c.margin_bottom) + r.bottom_strut (falls c letztes-Kind-kollabiert)
am Ende: kollabiert box mit letztem Kind → bottom_strut = strut, Höhe = cursor; sonst Höhe = cursor + strut.sum()
```

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-layout`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(layout): block layout with margin collapsing and box-sizing"
```

---

### Task 6: Inline-Layout und Zeilenumbruch

**Files:**
- Create: `crates/nexus-layout/src/inline.rs`
- Modify: `crates/nexus-text/Cargo.toml` (unicode-linebreak), `crates/nexus-text/src/lib.rs` (Umbruch-Möglichkeiten, Spec §5.2), `crates/nexus-layout/src/block.rs` (Stub ersetzen), `src/tree.rs`, `tests/common/mod.rs`
- Test: `crates/nexus-layout/tests/inline.rs`

**Interfaces:**
- Consumes: `InlineContent`, `ItemKind`, `LineMetrics` (Task 4), `layout_inline`-Aufrufstelle und `clamp_len` (Task 5).
- Produces:
  - `nexus_text::break_opportunities(text: &str, out: &mut Vec<(u32, bool)>)` (Byte-Position, Pflichtumbruch; dünne Hülle um `unicode_linebreak::linebreaks`, ohne den Pflichtumbruch am Textende)
  - `#[derive(Clone, Debug)] pub struct LineBox { pub x: f32, pub y: f32, pub width: f32, pub height: f32, pub baseline: f32, pub frags: Range<u32> }` (relativ zur Content-Box des IFC-Besitzers; `x` = Versatz durch Einzug und Ausrichtung, `width` = Inhaltsbreite ohne hängende Leerzeichen)
  - `#[derive(Clone, Debug)] pub struct Fragment { pub kind: FragKind, pub x: f32, pub y: f32, pub width: f32, pub height: f32 }` (relativ zur Content-Box des IFC-Besitzers)
  - `pub enum FragKind { Text { item: u32, glyphs: Range<u32>, spacing: f32 }, Box { item: u32 }, Atomic(BoxId) }` (`spacing` = Zusatzbreite pro Leerzeichen bei `justify`)
  - `impl BoxTree { pub fn lines(&self, node: NodeId) -> &[LineBox]; pub fn line_text(&self, node: NodeId, line: usize) -> String }` (Text der Text-Fragmente der Zeile ohne hängende Leerzeichen am Ende)
  - `element_rects` enthält jetzt auch Inline-Elemente: Vereinigung ihrer `Box`-Fragmente (Border-Box; Höhe = Inhaltsbereich + Padding/Border oben und unten).
  - Test-Helfer: `pub fn line_texts(l: &Laid, id: &str) -> Vec<String>`, `pub fn line_boxes(l: &Laid, id: &str) -> Vec<LineBox>`.

Ablauf:
- Umbruchmöglichkeiten: `nexus_text::break_opportunities(&ifc.text, …)`; `\u{FFFC}` (atomar) erlaubt Umbruch davor und danach; eine Möglichkeit vor Byte i gilt nur, wenn das Zeichen davor nicht `nowrap`/`pre` hat; `Break`-Items sind Pflichtumbrüche.
- Segmente zwischen Möglichkeiten: Breite = Glyphen-Breiten (Präfixsummen über die Cluster) + Kanten (Margin + Border + Padding, Prozent gegen die Breite des Containers) von Open/Close (nicht bei `cont`) + Margin-Box-Breite atomarer Boxen; dazu die Breite der hängenden Leerzeichen am Ende (bei `normal`, `nowrap`, `pre-line`, `pre-wrap`).
- Greedy: Ein Segment kommt in die Zeile, wenn `breite + seg.breite − seg.hängend ≤ verfügbar`; sonst neue Zeile; ist die Zeile leer, kommt es trotzdem hinein (Überlauf). Jede Zeile nimmt mindestens ein Segment, also kommt das Layout bei negativen Breiten voran. Laufzeit linear in der Textlänge.
- `text-indent` (Prozent gegen die Container-Breite) nur auf der ersten Zeile des IFC.
- Zeilenhöhe (CSS 2.1 §10.8, Blink): Strut aus `ifc.strut`; pro Inline-Box und Text: Inhaltsbereich A/D = gerundete Metriken; Leading L = line_height − (A + D); oben A + floor(L/2), unten D + (L − floor(L/2)). `vertical-align` relativ zur Grundlinie der Eltern-Inline-Box: baseline 0; sub `floor64(eltern_fs/5 + 1)` nach unten; super `floor64(eltern_fs/3 + 1)` nach oben; text-top/text-bottom an den Inhaltsbereich der Eltern; middle: Mitte auf Grundlinie − x-Höhe/2 der Eltern; Länge nach oben; Prozent × eigene line-height; top/bottom im zweiten Durchgang an die fertige Zeile.
- Leere Zeilen: Eine Zeile ohne Text, ohne erhaltenen Leerraum, ohne atomare Boxen, ohne `Break` und ohne Inline-Boxen mit Margin/Border/Padding ≠ 0 ist eine Phantom-Zeile und wird nicht gespeichert (Höhe 0). Eine Zeile mit `Break` zählt.
- `text-align`: start/left 0; end/right Rest; center `floor64(Rest/2)`; justify verteilt den Rest auf die Leerzeichen der Zeile (nicht auf der letzten Zeile und nicht vor einem `Break`); Rest < 0 → wie start.
- Text-Fragment pro (Text-Item ∩ Zeile): Breite = `ceil64(Summe)`, Höhe = A + D, y = Grundlinie − A. Box-Fragment pro (Inline-Element ∩ Zeile).
- Höhe des Containers = Summe der gespeicherten Zeilenhöhen.
- Offene Inline-Boxen (Open/Close, beliebig tief) werden mit einem eigenen `Vec`-Stack verwaltet, nie rekursiv.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn single_line_height_is_font_line_height() { /* <div id=a>xyz</div> → h 10, 1 Zeile, line_text "xyz"; <div><span id=s>xyz</span></div> → (0,0,30,10) */ }
#[test] fn greedy_wrapping() {
    /* width:50px "aaa bbb ccc ddd" → ["aaa","bbb","ccc","ddd"], h 40; width:75px → ["aaa bbb","ccc ddd"] */
}
#[test] fn long_word_overflows() { /* width:50px "aaaaaaaaaa b" → ["aaaaaaaaaa","b"], Zeile 0 width 100 */ }
#[test] fn nowrap_prevents_breaks() {
    /* width:50px;white-space:nowrap "aaa bbb ccc" → 1 Zeile;
       width:50px "aaa <span style=\"white-space:nowrap\">bbb ccc</span> ddd" → ["aaa","bbb ccc","ddd"] */
}
#[test] fn pre_pre_wrap_pre_line() {
    /* <pre id=a style="font-size:10px">a\nb\n\nc</pre> → 4 Zeilen, h 40;
       white-space:pre-wrap;width:50px "aaa   bbb" → ["aaa","bbb"];
       white-space:pre-line "a  b\n c" → ["a b","c"] */
}
#[test] fn br_lines() { /* "a<br><br>b" → 3 Zeilen h 30; "<br>" allein → h 10; "a<br> b" → line_text(1) == "b" */ }
#[test] fn text_align() {
    /* width:100px center <span id=s>ab</span> → s.x 40; right → 80; width:20px center "aaaa" → 0;
       width:100px;text-align:justify "aa bb <span id=s>cc</span> dd ee" → s.x 80, Zeile 1 x 0 */
}
#[test] fn text_indent() { /* width:100px;text-indent:20px "aaa bbb ccc" → Zeile 0 x 20 mit "aaa bbb", Zeile 1 x 0 */ }
#[test] fn line_height_and_half_leading() {
    /* line-height:20px <span id=s>x</span> → h 20, s.y 5; line-height:1.5 → h 15, s.y 2; line-height:0 → h 0, s.y -5 */
}
#[test] fn mixed_font_sizes() { /* <div id=a>x<span style="font-size:20px">y</span></div> → h 20 */ }
#[test] fn vertical_align_sub_super() {
    /* x<span id=s style="vertical-align:super">2</span> → h 14.328125, s.y 0;
       vertical-align:sub → h 13, s.y 3 */
}
#[test] fn vertical_align_top_text_top_length() {
    /* <span id=s style="font-size:20px;vertical-align:top"> → h 20, s.y 0;
       font-size:20px;vertical-align:text-top → h 20, s.y 0; vertical-align:5px (10 px Schrift) → h 15, s.y 0 */
}
#[test] fn empty_inlines_make_no_line() {
    /* <div id=a><span></span></div> → h 0; <div id=b> </div> → h 0; <div id=c><span style="padding:0 5px"></span></div> → h 10 */
}
#[test] fn inline_box_edges_take_space() {
    /* a<span id=s style="padding:0 5px;border-left:2px solid;margin-left:3px">b</span>c → s (13, 0, 22, 10), Zeile width 45 */
}
#[test] fn huge_unbreakable_text_is_linear() {
    /* width:100px, "a" × 100000 + " " + "b " × 20000 → 4001 Zeilen; Zeile 0 width 1000000 */
}
#[test] fn extreme_spacing_and_sizes_progress() {
    /* width:50px;letter-spacing:-1000px "aaa bbb" → ≥ 1 Zeile, alle Werte endlich;
       font-size:0 "abc" → h 0; line-height:1e30px → endlich; font-size:1e38px "abc" → alle Rechtecke endlich */
}
#[test] fn deep_inline_nesting_on_small_stack() {
    /* Thread mit 1 MB Stack: 5000 verschachtelte <span>, innen "x" → build + layout laufen durch, äußerstes span (0,0,10,10) */
}
#[test] fn mixed_white_space_modes() {
    /* width:60px "aa <span style=\"white-space:pre\">b   b</span> cc" → ["aa","b   b","cc"];
       <pre style="font-size:10px">a&#13;&#10;b</pre> → 2 Zeilen, line_text(0) == "a";
       white-space:pre-wrap;width:200px "a\tb" → line_text(0) == "a       b";
       "a <br> b" → ["a","b"] */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-layout --test inline`
Expected: Kompilierfehler (`lines` fehlt)

- [ ] **Step 3: `inline.rs` implementieren und den Stub in `block.rs` ersetzen**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-layout`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(layout): inline layout, line breaking, vertical-align and text-align"
```

---

### Task 7: Atomare Inline-Boxen, ersetzte Elemente, Marker

**Files:**
- Create: `crates/nexus-layout/src/atomic.rs`
- Modify: `src/build.rs` (natürliche Größen), `src/inline.rs` (Stub ersetzen), `src/block.rs` (Tabellen-Breite, OOF-Breite, Marker), `src/tree.rs`, `crates/nexus-css/src/ua.css`, `tests/common/mod.rs`
- Test: `crates/nexus-layout/tests/atomic.rs`

**Interfaces:**
- Consumes: `layout_atomic`-Aufrufstelle aus Task 6, `BoxKind::Replaced`, `Level::Marker`.
- Produces:
  - `pub(crate) fn natural_size(doc: &Document, node: NodeId, style: &ComputedStyle, metrics: &LineMetrics, fonts: &mut Fonts) -> (f32, f32)` (vom Box-Aufbau aufgerufen)
  - `fn intrinsic(&mut self, id: BoxId) -> (f32, f32)` (min-/max-content der Border-Box, Memo pro Layout-Lauf)
  - `impl BoxTree { pub fn marker_rect(&self, node: NodeId) -> Option<Rect> }`
  - Test-Helfer `pub fn marker(l: &Laid, id: &str) -> (f32, f32, f32, f32)`.

Regeln:
- Shrink-to-fit = min(max(min-content, verfügbar), max-content) für inline-block, Floats, OOF und `display: table` mit `width: auto`. min-content eines IFC = breitestes Segment (ohne hängende Leerzeichen); max-content = breiteste Zeile zwischen Pflichtumbrüchen; Block-Kinder: Maximum über die Kinder plus deren nicht-prozentuale Margins, Borders, Paddings; feste Breite gewinnt.
- Grundlinie eines Inline-Blocks: Grundlinie der letzten Zeile im Inhalt (auch in Nachfahren); keine Zeile oder `overflow` ≠ visible → untere Margin-Kante. Ersetzte Elemente: untere Margin-Kante.
- Floats: wie Inline-Block, aber immer `vertical-align: top`.
- OOF im IFC: Shrink-to-fit an der aktuellen Position in der Zeile, y = Zeilenoberkante, keine Breite in der Zeile.
- Ersetzte Größen (§10.3.2/§10.6.2): beide `auto` → natürliche Größe; eine Seite gesetzt → andere über das Seitenverhältnis, falls natürliche Breite und Höhe > 0, sonst natürliche Größe; min/max gelten.
- Natürliche Größen: img und input type=image 0 × 0; svg, iframe, video, canvas, embed, object 300 × 150; Text-`input` (ohne type, text, search, email, url, password, tel, number und unbekannte): Breite `size` (Standard 20, ungültig → 20) × 0.64 em, Höhe line-height(normal) + 2; input submit/button/reset: Breite des Beschriftungstexts (`value`, sonst „Submit“/„Reset“/leer), Höhe line-height(normal); checkbox/radio 13 × 13; textarea `cols` (20) × 0.55 em + 17, `rows` (2) × line-height(normal); select: breitester `option`-Text + 20, Höhe line-height(normal); meter 5 em × 1 em; progress 10 em × 1 em.
- UA-Regeln in `ua.css`: `input[type=checkbox i] { padding: 0; border: none; margin: 3px 3px 3px 4px; }` und `input[type=radio i] { padding: 0; border: none; margin: 3px 3px 0 5px; }`.
- Außen-Marker: Shrink-to-fit ohne Umbruch; rechte Kante = linke Kante der Content-Box der li; Grundlinie = Grundlinie der ersten Zeile der li (auch in Nachfahren-Blöcken); ohne Zeile oben an der Content-Box.

- [ ] **Step 1: Failing tests schreiben**

```rust
#[test] fn inline_block_shrinks_to_fit() {
    /* <div><span id=a style="display:inline-block">ab cd</span></div> → w 50, h 10;
       <div style="width:30px"><span id=b style="display:inline-block">ab cd</span></div> → w 30, h 20 */
}
#[test] fn inline_block_baseline_is_last_line() { /* <div id=a>x<span id=b style="display:inline-block">y<br>z</span></div> → a.h 20, b (10, 0, 10, 20) */ }
#[test] fn empty_inline_block_sits_on_baseline() { /* x<span style="display:inline-block;width:10px;height:50px"></span> → div h 52 */ }
#[test] fn vertical_align_middle_atomic() { /* x<span id=b style="display:inline-block;width:10px;height:30px;vertical-align:middle"> → div h 30, b.y 0 */ }
#[test] fn replaced_sizes() {
    /* <div id=a>x<img width=20 height=40></div> → h 42; <div><img id=b></div> → (0, 8, 0, 0);
       <svg id=c> → 300 × 150; <iframe id=d> → 304 × 154; <img id=e style="width:50px"> → 50 × 0 */
}
#[test] fn form_controls() {
    /* <input id=a> → w 176.6624 (±0.01), h 20; <input id=b type=checkbox> → (4, …, 13, 13) relativ zum div;
       <select id=s><option>abc</option><option>abcdef</option></select> → w 113.998 (±0.01), h 18;
       <meter id=m> → 50 × 10; <progress id=p> → 100 × 10 */
}
#[test] fn floats_are_top_aligned_atomics() { /* <div id=p><div id=f style="float:left;width:20px;height:30px"></div>text</div> → f (0,0,20,30), p.h 30 */ }
#[test] fn float_columns_sit_side_by_side() {
    /* <div style="width:200px"><div id=a style="float:left;width:50%">a</div> <div id=b style="float:left;width:50%">b</div></div>
       → a (0,0,100,10), b (100,0,100,10) */
}
#[test] fn out_of_flow_static_position_in_line() { /* <div>abc<span id=o style="position:absolute">xy</span><span id=d>d</span></div> → o (30,0,20,10), d.x 30 */ }
#[test] fn tables_shrink_to_fit() { /* <table id=t><tr><td>ab</td></tr></table> → w 22, h 12; mit style="margin:0 auto" → x 389 */ }
#[test] fn outside_marker_placement() { /* <ul style="margin:0;padding-left:40px"><li id=a>one</li></ul> → li (40,0,760,10), marker (20,0,20,10) */ }
#[test] fn marker_follows_first_descendant_line() { /* <ul style="margin:0"><li id=a><div style="padding-top:5px">x</div></li></ul> → marker.y 5 */ }
#[test] fn deep_inline_blocks_on_small_stack() {
    /* Thread mit 1 MB Stack: 600 verschachtelte <span style="display:inline-block">, innen "x" → build + layout laufen durch,
       äußerstes span w 10, h 10 */
}
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-layout --test atomic`
Expected: Kompilierfehler (`marker_rect` fehlt)

- [ ] **Step 3: `atomic.rs` implementieren, Stubs ersetzen, UA-Regeln ergänzen**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test -p nexus-layout -p nexus-css`
Expected: alle grün

- [ ] **Step 5: Commit**

```
git add -A && git commit -m "feat(layout): inline-blocks, replaced elements, shrink-to-fit and list markers"
```

---

### Task 8: Engine, `nexus-shot --layout/--rects`, Chrome-Messseite, Baseline

**Files:**
- Modify: `crates/nexus-engine/Cargo.toml` (nexus-text, nexus-layout), `crates/nexus-engine/src/lib.rs`, `apps/nexus-shot/Cargo.toml`, `apps/nexus-shot/src/main.rs`, `corpus/BASELINE.md`
- Create: `corpus/probe/flow.html`, `corpus/probe/compare.ps1`
- Test: `crates/nexus-engine/tests/page.rs`, `apps/nexus-shot/tests/cli.rs`

**Interfaces:**
- Consumes: `build_box_tree`, `layout`, `BoxTree::{dump, element_rects}` (Task 4–7), `Fonts` (Task 2).
- Produces:
  - `Timings` + `pub box_ms: f64, pub layout_ms: f64`; `Page` + `pub viewport: (f32, f32)` (aus dem `Device` beim Laden) und `pub boxes: Option<BoxTree>`.
  - `impl Page { pub fn layout(&mut self, fonts: &mut Fonts) }` (Box-Baum bauen, `layout`, Zeiten messen).
  - `impl BoxTree { pub fn line_count(&self) -> usize }`.
  - nexus-shot: `Fonts::system()` als Erstes (Scan läuft parallel zum Parsen), nach dem Laden `fonts.ready()` gemessen als `fonts_ms`; `--layout` gibt `dump` ab dem Wurzelelement aus; `--rects` gibt pro Element mit `id`-Attribut in Dokument-Reihenfolge `id x y w h` aus (`{}`-Format, Elemente ohne Rechteck fehlen); Statistikzeile ergänzt um `boxes= lines= fonts_ms= box_ms= layout_ms= faces=`.

Messseite: `flow.html` enthält die Fälle aus „Chrome-Referenzwerte“ als Elemente mit `id` (Schriften explizit gesetzt, `body { margin: 8px }`) und am Ende ein Skript, das für jedes `[id]` `id x y w h` aus `getBoundingClientRect()` in `<pre id="out">` schreibt (Nexus führt kein JS aus; `pre#out` bleibt leer). `compare.ps1`: Chrome headless (`--headless --disable-gpu --hide-scrollbars --window-size=1296,895 --user-data-dir=<Temp> --dump-dom`), Zeilen aus `pre#out` lesen; Nexus mit `cargo run --release -p nexus-shot -- corpus/probe/flow.html --rects`; pro `id` Abweichung von x, y, w, h; Ausgabe der Abweichler und `within 1px: N of M`. Die erste Chrome-Zeile `clientWidth` muss 1280 sein.

- [ ] **Step 1: Failing tests schreiben**

```rust
// crates/nexus-engine/tests/page.rs
#[test] fn layout_produces_boxes() {
    /* Page::load(b"<p id=a>hello</p>", …, &Device::DESKTOP); page.layout(&mut Fonts::from_static(&[testfont::test()], "Test"));
       element_rects()[a] == Rect { x: 8.0, y: 16.0, width: 1264.0, height: 16.0 }; timings.layout_ms ≥ 0 */
}
// apps/nexus-shot/tests/cli.rs
#[test] fn rects_option_prints_positions() { /* Datei mit <div id=a style="width:100px;height:20px"></div> → Zeile "a 8 8 100 20" */ }
#[test] fn layout_option_prints_box_tree() { /* --layout → Ausgabe enthält "block body" */ }
#[test] fn stats_include_layout_times() { /* Statistikzeile enthält "box_ms=", "layout_ms=", "lines=" */ }
```

- [ ] **Step 2: Laufen lassen, muss fehlschlagen**

Run: `cargo test -p nexus-engine -p nexus-shot`
Expected: Kompilierfehler bzw. FAIL (`layout` fehlt, `--rects` unbekannt)

- [ ] **Step 3: Engine und nexus-shot erweitern**

- [ ] **Step 4: Tests laufen lassen**

Run: `cargo test --workspace`
Expected: alle grün

- [ ] **Step 5: Messseite anlegen und vergleichen**

Run: `powershell -File corpus/probe/compare.ps1`
Expected: `within 1px: N of M` mit N/M ≥ 0.9; die drei Absatzhöhen (90/108/72) stimmen genau. Abweichungen, die bleiben, kommen mit Begründung in `BASELINE.md`.

- [ ] **Step 6: Korpus messen**

Run: `cargo build --release -p nexus-shot`, dann je Seite dreimal `target/release/nexus-shot corpus/<name>/index.html`
Expected: alle 5 Seiten ohne Fehler; Abschnitt „M3“ in `BASELINE.md` mit Median von boxes, lines, fonts_ms, box_ms, layout_ms, ram_mb und dem Ergebnis der Messseite.

- [ ] **Step 7: Commit**

```
git add -A && git commit -m "feat(engine): layout in Page; nexus-shot --layout/--rects; Chrome probe; M3 baseline"
```

---

## Abnahme für M3

- `cargo test --workspace` ist grün. `cargo build --workspace --release` läuft ohne Warnungen.
- Die Chrome-Messseite stimmt zu mindestens 90 % auf 1 px; Absatzhöhen genau.
- Alle 5 Korpus-Seiten laufen durch Box-Aufbau und Layout ohne Fehler, RAM unter 80 MB; Werte in `BASELINE.md`.
- `nexus-shot --layout` zeigt für Wikipedia einen plausiblen Box-Baum (Überschriften als Blöcke, Absätze mit mehreren Zeilen).
