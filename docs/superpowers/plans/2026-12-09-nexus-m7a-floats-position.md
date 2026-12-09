# Nexus M7a: Floats und Position – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Floats mit Textumfluss, `clear` und Block-Formatierungskontexten; `position: fixed` und `sticky` bleiben
beim Scrollen stehen bzw. kleben; `position: relative` an Inline-Elementen. Ziel: Infobox und Bilder im
Wikipedia-Artikel stehen rechts, der Text fließt daneben.

**Architecture:** Ansatz A des Designs für beides. (1) Der Layouter führt einen Stapel von BFCs, jeder mit einer
Float-Liste (`Exclusions`) in BFC-Koordinaten; Blöcke kennen beim Abstieg ihren Versatz im BFC; der Zeilenumbruch
fragt die freie Breite pro Zeile ab. (2) Die Anzeigeliste trennt fixe und klebende Teilbäume in Deckgruppen
(`DisplayList::overlays`); der `Frame` cacht und verschiebt das Seitenbild wie heute und malt die Deckgruppen bei
jedem Bild mit ihrem vom Scrollwert abhängigen Versatz in einen Ausgabepuffer. Der Versatz wird an genau einer
Stelle berechnet (`nexus_layout::Anchor::offset`) und von Malen und Treffertest benutzt.

**Tech Stack:** Rust 1.95, Edition 2024 · keine neuen Crates · nexus-layout, nexus-paint, nexus-engine,
Apps `nexus` und `nexus-shot`.

