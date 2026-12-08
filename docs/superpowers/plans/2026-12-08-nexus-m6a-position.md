# Nexus M6a: Absolute Positionierung – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `position: absolute/fixed` mit `top/right/bottom/left` gegen den richtigen Containing Block (CB), so dass
auf `www.wikipedia.org` die zehn Sprachen im Kreis stehen; Screenreader-Texte bleiben unsichtbar.

**Architecture:** Ansatz A des Designs. Beim Layout führt der `Layouter` einen Stapel der CBs (Padding-Box-Breite,
definite Padding-Box-Höhe) und legt absolute Boxen über eine neue Funktion `layout_out_of_flow` mit der CB-Breite
an. `layout_box` bekommt statt `shrink: bool` ein `Fit`, das Prozentbasis und verfügbare Breite trennt. Im
Abschlussdurchlauf `absolutize` trägt jeder Stapeleintrag das absolute CB-Rechteck; dort setzt `place_out_of_flow`
die Box nach den Offsets (Teilbaum folgt von selbst, weil Kinder und Fragmente relativ zum Elternelement liegen).
Die Screenreader-Regel sitzt in `nexus-paint` an der Stelle, über die Malen und Treffertest alle positionierten
Boxen finden (`positioned()`).

**Tech Stack:** Rust 1.95, Edition 2024 · nexus-css, nexus-layout, nexus-paint (M2–M5) · keine neuen Crates

**Spec:** `docs/superpowers/specs/2026-12-08-nexus-m6a-position-design.md` (M6a-Design, freigegeben) und
`docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (Grund-Spec). Beide lesen.

**Umfang:** M6a laut Design §2. Nicht in M6a: echtes Kleben von `fixed`/`sticky`, `overflow`/`clip` allgemein,
Inline-Elemente als CB, Neu-Umbrechen gestreckter Boxen, senkrechtes Zentrieren mit `margin: auto`, Bilder,
Floats, Tabellen.

## Global Constraints

- Windows 11, Rust 1.95 stable, Edition 2024. Keine neuen Crates, kein Netz in Tests.
- **Commits:** direkt auf `main`, nie pushen. Nur die Dateien des Tasks mit Pfad (`git add <pfade>`), nie
  `git add -A`. Nie stash, reset oder Branch wechseln (andere Sitzungen teilen den Checkout). Nachrichten enden
  mit `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Kein rustfmt; Handstil mit höchstens ~120 Spalten. Zeilenenden je Datei beibehalten: in `nexus-layout` sind
  `src/block.rs`, `src/inline.rs`, `src/lib.rs`, `src/tree.rs` CRLF; `src/atomic.rs`, `src/layout.rs`,
  `tests/block.rs`, `tests/common/mod.rs` LF; `nexus-paint` und `corpus/` LF. Neue Dateien LF.
- TDD: erst der fehlschlagende Test, dann der Code (superpowers:test-driven-development).
- Design §2 Anti-Ziele wörtlich: „Keine Panik, kein NaN, keine Endlosschleife, kein unbegrenzter Speicher, auch bei
  riesigen oder negativen Werten, tief verschachtelten CBs oder `calc()`-Ausdrücken. Keine Rekursion über den
  Box-Baum außerhalb des bestehenden Layout-Threads; die Nachbearbeitung läuft wie `absolutize` mit eigenem
  Stapel.“ Jede neue Koordinate läuft durch `clamp_len`.
- Ein Element mit `left: -9999px` darf nicht sichtbar werden und den Scrollbereich nicht nach links oder oben
  verschieben (`DisplayList::extent` bleibt bei x = 0, y = 0).
- CB (Design §6.1): Padding-Box des nächsten Vorfahren auf Block-Ebene oder atomar mit `position` ≠ `static`
  (`relative`, `absolute`, `fixed`, `sticky`); für `fixed` und ohne solchen Vorfahren der initiale CB
  (0, 0, Viewport-Breite, Viewport-Höhe).
- Screenreader-Regel (Design §6.5): `position` `absolute` oder `fixed`, `overflow_x` oder `overflow_y` ≠ `visible`,
  Rahmen-Box nach dem Nachlauf höchstens 1 × 1 px → weder gemalt noch getroffen, samt Teilbaum.
- Fertig heißt für jeden Task: `cargo test --workspace` grün, `cargo build --workspace` ohne Warnungen,
  `powershell -File corpus/probe/paint.ps1` „regions within tolerance: 29 of 29“ und
  `powershell -File corpus/probe/compare.ps1` „within 1px: 52 of 53“ (ab Task 4 die neue Zahl aus Task 4).

## Entscheidungen dieses Plans (Design §8)

- `Ruling:` Zentrieren mit `left:0;right:0;width:X;margin:0 auto` wird mitgenommen: Es fällt aus `block_width`
  gegen die Breite zwischen `left` und `right` ab (Task 1, Test in Task 2). Senkrechtes Zentrieren
  (`top:0;bottom:0;margin:auto`) nicht, `margin: auto` senkrecht zählt als 0.
- `Ruling:` Überbestimmt (`left`+`right`+`width`, `top`+`bottom`+`height`): `right` bzw. `bottom` wird ignoriert
  (CSS 2.1 §10.3.7/§10.6.4 für `ltr`).
- `Ruling:` Prozent-`height` und `min-/max-height` einer absoluten Box löst der Nachlauf immer neu gegen die
  Padding-Box-Höhe des CB auf (auch wenn das Layout sie schon kannte); das gleiche Ergebnis zweimal ist billiger als
  sich zu merken, ob es schon aufgelöst war. Ersetzte Boxen (`BoxKind::Replaced`) behalten ihre Höhe.
- `Ruling:` Die Screenreader-Regel sitzt nur in `nexus-paint` (eine Funktion in `build.rs`, benutzt von
  `build.rs` und `hit.rs`), keine Markierung im Layout.
- `Ruling:` Keine Korpus-Seite für das Portal (bräuchte einen Abruf von `www.wikipedia.org` mitten in der
  Ausführung); der Nutzer prüft es bei der Abnahme (Design §6.7 erlaubt das). Stattdessen bekommt
  `corpus/probe/flow.html` Fälle mit Positionierung, die `compare.ps1` gegen Chrome prüft (Task 4).
- `Ruling:` `nexus-shot --layout` gibt die CB-Zuordnung nicht aus (YAGNI).
- `Ruling:` `compare.ps1` misst nur `flow.html`. „Vorher und nachher je Seite“ (Design §6.7) heißt hier:
  `compare.ps1` vorher 52 von 53, nachher mit den neuen Fällen; je Korpus-Seite ein Augenvergleich mit
  `corpus/compare/shoot.ps1` vor Task 1 und nach Task 3.

## Review Focus

1. **Absolute Box mitten im Text** (`<p>ab<span style="position:absolute;right:0">`): Sie wird über den
   Inline-Vorlauf `layout_inline` → `layout_atomic` angelegt, nicht über `layout_children`. Erwartet: Breite und
   Lage kommen vom CB wie bei Blöcken. Getestet in Task 1 (`inline_ancestor_is_skipped`) und Task 2
   (`inline_static_position_with_right`).
2. **Shrink-to-fit-CB** (absolute Box in einem absoluten Element oder `inline-block`): Erwartet: CB-Breite ist
   dessen Padding-Box nach Shrink-to-fit; absolute Kinder tragen zu seiner Breite nichts bei. Getestet in Task 1
   (`shrink_to_fit_cb`).
3. **Prozent-Polster und -Ränder der absoluten Box** beziehen sich auf die CB-Breite, nicht auf das
   Elternelement. Getestet in Task 1 (`percent_width_and_padding_against_cb`).
4. **Grenze der Screenreader-Regel:** Bootstrap-artiges `.sr-only` (1 × 1, `margin:-1px`, `overflow:hidden`)
   verschwindet; 2 × 2 mit `overflow:hidden` und 1 × 1 mit `overflow:visible` werden weiter gemalt. Getestet in
   Task 3 (`screen_reader_text_is_not_painted`, `small_boxes_still_paint`).
5. **Extreme Werte:** `left:-9999px`, `top:-1e30px`, `calc()` mit 1e38. Erwartet: alle Koordinaten endlich, kein
   Panic, Scrollbereich beginnt bei 0,0 und wird nicht kleiner. Getestet in Task 2 (`extreme_offsets_stay_finite`)
   und Task 3 (`extent_ignores_boxes_left_and_above`).

## Vorlauf (Controller, vor Task 1)

- [ ] `cargo build --release -p nexus-shot`, dann
  `powershell -File corpus/compare/shoot.ps1 -Pages blog-post,news,mdn,wikipedia`; den Ordner `corpus/shots`
  (git-ignoriert) nach `<sdd-workspace>/shots-before/` kopieren. Erwartet: Exit-Code 0.

---

### Task 1: CB-Stapel und Breiten absoluter Boxen

**Files:**
- Create: `crates/nexus-layout/src/position.rs` (LF)
- Modify: `crates/nexus-layout/src/lib.rs` (CRLF; `mod position;`)
- Modify: `crates/nexus-layout/src/layout.rs` (LF; Feld `cbs` im `Layouter`)
- Modify: `crates/nexus-layout/src/block.rs` (CRLF; `layout_box`, `layout_children`)
- Modify: `crates/nexus-layout/src/atomic.rs` (LF; `layout_atomic`, Marker-Aufruf Zeile ~297)
- Test: `crates/nexus-layout/tests/position.rs` (neu, LF; `mod common; use common::*;`)