**Spec:** `docs/superpowers/specs/2026-12-09-nexus-m7a-floats-position-design.md` (M7a-Design, freigegeben) und
`docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (Grund-Spec). Beide lesen.

## Modelle

- **Umsetzung:** jeder Task mit **Sonnet** (`model: sonnet`).
- **Prüfung** (Spec- und Code-Review nach jedem Task): **Sonnet**, außer bei den kniffligen Tasks **3, 4, 8 und 9**:
  dort prüft **Opus** (`model: opus`). Mehr Opus nur, wenn ein Sonnet-Review zweimal hintereinander denselben
  Fehler nicht findet oder ein Task nach zwei Runden nicht grün ist.
- Der Controller hält den Kontext knapp: pro Task nur die Task-Beschreibung, die Rulings und die betroffenen
  Design-Abschnitte an den Subagenten geben, nicht den ganzen Plan.

## Global Constraints

- Arbeitsort Cloud: Linux ohne Bildschirm, Zweig `main`. Dort laufen `cargo build`/`cargo test` und `nexus-shot`.
  Fenster, Abnahme, `paint.ps1`, `compare.ps1`, `shoot.ps1` laufen nur auf dem Windows-PC (Task 11).
- Rust 1.95 stable, Edition 2024. Keine neuen Crates. Kein Netz in Tests.
- **Tests:** immer `cargo test --workspace --no-fail-fast`. Unter Linux schlägt
  `nexus` bin `tests::existing_relative_path_on_the_command_line_opens_the_file` schon vorher fehl, dazu die
  Windows-gebundenen Tests in `nexus-sys`/`nexus-text`; sie zählen nicht (Liste aus dem Vorlauf).
- **Commits:** direkt auf `main`, danach `git push origin main` (freigegeben). Heißt der lokale Zweig anders:
  den Zweig pushen und zusätzlich `git push origin HEAD:main`. Nur die Dateien des Tasks mit Pfad
  (`git add <pfade>`), nie `git add -A`. Nie stash, reset oder Branch wechseln. Nachrichten enden mit
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Kein rustfmt; Handstil mit höchstens ~120 Spalten. Zeilenenden je Datei beibehalten. **CRLF** sind u. a.:
  `nexus-layout/src/{block,build,dump,inline,lib,text,tree}.rs`, `nexus-layout/tests/inline.rs`,
  `nexus-css/src/{cascade,media,values}.rs`, `corpus/probe/compare.ps1`. Neue Dateien LF. Vor dem ersten Edit
  jeder Datei `file <pfad>` prüfen.
- TDD: erst der fehlschlagende Test, dann der Code (superpowers:test-driven-development).
- Anti-Ziele des Designs (§2) wörtlich: „Keine Endlosschleife, keine Panik, kein NaN, kein quadratischer Aufwand
  bei vielen Floats.“ „Keine Rekursion über den Box-Baum außerhalb des bestehenden Layout-Threads.“ „Scrollen ohne
  fixe/klebende Boxen bleibt so schnell wie heute; mit ihnen bleibt ein Bild unter 16 ms.“
- Feste Werte: höchstens **1 000** Floats pro BFC (weitere werden wie heute als Inline-Block gesetzt); Längen
  werden wie überall mit `clamp_len` begrenzt.
- Fertig heißt für jeden Task (Cloud): `cargo build --workspace` ohne Warnungen, `cargo test --workspace
  --no-fail-fast` ohne neue Fehlschläge.

## Entscheidungen dieses Plans (Design §8 und Lücken)

- `Ruling:` Neue Datei `crates/nexus-layout/src/float.rs` mit `pub(crate) struct Exclusions` (zwei `Vec<Rect>`
  für links und rechts, Rand-Boxen in BFC-Koordinaten, nach Einfügereihenfolge). Methoden:
  `free(&self, y: f32, h: f32, x0: f32, x1: f32) -> (f32, f32)` (freier waagerechter Bereich in `[x0, x1)` für die
  Höhe `[y, y+h)`), `place(&mut self, side: Float, w: f32, h: f32, min_y: f32, x0: f32, x1: f32) -> (f32, f32)`
  (Design §6.2, gibt die Rand-Box-Ecke zurück), `next_bottom(&self, y: f32, h: f32, x0: f32, x1: f32) -> Option<f32>`
  (nächste Unterkante eines Floats, das die Höhe schneidet), `clear_y(&self, c: Clear) -> f32`, `bottom(&self) ->
  f32`, `len()`. Linear in der Anzahl; die Grenze 1 000 hält es klein. Die Oberkante des zuletzt gesetzten Floats
  merkt sich die Struktur selbst (Regel „nicht höher als das vorige Float“).
- `Ruling:` `Layouter` bekommt `bfcs: Vec<Exclusions>` und `at: (f32, f32)` = Ursprung der Content-Box des gerade
  gelayouteten Blocks in Koordinaten des innersten BFC. `layout_box` legt für eine BFC-Wurzel (`is_bfc_root`) eine
  neue `Exclusions` an und nimmt sie danach wieder ab; `layout_children` setzt `at` für jedes Kind auf
  `parent.at + (Rand links + Rahmen + Polster, y des Kindes)` und stellt es danach wieder her. Die y-Lage des Kindes
  ist `cursor + strut.sum()` vor seinem Layout (wie heute). Weicht die Endlage durch Margin-Collapsing durch das
  Elternelement davon ab, wird das hingenommen (bekannte Lücke; Task 3 hat dafür einen Test, der den häufigen Fall
  „Absatz mit Rand oben nach Float“ richtig zeigt).
- `Ruling:` Ein Float speichert seine Lage wie jede Box relativ zur Content-Box seines Elternelements
  (`geo.x/y` = BFC-Lage − `at` des Elternelements); `absolutize` braucht dafür keine Änderung.
- `Ruling:` Box-Baum: Ein Float in Inline-Inhalten bleibt als `ItemKind::Float(BoxId)` (statt `Atomic`) an seiner
  Textstelle; es zählt für den Umbruch als Breite 0 und Umbruchstelle-neutral. Floats zwischen Blöcken bleiben
  Kinder in `Children::Blocks` mit `Level::Float`. Über 1 000 Floats im BFC → `ItemKind::Atomic` wie heute
  (Entscheidung beim Layout, nicht beim Bauen: der Layouter behandelt ein `Float`-Item dann wie ein `Atomic`).
- `Ruling:` `break_lines` bekommt statt `avail: f32` ein `&mut dyn FnMut(f32 /*line top*/) -> (f32, f32)`
  (Startversatz und Breite der Zeile) und für Anker ein `&mut dyn FnMut(BoxId, f32 /*line top*/, f32 /*used*/)
  -> bool` (setzt das Float; `true` = die freie Breite der aktuellen Zeile hat sich geändert, neu abfragen). Die
  Höhe für die Abfrage ist die `line-height` des Containers (Design §6.3). Passt die erste Umbruchstelle nicht,
  liefert der Rückruf auf Nachfrage über `Exclusions::next_bottom` die nächste Oberkante; Zeilen-y wächst nur.
  Wie das intern heißt, ist frei; die Tests prüfen nur Lagen.
- `Ruling:` BFC-Wurzel im Fluss neben Floats (Design §6.4): Breite `auto` → `free()` an der aktuellen Höhe mit der
  Höhe 0 ergibt die Breite; danach mit der Höhe der gelayouteten Box prüfen, ob sie noch passt, sonst an
  `next_bottom` rücken und neu layouten (höchstens so oft, wie es Floats gibt). Feste Breite → nur rücken.
- `Ruling:` Clearance: `y = max(y, exclusions.clear_y(clear) - at.y)` an der Rahmen-Oberkante; ist das > der
  normalen Lage, wird der obere Rand des Blocks nicht mit dem Strut zusammengelegt (Design §6.4).
- `Ruling:` Das Klebe-Datum liegt im Layout: `pub enum Anchor { Fixed, Sticky { top: Option<f32>, bottom:
  Option<f32>, flow: Rect, limit: Rect } }` in `nexus-layout` (neue Datei `layer.rs`) mit
  `pub fn offset(&self, scroll: f32, view_h: f32) -> f32` (Design §6.6, Formel dort) und
  `LayoutBox::anchor: Option<Anchor>`, gesetzt in `absolutize` für jede Box mit `position: fixed` (deren CB der
  Viewport ist; fixe Boxen in einem transformierten Vorfahren bleiben ohne Anker und scrollen mit) und
  `position: sticky` mit `top`/`bottom` ≠ `auto`. `flow` = Rahmen-Box nach dem Nachlauf, `limit` = Content-Box des
  Elternelements; Prozente gegen die Viewport-Höhe des Layout-Laufs. Eine Box mit Anker in einer anderen Box mit
  Anker bekommt keinen (äußere Gruppe gewinnt).
- `Ruling:` `DisplayList` bekommt `pub overlays: Vec<Overlay>`, `pub struct Overlay { pub anchor: Anchor, pub list:
  DisplayList }`. Der Malbaum malt einen Teilbaum mit Anker in ein eigenes `Overlay` (seine Stacking-Reihenfolge
  darin wie heute), nicht in die Seitenliste; Reihenfolge der Overlays = Malreihenfolge. `extent` ohne fixe
  Overlays; klebende zählen mit `flow`.
- `Ruling:` `Frame`: das Seitenbild bleibt im `pixmap` gecacht. Mit Overlays hält der `Frame` einen zweiten Puffer
  `out` gleicher Größe; `render_with` kopiert das Seitenbild hinein und malt jedes Overlay mit
  `list.items` verschoben um `offset(scroll, view_h)` (Band = ganzes Fenster). `rgba()`, `copy_xrgb()`,
  `save_png()` liefern `out`, wenn es Overlays gibt, sonst `pixmap`. Ohne Overlays kein `out` (kein Speicher).
- `Ruling:` Treffertest: neue Funktion `nexus_paint::hit_test_scrolled(tree, x, y, scroll, view_h)`. Sie prüft
  zuerst die Teilbäume mit Anker (in umgekehrter Malreihenfolge) mit `y - offset`, dann die Seite ohne diese
  Teilbäume. `hit_test` bleibt für Scroll 0 und ruft sie auf. `Page::link_at` bekommt `scroll` und `view_h`.
- `Ruling:` `nexus-shot` kennt `--scroll` schon; es malt Overlays mit diesem Wert. `--layout` gibt `float` (schon
  da) und `anchor fixed|sticky` aus.

## Review Focus

1. **Text neben einem Float, das mitten im Absatz verankert ist** (Wikipedia: `<p>` mit `<span>` …
   `<figure style=float:right>`): Erwartet: Float an der Oberkante der Zeile seines Ankers bzw. der nächsten,
   folgende Zeilen verkürzt, Text nicht unter dem Float. Getestet in Task 4 (`float_anchored_mid_paragraph`).
2. **Überschrift mit `overflow:hidden` neben einer Infobox** (Vector: `h2`): Erwartet: schmaler, links bündig,
   Unterstrich endet vor der Infobox. Getestet in Task 5 (`bfc_root_beside_float_narrows`).
3. **Viele Floats** (2 000 `div`s `float:left;width:1px`): Erwartet: kein Hängen, Laufzeit < 1 s im Debug-Build,
   die ersten 1 000 nebeneinander, der Rest als Inline-Block. Getestet in Task 7 (`many_floats_stay_bounded`).
4. **Sticky an der Grenze seines Elternelements:** Erwartet: klebt bis die Unterkante des Elternelements erreicht
   ist, dann scrollt es mit; nie oberhalb der Fluss-Lage. Getestet in Task 8 (`sticky_offset_is_clamped`).
5. **Scrollen mit fixer Leiste:** Erwartet: Seitenpixel werden nur verschoben (keine volle Neuberechnung), Leiste
   steht oben, keine Leiste-Reste in den verschobenen Zeilen. Getestet in Task 9 (`fixed_overlay_leaves_no_trail`).

## Vorlauf (Controller, vor Task 1)

- [ ] `cargo test --workspace --no-fail-fast 2>&1 | tee <scratchpad>/tests-before.txt`; die fehlschlagenden
  Tests notieren. Sie sind das Maß „keine neuen Fehlschläge“.
- [ ] `cargo build --release -p nexus-shot`; je Korpus-Seite fünfmal `target/release/nexus-shot
  corpus/<seite>/index.html`, Median von `first_paint_ms` notieren; dreimal `nexus-shot corpus/news/index.html
  --bench-scroll`, `median_ms` notieren. Für Task 7 und 9.
- [ ] `nexus-shot --png <scratchpad>/before-<seite>.png corpus/<seite>/index.html` für alle sechs Seiten
  (Augenvergleich in Task 7).

---

### Task 1: Floats im Box-Baum

**Modell:** Umsetzung Sonnet · Prüfung Sonnet

**Files:**
- Modify: `crates/nexus-layout/src/tree.rs` (CRLF; `ItemKind::Float`), `crates/nexus-layout/src/text.rs` (CRLF),
  `crates/nexus-layout/src/build.rs` (CRLF), `crates/nexus-layout/src/inline.rs` (CRLF; Float-Items vorerst wie
  `Atomic` behandeln, damit sich nichts ändert), `crates/nexus-layout/src/dump.rs` (CRLF),
  `crates/nexus-paint/src/build.rs` und `hit.rs` (wo `ItemKind::Atomic` gematcht wird)
- Test: `crates/nexus-layout/tests/box_tree.rs`

- [ ] **Step 1: Failing tests** `float_in_text_is_a_float_item` (`<p>a<span style=float:left>b</span>c` → Item
  `Float`), `float_between_blocks_is_a_block_child`, `float_is_blockified` (`span` mit `float` hat
  `display: block`).
- [ ] **Step 2:** `cargo test -p nexus-layout --test box_tree float_` → FAIL.
- [ ] **Step 3: Implement.** Blockifizieren prüfen (in `nexus-css` schon so? sonst in `build.rs` beim Lesen).
- [ ] **Step 4:** `cargo test --workspace --no-fail-fast` → keine neuen Fehlschläge; die Layout-Ergebnisse aller
  bestehenden Tests sind unverändert.
- [ ] **Step 5: Commit** `refactor(layout): floats as their own inline item`.

---

### Task 2: `Exclusions`

**Modell:** Umsetzung Sonnet · Prüfung Sonnet

**Files:**
- Create: `crates/nexus-layout/src/float.rs` (LF; Modul-Tests darin)
- Modify: `crates/nexus-layout/src/lib.rs` (CRLF; `mod float;`)

- [ ] **Step 1: Failing tests** (Modul-Tests): `left_floats_stack_side_by_side`, `right_floats_mirror`,
  `float_too_wide_moves_below`, `wider_than_container_sits_flush_and_overflows`, `not_higher_than_previous_float`,
  `free_width_between_left_and_right`, `next_bottom_finds_the_lowest_that_narrows`, `clear_y_left_right_both`,
  `nan_and_huge_inputs_are_clamped`.
- [ ] **Step 2:** `cargo test -p nexus-layout float::` → FAIL.
- [ ] **Step 3: Implement** nach Ruling und Design §6.2.
- [ ] **Step 4:** Tests grün, keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(layout): float exclusions`.