**Interfaces:**
- Produces (block.rs):
  ```rust
  /// How box sizes an `auto` width (CSS 2.1 §10.3.3, §10.3.7).
  #[derive(Clone, Copy, Debug)]
  pub(crate) enum Fit {
      /// Block in normal flow: fills the containing block; auto margins center.
      Block,
      /// Shrinks to fit a margin box `avail` px wide; auto margins are 0.
      Shrink(f32),
      /// Like `Block`, but in a space `avail` px wide instead of the containing block (absolute box with
      /// `left` and `right`): `auto` width fills it, auto margins center a given width.
      Fill(f32),
  }
  pub(crate) fn layout_box(&mut self, id: BoxId, cb_w: f32, cb_h: Option<f32>, fit: Fit) -> Flow
  ```
  `cb_w`/`cb_h` bleiben die Prozentbasis; `Fit::Shrink(avail)` ersetzt das bisherige `shrink = true` mit
  `avail = cb_w`; `Fit::Fill(avail)` rechnet `block_width(avail, …)`.
- Produces (layout.rs): `pub(crate) cbs: Vec<(f32, Option<f32>)>` im `Layouter` (Padding-Box-Breite, definite
  Padding-Box-Höhe), leer gestartet.
- Produces (position.rs):
  - `impl Layouter<'_> { pub(crate) fn layout_out_of_flow(&mut self, id: BoxId, avail_w: f32) }` — `avail_w` ist
    die Breite des Elternelements (für den Fall ohne `left`/`right`).
  - Der initiale CB beim Layout ist `(self.vw, Some(self.vh))`.

- [ ] **Step 1: Write the failing tests** in `tests/position.rs` (Viewport 800 × 600, `BASE`: Rand 0, jedes
  Zeichen 10 × 10 px; `rect` liefert die Rahmen-Box `(x, y, w, h)`):

```rust
#[test]
fn width_fills_between_left_and_right() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:10px;right:30px;padding:0 5px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a").2, 360.0);
}

#[test]
fn percent_width_and_padding_against_cb() {
    let l = lay("<div style=\"position:relative;width:400px;padding:0 50px\"><div style=\"width:100px\">\
                 <div id=a style=\"position:absolute;width:50%;padding-left:10%\"></div></div></div>");
    assert_eq!(rect(&l, "a").2, 300.0, "50 % and 10 % of the CB's padding box (500), not of the parent (100)");
}

#[test]
fn shrinks_against_cb_minus_left() {
    let l = lay("<div style=\"position:relative;width:300px\"><div style=\"width:50px\">\
                 <div id=a style=\"position:absolute;left:100px\">aaa bbb ccc ddd eee fff</div></div></div>");
    assert_eq!(rect(&l, "a").2, 200.0);
}

#[test]
fn without_offsets_shrinks_against_parent() {
    let l = lay("<div style=\"position:relative;width:300px\"><div style=\"width:50px\">\
                 <div id=a style=\"position:absolute\">aaa bbb ccc ddd eee fff</div></div></div>");
    assert_eq!(rect(&l, "a").2, 50.0);
}

#[test]
fn fixed_and_no_positioned_ancestor_use_viewport() {
    let l = lay("<div style=\"position:relative;width:100px\"><div id=f style=\"position:fixed;width:50%\"></div></div>\
                 <div style=\"width:100px\"><div id=a style=\"position:absolute;width:50%\"></div></div>");
    assert_eq!(rect(&l, "f").2, 400.0);
    assert_eq!(rect(&l, "a").2, 400.0);
}

#[test]
fn inline_ancestor_is_skipped() {
    let l = lay("<div style=\"position:relative;width:300px\"><span style=\"position:relative\">x\
                 <span id=a style=\"position:absolute;width:50%\"></span></span></div>");
    assert_eq!(rect(&l, "a").2, 150.0);
}

#[test]
fn shrink_to_fit_cb() {
    let l = lay("<div style=\"position:absolute;padding:0 10px\"><div style=\"width:80px\"></div>\
                 <div id=a style=\"position:absolute;width:50%\"></div></div>");
    assert_eq!(rect(&l, "a").2, 50.0, "CB is the shrunk padding box 100; the absolute child adds nothing");
}

#[test]
fn sticky_is_a_cb() {
    let l = lay("<div style=\"position:sticky;width:200px\"><div id=a style=\"position:absolute;width:50%\"></div></div>");
    assert_eq!(rect(&l, "a").2, 100.0);
}

#[test]
fn percent_height_against_definite_cb() {
    let l = lay("<div style=\"position:relative;height:200px;padding:10px 0\">\
                 <div id=a style=\"position:absolute;height:50%\"></div></div>");
    assert_eq!(rect(&l, "a").3, 110.0, "50 % of the padding box height 220");
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p nexus-layout --test position`
Expected: FAIL, unter anderem `width_fills_between_left_and_right` (heute Shrink-to-fit gegen das Elternelement)
und `percent_width_and_padding_against_cb`.

- [ ] **Step 3: Implement `Fit` and the CB stack in `block.rs`/`layout.rs`**

`layout_box` nimmt `fit: Fit`. Breite: `Fit::Block` → `block_width(cb_w, …)` wie heute; `Fit::Fill(avail)` →
`block_width(avail, …)`; `Fit::Shrink(avail)` → wie das heutige `shrink` mit `shrink_to_fit(id, avail − margins −
h_edges)`. Tabellen in normalem Fluss shrinken weiter (heutiges `r.display == Display::Table` gegen `cb_w`). Ist
`r.position != Position::Static`, legt `layout_box` nach der Breite und vor den Kindern
`(w + padding[1] + padding[3], definite.map(|h| h + padding[0] + padding[2]))` auf `self.cbs` und nimmt es nach den
Kindern wieder ab (kein früher Rücksprung dazwischen). Inline-Boxen laufen nie durch `layout_box`; deshalb werden
Inline-Vorfahren von selbst übersprungen. Bisherige Aufrufer: `layout_block` → `Fit::Block`;
`atomic.rs` Marker (`layout_box(m, cb_w, None, true)`) → `Fit::Shrink(cb_w)`.

- [ ] **Step 4: Implement `layout_out_of_flow` in `position.rs`**

CB: `position: fixed` oder leerer Stapel → `(self.vw, Some(self.vh))`, sonst `*self.cbs.last()`. `left` = `size(inset[3],
Some(cb_w))`, `right` = `size(inset[1], Some(cb_w))`. `Fit`: beide gesetzt → `Fill(cb_w − left − right)`; nur
`left` → `Shrink(cb_w − left)`; nur `right` → `Shrink(cb_w − right)`; keins → `Shrink(avail_w)`. Dann
`self.layout_box(id, cb_w, cb_h, fit)` (Prozente von Breite, Rändern, Polster, Höhe gegen den CB).
Aufrufer: `block.rs::layout_children` (Out-of-flow-Zweig, statt `layout_box(c, w, cb_h, true)`; die statische
Lage bleibt wie heute) und `atomic.rs::layout_atomic` (für `Level::OutOfFlow` statt `layout_box`; Floats und
atomare Boxen weiter `Fit::Shrink(cb_w)`), damit der Inline-Vorlauf denselben Weg nimmt.

- [ ] **Step 5: Run the tests**

Run: `cargo test -p nexus-layout`
Expected: PASS, auch die bisherigen (`out_of_flow_takes_no_space`, `out_of_flow_static_position_in_line`).

- [ ] **Step 6: Workspace and probes**

Run: `cargo test --workspace`; `cargo build --workspace`; `powershell -File corpus/probe/paint.ps1`;
`powershell -File corpus/probe/compare.ps1`
Expected: grün, 0 Warnungen, „29 of 29“, „within 1px: 52 of 53“.

- [ ] **Step 7: Commit**

```bash
git add crates/nexus-layout/src/position.rs crates/nexus-layout/src/lib.rs crates/nexus-layout/src/layout.rs \
  crates/nexus-layout/src/block.rs crates/nexus-layout/src/atomic.rs crates/nexus-layout/tests/position.rs
git commit -m "feat(layout): containing blocks for absolute boxes, widths against them"
```

---

### Task 2: Nachlauf – Offsets, Strecken, Prozent-Höhe, Portal

**Files:**
- Modify: `crates/nexus-layout/src/layout.rs` (LF; `absolutize`)
- Modify: `crates/nexus-layout/src/position.rs` (LF)
- Test: `crates/nexus-layout/tests/position.rs`

**Interfaces:**
- Consumes: `Fit`, `layout_out_of_flow`, `cbs` aus Task 1; `size`, `max_size`, `edges`, `border_box_height`
  (block.rs); `Rect` (nexus-layout), `Geometry::border_box/content_box`.
- Produces (position.rs): `impl Layouter<'_> { pub(crate) fn place_out_of_flow(&mut self, id: BoxId, cb: Rect) }`
  — setzt Höhe und Lage einer `Level::OutOfFlow`-Box, deren `geo.x/y` schon absolut (statische Lage) sind.
- Produces (layout.rs): Der Stapel von `absolutize` trägt zusätzlich `cb: Rect` (absolute Padding-Box des CB);
  Start `Rect { x: 0, y: 0, width: vw, height: vh }`.

- [ ] **Step 1: Write the failing tests** in `tests/position.rs` (`approx(a, b)` = `(a - b).abs() < 0.01`, als
  Hilfsfunktion in der Testdatei):