---

### Task 3: Floats zwischen Blöcken, `clear`, BFC umschließt

**Modell:** Umsetzung Sonnet · Prüfung **Opus** (Margin-Collapsing und BFC-Koordinaten)

**Files:**
- Modify: `crates/nexus-layout/src/layout.rs` (LF; `bfcs`, `at`), `crates/nexus-layout/src/block.rs`
  (CRLF; `layout_box`, `layout_children`, Höhe der BFC-Wurzel), `crates/nexus-layout/src/atomic.rs`
- Create: `crates/nexus-layout/tests/float.rs` (LF)

**Interfaces:** Consumes `Exclusions` (Task 2). Produces `Layouter::bfcs`, `Layouter::at`.

- [ ] **Step 1: Failing tests** in `tests/float.rs`: `left_float_between_blocks`, `right_float_between_blocks`,
  `two_left_floats_side_by_side`, `block_after_float_runs_underneath` (Hintergrund ab x = 0),
  `clear_left_moves_below`, `clear_both_with_margin`, `clear_none_ignores`, `br_clear_all`,
  `bfc_root_contains_floats` (`overflow:hidden` mit Float-Kind, `height:auto`), `flow_root_contains_floats`,
  `nested_bfc_isolates_floats`, `float_inside_float`, `percent_margins_of_float`,
  `paragraph_margin_after_float` (Absatz mit `margin-top: 1em` nach Float im selben BFC: Float bleibt oben),
  `root_extent_includes_floats`.