```rust
#[test]
fn offsets_against_cb_padding_box() {
    let l = lay("<div style=\"height:20px\"></div>\
                 <div style=\"position:relative;margin-left:50px;width:300px;height:200px;padding:10px;border:5px solid\">\
                 <div id=a style=\"position:absolute;left:10px;top:20px;width:40px;height:30px;margin:3px\"></div>\
                 <div id=b style=\"position:absolute;right:0;bottom:0;width:40px;height:30px\"></div></div>");
    assert_eq!(rect(&l, "a"), (68.0, 48.0, 40.0, 30.0));
    assert_eq!(rect(&l, "b"), (335.0, 215.0, 40.0, 30.0));
}

#[test]
fn percent_offsets() {
    let l = lay("<div style=\"position:relative;width:400px;height:200px\">\
                 <div id=a style=\"position:absolute;left:25%;top:10%;width:10px;height:10px\"></div>\
                 <div id=b style=\"position:absolute;right:50%;bottom:50%;width:10px;height:10px\"></div></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (100.0, 20.0));
    assert_eq!((rect(&l, "b").0, rect(&l, "b").1), (190.0, 90.0));
}

#[test]
fn left_and_right_fill() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:10px;right:30px;padding:0 5px;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a"), (10.0, 0.0, 360.0, 10.0));
}

#[test]
fn top_and_bottom_stretch() {
    let l = lay("<div style=\"position:relative;height:200px\">\
                 <div id=a style=\"position:absolute;top:20px;bottom:30px;padding:5px;width:10px\">\
                 <div id=c style=\"height:1px\"></div></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 20.0, 20.0, 150.0));
    assert_eq!(rect(&l, "c").1, 25.0, "children keep their place in the box");
}

#[test]
fn percent_height_resolves_after_layout() {
    let l = lay("<div style=\"position:relative\"><div style=\"height:120px\"></div>\
                 <div id=a style=\"position:absolute;top:0;left:0;width:100%;height:100%\"></div></div>");
    assert_eq!(rect(&l, "a"), (0.0, 0.0, 800.0, 120.0));
}

#[test]
fn fixed_and_no_ancestor_use_initial_cb() {
    let l = lay("<div style=\"position:relative;margin-top:100px;height:50px\">\
                 <div id=f style=\"position:fixed;bottom:0;right:0;width:10px;height:10px\"></div></div>\
                 <div id=a style=\"position:absolute;bottom:10px;left:0;width:10px;height:10px\"></div>");
    assert_eq!((rect(&l, "f").0, rect(&l, "f").1), (790.0, 590.0));
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (0.0, 580.0));
}

#[test]
fn nested_absolute_uses_moved_cb() {
    let l = lay("<div style=\"position:absolute;left:100px;top:50px;width:200px;height:100px\">\
                 <div id=i style=\"position:absolute;right:10px;bottom:10px;width:20px;height:20px\"></div></div>");
    assert_eq!((rect(&l, "i").0, rect(&l, "i").1), (270.0, 120.0));
}

#[test]
fn relative_cb_moves_its_absolute_children() {
    let l = lay("<div style=\"position:relative;left:40px;top:10px;width:200px;height:100px\">\
                 <div id=a style=\"position:absolute;left:5px;bottom:5px;width:10px;height:10px\"></div></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (45.0, 95.0));
}

#[test]
fn content_moves_along() {
    let l = lay("<div style=\"position:relative;width:300px;height:100px\">\
                 <div id=a style=\"position:absolute;left:50px;top:20px\"><span id=s>ab</span><div id=c>c</div></div></div>");
    assert_eq!((rect(&l, "s").0, rect(&l, "s").1), (50.0, 20.0));
    assert_eq!((rect(&l, "c").0, rect(&l, "c").1), (50.0, 30.0));
}

#[test]
fn static_axis_is_kept() {
    let l = lay("<div style=\"position:relative;width:300px;height:100px\"><div style=\"height:30px\"></div>\
                 <div id=a style=\"position:absolute;left:50px;width:10px;height:10px\"></div></div>");
    assert_eq!((rect(&l, "a").0, rect(&l, "a").1), (50.0, 30.0));
}

#[test]
fn inline_static_position_with_right() {
    let l = lay("<div style=\"position:relative;width:300px;height:100px\"><p style=\"margin:0\">ab\
                 <span id=a style=\"position:absolute;right:0;width:30px;height:10px\"></span></p></div>");
    assert_eq!(rect(&l, "a"), (270.0, 0.0, 30.0, 10.0));
}

#[test]
fn centered_with_auto_margins() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:0;right:0;width:100px;margin:0 auto;height:10px\"></div></div>");
    assert_eq!(rect(&l, "a").0, 150.0);
}

#[test]
fn over_constrained_ignores_right_and_bottom() {
    let l = lay("<div style=\"position:relative;width:400px;height:100px\">\
                 <div id=a style=\"position:absolute;left:10px;right:10px;width:50px;top:10px;bottom:10px;height:20px\">\
                 </div></div>");
    assert_eq!(rect(&l, "a"), (10.0, 10.0, 50.0, 20.0));
}

#[test]
fn extreme_offsets_stay_finite() {
    let l = lay("<div id=a style=\"position:absolute;left:-9999px;top:-1e30px;width:10px;height:10px\"></div>\
                 <div id=b style=\"position:absolute;left:calc(1e38px + 1e38px);top:calc(100% * 1e30);\
                 bottom:-1e38px;width:1e30px\"></div>");
    assert_eq!(rect(&l, "a").0, -9999.0);
    for id in ["a", "b"] {
        let (x, y, w, h) = rect(&l, id);
        assert!(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite(), "{id}: {:?}", rect(&l, id));
    }
}

#[test]
fn portal_languages_stand_in_a_circle() {
    // The centre of www.wikipedia.org (CSS from 2026-12-08); rem = 16 px.
    let css = "<style>.cf{position:relative;height:32.5rem;width:54.6rem;max-width:100%;margin:0 auto}\
               .lang{position:absolute;width:15.6rem}\
               #l1{top:0;right:60%}#l2{top:0;left:60%}#l3{top:20%;right:70%}#l4{top:20%;left:70%}\
               #l5{top:40%;right:72%}#l6{top:40%;left:72%}#l7{top:60%;right:70%}#l8{top:60%;left:70%}\
               #l9{top:80%;right:60%}#l10{top:80%;left:60%}</style>";
    let langs: String = (1..=10).map(|i| format!("<div id=l{i} class=lang>Sprache</div>")).collect();
    let l = lay_w(&format!("{css}<div id=cf class=cf>{langs}</div>"), 1000.0);
    let (cx, cy, cw, ch) = rect(&l, "cf");
    assert!(approx(cw, 873.6) && approx(ch, 520.0), "rem is 16 px: {cw} × {ch}");
    // (id, top %, Some(left %) or None for right %, right % else)
    let want = [(1, 0.0, None, 0.60), (2, 0.0, Some(0.60), 0.0), (3, 0.2, None, 0.70), (4, 0.2, Some(0.70), 0.0),
                (5, 0.4, None, 0.72), (6, 0.4, Some(0.72), 0.0), (7, 0.6, None, 0.70), (8, 0.6, Some(0.70), 0.0),
                (9, 0.8, None, 0.60), (10, 0.8, Some(0.60), 0.0)];
    for (i, top, left, right) in want {
        let (x, y, w, _) = rect(&l, &format!("l{i}"));
        let wx = match left { Some(p) => cx + cw * p, None => cx + cw * (1.0 - right) - 249.6 };
        assert!(approx(w, 249.6) && approx(x, wx) && approx(y, cy + ch * top), "l{i}: {x},{y} want {wx},{}", cy + ch * top);
    }
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p nexus-layout --test position`
Expected: FAIL, die neuen Tests (Offsets werden noch ignoriert); die Tests aus Task 1 bleiben grün.

- [ ] **Step 3: Carry the CB rect in `absolutize`**

Jeder Stapeleintrag bekommt `cb: Rect`. Nach der eigenen Lage einer Box (Ursprung + `relative_offset`, bei
`Level::OutOfFlow` danach `place_out_of_flow(id, cb)` mit `cb` = initialer CB bei `position: fixed`) gilt für ihre
Kinder: Ist die Box positioniert (`position != Static`), ist `cb` ihre Padding-Box (Rahmen-Box minus `border`),
sonst das geerbte `cb`. Die Kinder bekommen ihre Ursprünge wie heute aus der (jetzt verschobenen) Content-Box, damit
folgt der Teilbaum ohne eigenen Schritt. Für Kinder einer absoluten Box gilt deren Höhe als definit (für
`relative`-Prozente der Kinder), wenn `place_out_of_flow` sie gesetzt hat.

- [ ] **Step 4: Implement `place_out_of_flow` in `position.rs`**

Reihenfolge Höhe, dann x, dann y; alle Werte durch `clamp_len`. `geo.x/y` ist die Rahmen-Box, `bbw`/`bbh` ihre
Breite/Höhe, `m` = `geo.margin`, `[top, right, bottom, left]` = `inset` (waagerecht gegen `cb.width`, senkrecht
gegen `cb.height`):
- Höhe (nicht bei `BoxKind::Replaced`): `height` mit Prozentanteil → `size(height, Some(cb.height))` (mit
  `box-sizing`); sonst `height: auto` mit `top` und `bottom` → `cb.height − top − bottom − m[0] − m[2] −
  senkrechte Polster und Rahmen`, mindestens 0; sonst die Höhe aus dem Layout. Danach `min-/max-height` gegen
  `cb.height` (min gewinnt).
- x: `left` gesetzt → `cb.x + left + m[3]`; sonst `right` gesetzt → `cb.x + cb.width − right − m[1] − bbw`; sonst
  bleibt die statische Lage.
- y: `top` gesetzt → `cb.y + top + m[0]`; sonst `bottom` gesetzt → `cb.y + cb.height − bottom − m[2] − bbh`;
  sonst statisch.

- [ ] **Step 5: Run the tests**

Run: `cargo test -p nexus-layout`
Expected: PASS.

- [ ] **Step 6: Workspace and probes**

Run: `cargo test --workspace`; `cargo build --workspace`; `powershell -File corpus/probe/paint.ps1`;
`powershell -File corpus/probe/compare.ps1`
Expected: grün, 0 Warnungen, „29 of 29“, „within 1px: 52 of 53“. Fällt ein Test in `nexus-paint` (etwa
`tests/text.rs` mit `position:absolute;top:100px`), weil die Box jetzt bei `top` steht: Erwartung im Test an die
neue, richtige Lage anpassen und im Bericht nennen.