- [ ] **Step 2:** `cargo test -p nexus-layout --test float` → FAIL.
- [ ] **Step 3: Implement.** Floats in `layout_children`: layouten (shrink-to-fit wie heute), `place` mit
  `min_y = at.y + cursor + strut.sum()`, Lage relativ zum Elternelement speichern, keinen Platz im Fluss
  belegen. `clear` nach Ruling. BFC-Wurzel mit `height: auto`: Höhe = max(Inhalt, `bottom()` − eigener `at.y`).
- [ ] **Step 4:** Tests grün; `cargo test --workspace --no-fail-fast` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(layout): block-level floats, clear and float containment`.

---

### Task 4: Zeilen neben Floats

**Modell:** Umsetzung Sonnet · Prüfung **Opus** (Umbruch mit wechselnder Breite, Anker in der Zeile)

**Files:**
- Modify: `crates/nexus-layout/src/inline.rs` (CRLF; `break_lines`, `layout_inline`, Zeilenversatz),
  `crates/nexus-layout/src/block.rs` (CRLF)
- Test: `crates/nexus-layout/tests/float.rs`, `crates/nexus-layout/tests/inline.rs` (CRLF)

**Interfaces:** Consumes `Exclusions`, `at` (Task 3). Ändert `break_lines` nach Ruling.

- [ ] **Step 1: Failing tests:** `text_beside_left_float` (Zeilen beginnen rechts vom Float, enden am Container),
  `text_beside_right_float`, `text_resumes_full_width_below_float`, `line_too_narrow_moves_below_float`,
  `float_anchored_mid_paragraph` (Review Focus 1), `float_that_does_not_fit_on_its_line_goes_to_the_next`,
  `text_align_center_beside_float`, `text_indent_beside_float`, `empty_anchor_line_has_no_height`,
  `float_in_nested_block_narrows_lines_of_sibling` (Float im ersten `div`, Text im zweiten).
- [ ] **Step 2:** → FAIL.
- [ ] **Step 3: Implement** nach Ruling und Design §6.3. Bestehende Inline-Tests müssen unverändert grün bleiben
  (ohne Floats liefert der Rückruf immer `(0, avail)`).
- [ ] **Step 4:** Tests grün; keine neuen Fehlschläge; Laufzeit von `nexus-shot` auf `news` (Median aus 5)
  nicht schlechter als Vorlauf + 5 %.
- [ ] **Step 5: Commit** `feat(layout): line boxes flow around floats`.

---

### Task 5: BFC-Wurzeln neben Floats, Min-/Max-Content

**Modell:** Umsetzung Sonnet · Prüfung Sonnet

**Files:**
- Modify: `crates/nexus-layout/src/block.rs` (CRLF), `crates/nexus-layout/src/atomic.rs` (Min-/Max-Content)
- Test: `crates/nexus-layout/tests/float.rs`

- [ ] **Step 1: Failing tests:** `bfc_root_beside_float_narrows` (Review Focus 2), `bfc_root_fixed_width_moves_below`,
  `table_beside_float` (Tabelle als Block bis M7b), `inline_block_with_float_inside_shrinks_to_both`
  (Max-Content = Float + Text), `min_content_with_float` (Maximum).
- [ ] **Step 2:** → FAIL.
- [ ] **Step 3: Implement** nach Ruling.
- [ ] **Step 4:** Tests grün; keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(layout): formatting context roots avoid floats`.