- [ ] **Step 7: Commit**

```bash
git add crates/nexus-layout/src/layout.rs crates/nexus-layout/src/position.rs crates/nexus-layout/tests/position.rs
git commit -m "feat(layout): place absolute and fixed boxes by top, right, bottom and left"
```

---

### Task 3: Malen und Treffertest – Screenreader-Texte, Scrollbereich

**Files:**
- Modify: `crates/nexus-paint/src/build.rs` (LF; neue Funktion, `positioned()`)
- Modify: `crates/nexus-paint/src/hit.rs` (LF; `positioned()`)
- Test: `crates/nexus-paint/tests/display.rs`, `crates/nexus-paint/tests/hit.rs`

**Interfaces:**
- Consumes: Lagen aus Task 2 (Rahmen-Box nach dem Nachlauf).
- Produces (build.rs): `pub(crate) fn screen_reader_only(b: &LayoutBox) -> bool` — die Regel aus den Global
  Constraints (`Position::Absolute | Position::Fixed`, `overflow_x` oder `overflow_y` ≠ `Overflow::Visible`,
  Rahmen-Box `width <= 1.0 && height <= 1.0`).

- [ ] **Step 1: Write the failing tests**

In `tests/display.rs` (mit `build(html, 800.0, 600.0)` aus `common`):

```rust
#[test]
fn screen_reader_text_is_not_painted() {
    let html = "<div style=\"position:relative;height:50px\">\
                <a style=\"position:absolute;width:1px;height:1px;margin:-1px;padding:0;border:0;overflow:hidden;\
                background:#f00\">Zum Inhalt springen\
                <span style=\"position:absolute;width:5px;height:5px;background:#0f0\"></span></a></div>";
    let (l, _) = build(html, 800.0, 600.0);
    assert!(!l.items.iter().any(|i| matches!(i, Item::Text { .. })), "{:#?}", l.items);
    let d = lines(html);
    assert!(d.iter().all(|l| !l.contains("#ff0000ff") && !l.contains("#00ff00ff")), "{d:#?}");
}

#[test]
fn small_boxes_still_paint() {
    for style in ["width:2px;height:2px;overflow:hidden", "width:1px;height:1px;overflow:visible",
                  "position:relative;width:1px;height:1px;overflow:hidden"] {
        let html = format!("<div style=\"position:absolute;{style};background:#f00\"></div>");
        let (l, _) = build(&html, 800.0, 600.0);
        assert!(l.items.iter().any(|i| matches!(i, Item::Rect { .. })), "{style}");
    }
}

#[test]
fn extent_ignores_boxes_left_and_above() {
    let (l, _) = build("<div style=\"height:100px\"></div>\
                        <div style=\"position:absolute;left:-9999px;top:-500px;width:10px;height:10px;background:#000\">\
                        </div>", 800.0, 600.0);
    assert_eq!((l.extent.x, l.extent.y, l.extent.width, l.extent.height), (0.0, 0.0, 800.0, 100.0));
    let (l, _) = build("<div style=\"position:absolute;top:1000px;height:10px;width:10px;background:#000\"></div>",
                       800.0, 600.0);
    assert_eq!(l.extent.height, 1010.0);
}
```

In `tests/hit.rs`:

```rust
#[test]
fn screen_reader_text_is_not_hit() {
    let html = "<div id=p style=\"height:50px\"><a id=l href=#x style=\"position:absolute;left:0;top:0;\
                width:1px;height:1px;overflow:hidden\">Skip</a></div>";
    assert_eq!(hit(html, 0.5, 0.5).as_deref(), Some("p"));
}
```

(In `small_boxes_still_paint` Fall 3 überschreibt `position:relative` das `absolute` davor: nicht absolut, also
gemalt.)

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p nexus-paint --test display --test hit`
Expected: FAIL `screen_reader_text_is_not_painted` und `screen_reader_text_is_not_hit`; die übrigen dürfen schon
grün sein (sie halten das Verhalten fest).

- [ ] **Step 3: Implement `screen_reader_only` and skip in both `positioned()`**

In `build.rs::positioned` und `hit.rs::positioned`: eine Box mit `screen_reader_only` wird weder in `found`
aufgenommen noch wird in sie abgestiegen. Alle absoluten Boxen sind zurückgestellt und werden nur über
`positioned()` gefunden; damit fehlen sie samt Teilbaum in Malen, `text_bottom`, Scrollbereich und Treffertest.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p nexus-paint`
Expected: PASS.

- [ ] **Step 5: Workspace and probes**

Run: `cargo test --workspace`; `cargo build --workspace`; `powershell -File corpus/probe/paint.ps1`;
`powershell -File corpus/probe/compare.ps1`
Expected: grün, 0 Warnungen, „29 of 29“, „within 1px: 52 of 53“.

- [ ] **Step 6: Commit**