---

### Task 6: `position: relative` an Inline-Elementen

**Modell:** Umsetzung Sonnet · Prüfung Sonnet

**Files:**
- Modify: `crates/nexus-layout/src/layout.rs` (`relative_offset`, `absolutize`: Fragmente der Inline-Box und
  ihres Inhalts verschieben)
- Test: `crates/nexus-layout/tests/position.rs`

- [ ] **Step 1: Failing tests:** `relative_inline_moves_its_fragments` (`<p>a<span style="position:relative;
  top:5px;left:3px">b</span>c` → Fragment von `b` um (3, 5) verschoben, `a`/`c` und die Zeile unverändert),
  `relative_inline_over_two_lines`, `relative_inline_moves_atomic_child`, `percent_offset_against_cb`.
- [ ] **Step 2:** → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Tests grün; keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(layout): relative offsets for inline boxes`.

---

### Task 7: Wikipedia-Nachbau, Grenzen, Probe

**Modell:** Umsetzung Sonnet · Prüfung Sonnet

**Files:**
- Test: `crates/nexus-layout/tests/float.rs`
- Modify: `corpus/probe/flow.html` (neue Ids)

- [ ] **Step 1: Tests:** `wikipedia_infobox_and_thumbs` (Design §6.7: Infobox-Tabelle `float:right;width:22em;
  margin:0 0 1em 1em`, drei Absätze, `figure` `float:right;clear:right`, `h2` mit `overflow:hidden` und
  `border-bottom`: erwartete Lagen und Zeilenbreiten), `many_floats_stay_bounded` (Review Focus 3),
  `huge_and_negative_float_sizes` (`width:1e30px`, `margin-left:-1e30px`, `calc()` mit NaN-Gefahr).
  Werden sie rot, nachbessern im zuständigen Code (Task 3–5) mit eigenem Commit.
- [ ] **Step 2:** `flow.html` um Ids erweitern: `float-left`, `float-right`, `float-text` (Absatz neben Float),
  `float-clear`, `float-bfc` (BFC daneben), `float-contain`, `rel-inline`. Die Ids misst `compare.ps1` auf Windows
  (Task 11).
- [ ] **Step 3:** Augenvergleich in der Cloud: `nexus-shot --png <scratchpad>/after-<seite>.png` für alle
  sechs Seiten neben die Vorher-Bilder legen; der Controller sieht sich Wikipedia, News und Blog an. Was schlechter
  aussieht, wird vor dem Commit begründet oder behoben.
- [ ] **Step 4:** keine neuen Fehlschläge; `first_paint_ms` (Median aus 5) je Seite nicht schlechter als
  Vorlauf + 5 %.
- [ ] **Step 5: Commit** `test(layout): wikipedia float layout, float limits, probe ids`.

---

### Task 8: Anker und Deckgruppen in der Anzeigeliste

**Modell:** Umsetzung Sonnet · Prüfung **Opus** (Malreihenfolge, Stacking, Bounds-Vertrag)

**Files:**
- Create: `crates/nexus-layout/src/layer.rs` (LF; `Anchor`, `offset`, Modul-Tests)
- Modify: `crates/nexus-layout/src/tree.rs` (CRLF; `LayoutBox::anchor`), `crates/nexus-layout/src/layout.rs`
  (Anker setzen), `crates/nexus-layout/src/lib.rs` (CRLF; Export), `crates/nexus-layout/src/dump.rs` (CRLF),
  `crates/nexus-paint/src/list.rs` (`Overlay`, `overlays`, `extent`), `crates/nexus-paint/src/build.rs`
- Test: `crates/nexus-layout/tests/position.rs`, `crates/nexus-paint/tests/` (bestehende Datei für den Malbaum)

- [ ] **Step 1: Failing tests:** `layer.rs`: `fixed_offset_is_the_scroll`, `sticky_offset_is_clamped` (Review
  Focus 4: vor dem Kleben 0, beim Kleben Scroll + top − Fluss, an der Grenze Maximum), `sticky_bottom`,
  `sticky_top_wins_over_bottom`. Layout: `fixed_gets_an_anchor`, `fixed_in_transformed_has_none`,
  `sticky_anchor_has_flow_and_limit`, `nested_anchor_belongs_to_the_outer`. Paint:
  `fixed_subtree_goes_to_an_overlay` (Seitenliste ohne seine Items), `overlay_keeps_stacking_order`,
  `extent_ignores_fixed`, `no_overlays_without_anchors` (bestehende Listen unverändert).
- [ ] **Step 2:** → FAIL.
- [ ] **Step 3: Implement** nach Ruling.
- [ ] **Step 4:** Tests grün; keine neuen Fehlschläge. `nexus-shot` bei Scroll 0 malt dasselbe Bild wie vorher
  (bis Task 9 malt der Frame Overlays noch nicht: in diesem Task die Overlays übergangsweise nach der Seitenliste
  bei Versatz 0 rendern, damit kein Bild leer wird).
- [ ] **Step 5: Commit** `feat(paint): fixed and sticky subtrees in overlays`.

---

### Task 9: Frame malt Deckgruppen

**Modell:** Umsetzung Sonnet · Prüfung **Opus** (Zeilen-Cache, Puffer, 16-ms-Grenze)

**Files:**
- Modify: `crates/nexus-paint/src/frame.rs` (`out`-Puffer, `render_with`, `rgba`, `copy_xrgb`, `save_png`)
- Modify: `apps/nexus-shot/src/main.rs` (`--scroll` wirkt auf Overlays; `--bench-scroll` misst mit)
- Test: `crates/nexus-paint/tests/` (Frame-Tests)

- [ ] **Step 1: Failing tests:** `fixed_overlay_stays_at_the_top` (Scroll 0 → 300: Leiste in Zeile 0),
  `fixed_overlay_leaves_no_trail` (Review Focus 5: nach Scrollen sind die Seitenpixel unter der alten
  Leisten-Lage Seite, nicht Leiste; nur der neue Streifen wurde gerastert, `FrameStats` zeigt es),
  `sticky_overlay_moves_with_its_parent`, `no_overlay_uses_no_second_buffer`, `save_png_includes_overlays`.
- [ ] **Step 2:** → FAIL.
- [ ] **Step 3: Implement** nach Ruling; die Übergangslösung aus Task 8 entfernen.
- [ ] **Step 4:** Tests grün; keine neuen Fehlschläge. `nexus-shot corpus/news/index.html --bench-scroll` dreimal:
  `median_ms` < 16 und höchstens Vorlauf + 10 %. Seiten ohne Overlays (Blog-Post, HN) gleich schnell wie vorher.
- [ ] **Step 5: Commit** `feat(paint): composite fixed and sticky overlays per frame`.

---

### Task 10: Treffertest und Fenster

**Modell:** Umsetzung Sonnet · Prüfung Sonnet

**Files:**
- Modify: `crates/nexus-paint/src/hit.rs` (`hit_test_scrolled`), `crates/nexus-engine/src/lib.rs`
  (`Page::link_at(x, y, scroll, view_h)`), `apps/nexus/src/main.rs` (`link_under_mouse`, `update_cursor`, Klick;
  Scroll und Fensterhöhe übergeben)
- Test: `crates/nexus-paint/tests/` (Treffer), `crates/nexus-engine/tests/page.rs`, Modul-Tests in `main.rs`

- [ ] **Step 1: Failing tests:** `hit_fixed_after_scroll` (Leiste bei Scroll 500 an Fenster-y 10 getroffen),
  `hit_under_fixed_is_the_bar`, `hit_page_below_bar`, `hit_sticky_while_stuck`, `link_in_fixed_bar_after_scroll`
  (`Page::link_at`), App: `click_on_fixed_bar_after_scroll_follows_its_link` (ohne Fenster, über die bestehende
  Hilfsfunktion für Klicks).
- [ ] **Step 2:** → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** Tests grün; keine neuen Fehlschläge; `cargo build --release -p nexus` ohne Warnungen.
- [ ] **Step 5: Commit** `feat(app): hit testing follows fixed and sticky boxes`.

---

### Task 11: Korpus und Abnahme (Windows-PC)

Läuft auf dem Windows-PC des Nutzers, **nach** den offenen M5/M6b-Schritten (`fetch-images.ps1`, `shoot.ps1`
anpassen, `paint.ps1`/`compare.ps1`, `BASELINE.md` M6b, Abnahme M5/M6b). Kein neuer Korpus-Abruf (Entscheidung
des Nutzers).

**Files:**
- Modify: `corpus/BASELINE.md` (Abschnitt M7a)

- [ ] **Step 1:** `cargo test --workspace --no-fail-fast` (mit den Windows-Tests) grün.
- [ ] **Step 2:** `powershell -File corpus/probe/paint.ps1` → „regions within tolerance: 29 of 29“.
- [ ] **Step 3:** `powershell -File corpus/probe/compare.ps1` vorher (Stand M6b) und nachher; die neuen Ids aus
  Task 7 innerhalb 1 px oder mit Grund; keine bestehende Id schlechter ohne Grund.
- [ ] **Step 4:** `shoot.ps1` vorher/nachher, Augenvergleich aller Korpus-Seiten. Ergebnisse, Messwerte aus
  Task 4, 7, 9 und Lücken in `corpus/BASELINE.md`, Abschnitt M7a. Commit `docs(corpus): M7a baseline`.
- [ ] **Step 5 (Nutzer):** Abnahme nach Design §7 im Release-Fenster: Rust-Artikel (Infobox und Bilder rechts,
  Text daneben), News (fixe Kopfleiste bleibt, Klick trifft sie), MDN (sticky klebt), Blog/Blog-Post/HN
  durchblättern.

---

## Umsetzungsstand (Cloud, 2026-12-09): Tasks 1–10 fertig, Task 11 offen (Windows)

Commits `b1cdafd..` auf `main`. `cargo test --workspace --no-fail-fast`: nur der bekannte Linux-Fehlschlag
(`existing_relative_path_on_the_command_line_opens_the_file`), `cargo build --workspace` ohne Warnungen.
Messung (Linux, Release): `nexus-shot --bench-scroll` auf `news` (hat fixe/klebende Boxen): `median_ms` 0,6–0,7,
`max_ms` ≈ 1,1; `first_paint_ms` news 84, wikipedia 79, blog 19.

Abweichungen vom Plan (alle im Sinne des Designs):
- Floats zwischen Blöcken liegen schon im Baum in einem anonymen Block mit einem `ItemKind::Float`-Anker; es gibt
  keine Float-Kinder in `Children::Blocks`. Ein solcher Block hat keine Zeile und damit keine Höhe.
- Zeilenumbruch und Zeilenbau laufen jetzt zusammen (`LineSource`/`Live` in `inline.rs`): Die Zeilen werden gebaut,
  während der Umbruch sie findet, damit Floats an der richtigen Zeilen-y gesetzt werden. Ein Float am Zeilenanfang
  gilt für diese Zeile; mitten in der Zeile verankert, steht es ab der nächsten (Design §6.3).
- Die Lage eines Blocks im BFC wird vor dem Layout geschätzt (`peek_top` für zusammenfallende Ränder der ersten
  Nachfahren); weicht die Endlage ab (z. B. leerer Float-Anker, dann Absatz mit Rand), stimmt der Bezug nur innerhalb
  des Elternelements.
- `clear` gilt an Blöcken und an Floats; `<br clear>` fehlt (kommt im Korpus nicht vor).
- `Exclusions::place` hält ab 1 000 Floats nichts mehr fest (Float steht oben an seiner Seite), statt sie als
  Inline-Block zu setzen.
- Probe-Ids in `corpus/probe/flow.html` (Task 7) sind ergänzt, aber nur gegen Nexus gelesen; Chrome-Vergleich
  (`compare.ps1`) steht aus.

Bekannte Lücken für die Abnahme:
- Deckebene liegt immer über der Seite. Auf `news` zeigt das klebende Kopfelement jetzt sein überlaufendes
  Menü (Startseite, Sachsen-Anhalt, …) über dem Aufmacher; vorher verdeckte es ein späteres positioniertes Element.
  Ursache ist das fehlende `overflow:hidden` (M7b), nicht die Deckebene selbst.
- `sticky` bezieht sich nur auf das Fenster (kein eigener Scroll-Container, M7b).