```bash
git add crates/nexus-paint/src/build.rs crates/nexus-paint/src/hit.rs crates/nexus-paint/tests/display.rs \
  crates/nexus-paint/tests/hit.rs
git commit -m "feat(paint): leave out screen-reader-only boxes when painting and hit testing"
```

---

### Task 4: Chrome-Proben, Korpus-Vergleich, BASELINE, Übergabe

**Files:**
- Modify: `corpus/probe/flow.html` (LF)
- Modify: `corpus/BASELINE.md` (LF; neuer Abschnitt `## M6a – Absolute Positionierung`)
- Modify: `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md` (M6a erledigt, Abnahme-Punkte)

**Interfaces:**
- Consumes: alles aus Task 1–3; die Bilder aus dem Vorlauf unter `<sdd-workspace>/shots-before/`.

- [ ] **Step 1: Add positioning cases to `flow.html`** vor dem Kommentar zu `<pre id=out>`, unter
  `<!-- Absolute positioning: the case is the containing block -->`, je in `<div class=case style="position:relative">`
  (außer `rel-cb` und `sticky-cb`, die selbst CB sind, in einer normalen `.case`):
  - `abs-right`: `right:0;top:10px;width:50px;height:20px`
  - `abs-pct`: `left:25%;top:10%;width:10%;height:20px`
  - `abs-fill`: `left:10px;right:30px;top:0;height:20px`
  - `abs-stretch`: `top:20px;bottom:30px;left:0;width:40px`
  - `abs-outer` (`left:100px;top:20px;width:300px;height:100px;padding:10px`) mit `abs-inner`
    (`right:10%;bottom:0;width:20px;height:20px`)
  - `rel-cb` (`position:relative;left:40px;top:10px;width:200px;height:100px`) mit `abs-in-rel`
    (`position:absolute;left:5px;bottom:5px;width:10px;height:10px`)
  - `sticky-cb` (`position:sticky;margin-top:30px;height:100px`) mit `abs-in-sticky`
    (`position:absolute;top:0;right:0;width:10px;height:10px`)
  - `abs-center`: `left:0;right:0;width:100px;margin:0 auto;top:0;height:10px`
  - `abs-shrink`: `left:20px;top:0`, Inhalt `Shrink me`
  - `abs-inline`: `<p style="margin:0">ab<span id=abs-inline style="position:absolute;right:0;top:0;width:30px;
    height:10px"></span></p>`
  Kein `fixed` mit `bottom` (Viewport-Höhen von Chrome und Nexus unterscheiden sich).

- [ ] **Step 2: Run the probes**

Run: `powershell -File corpus/probe/compare.ps1`; `powershell -File corpus/probe/paint.ps1`
Expected: „within 1px: 65 of 66“ (52 + 13 neue Ids, nur `cb-line` daneben) und „29 of 29“. Weicht eine neue Id ab:
Ursache suchen und in Task 1–3 beheben (mit Test), nicht die Probe ändern; nur echte Schriftunterschiede bei
`abs-shrink` dürfen als begründete Abweichung in BASELINE stehen.

- [ ] **Step 3: Eye comparison per page**

Run: `cargo build --release -p nexus-shot`; `powershell -File corpus/compare/shoot.ps1 -Pages blog-post,news,mdn,wikipedia`
Expected: Exit-Code 0. Die Nexus-Bilder mit `<sdd-workspace>/shots-before/` vergleichen (Bilder ansehen) und je
Seite festhalten: was jetzt anders steht, ob etwas schlimmer übereinanderliegt, ob vorher versteckte
Screenreader-Texte oder Sprungmarken sichtbar wurden (Design §7.2: darf nicht sein). Eine Verschlechterung ohne
Begründung als Verbesserung ist ein Fehler für Task 1–3, kein BASELINE-Eintrag.

- [ ] **Step 4: Write BASELINE section `## M6a – Absolute Positionierung`**

Inhalt: Testzahl von `cargo test --workspace`; `paint.ps1` 29 von 29; `compare.ps1` vorher 52 von 53, nachher
die Zahl aus Step 2 mit den neuen Ids; der Augenvergleich je Seite aus Step 3; bekannte Lücken: `fixed` scrollt
mit (Entscheidung des Nutzers 2026-12-08), reine Höhenänderung des Fensters layoutet `fixed` nicht neu (R16),
Inline-Elemente sind kein CB, gestreckte Boxen setzen ihre Kinder nicht neu, kein senkrechtes Zentrieren mit
`margin: auto`, `clip`/`clip-path` nicht geparst (nur die 1×1-Regel). Abnahme durch den Nutzer offen (Design §7).

- [ ] **Step 5: Update the hand-over**

In `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`: M6a als umgesetzt vermerken, die drei
Abnahme-Punkte aus Design §7 als offene Prüfung des Nutzers aufnehmen; „Schritt 2: M6 (Bilder) planen“ wird M6b.

- [ ] **Step 6: Commit**

```bash
git add corpus/probe/flow.html corpus/BASELINE.md docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md
git commit -m "docs(corpus): M6a positioning probes, baseline and hand-over"
```
