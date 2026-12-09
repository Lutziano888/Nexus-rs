# Nexus M8 – Flexbox · Design (kompakt)

Stand: 2026-12-09 · Status: Auftrag des Nutzers („wenn möglich Flexbox“, 2026-12-09); Entwurf und Plan in einem Dokument,
weil das Limit knapp ist. Grundlage: Spec §7 (M8 Flexbox, „HN, News-Layouts“), M7b-Entwurf als Vorbild.

## 1. Absicht
Seit M3 sind `display: flex/inline-flex` Blöcke; Kinder stehen untereinander. Wikipedia (Kopfzeile, Tabs, Menü), News (Menü,
Karten) und fast jede moderne Seite ordnen mit Flexbox an. Ziel: die Standardfälle stimmen innerhalb 1 px mit Chrome.

## 2. Umfang (Entscheidungen des Assistenten)
**Ziele:** `display: flex | inline-flex`; `flex-direction`, `flex-wrap`, `flex-flow`; `justify-content`, `align-items`,
`align-self`, `align-content` (Anfang, Mitte, Ende, Raum, Strecken); `flex-grow`, `flex-shrink`, `flex-basis`, `flex`; `order`;
`gap`, `row-gap`, `column-gap`; `margin: auto` an Items; Min-/Max-Größen der Items; verschachtelte Flex-Container;
Min-/Max-Content der Container (für Schrumpfen und verschachtelte Tabellen/Container).
**Nicht-Ziele:** `align-items: baseline` (gilt als `flex-start`), `visibility: collapse`, `aspect-ratio`, `writing-mode`,
absolut positionierte Kinder in der Flex-Kette (sie stehen an der statischen Position links oben), `inline-flex`-Grundlinie
(unten), `min-height: auto` nach Spec (gilt als 0 bei Column-Items mit fester Höhe, sonst Inhalt), `float`/`clear` an Items
(wirkungslos), Flex-Items als Floats.
**Anti-Ziele:** keine Rekursion außerhalb des Layout-Threads, kein NaN, höchstens 1 000 Items je Container werden geflext
(Rest wie Blöcke), Schleifen über das Auflösen der Längen enden nach höchstens `Items + 1` Runden.

## 3. Design
- **Eigenschaften** (`nexus-css`): `flex_direction`, `flex_wrap`, `justify_content`, `align_items`, `align_self`,
  `align_content`, `flex_grow`, `flex_shrink` (Standard 1), `flex_basis` (Größe, `auto`/`content` = auto), `order`, `row_gap`,
  `column_gap` im `ResetStyle`; Kurzformen `flex`, `flex-flow`, `gap`.
- **Baum:** unverändert (Items = Block-Kinder; Text direkt im Container steht schon in anonymen Blöcken, das sind die
  anonymen Items). Kinder mit `position: absolute/fixed` sind keine Items.
- **Layout** (`nexus-layout/src/flex.rs`, wie `table.rs` an `layout_box` und `content_sizes` angeschlossen):
  1. Items nach `order` (stabil). 2. Flex-Basisgröße (Rand-Box) aus `flex-basis`/Breite/Höhe oder Max-Content; in Spalten aus
  der Höhe nach dem Layout mit der Querachsenbreite. 3. Zeilen brechen (`wrap`). 4. Flexible Längen je Zeile (CSS Flexbox
  §9.7, mit Einfrieren bei Min/Max). 5. Items mit der Hauptgröße setzen (`forced_width` in Zeilen, Höhe in Spalten).
  6. Querachse: Zeilenhöhe, `align-items`/`align-self`, `stretch` setzt die Höhe. 7. Hauptachse: `justify-content`, `auto`-Ränder.
  8. Rückwärtige Richtungen spiegeln die Lage. Position der Items relativ zur Content-Box des Containers.
- **Tests:** Layout-Tests je Fall (Zeile/Spalte, grow/shrink/basis, wrap, justify, align, gap, order, auto-Ränder,
  verschachtelt, Min/Max, extreme Werte); Probe-Ids in `corpus/probe/flow.html`; Korpus-Bilder vorher/nachher.
- **Abnahme (Nutzer, Windows):** Wikipedia-Kopfzeile/Tabs, tagesschau.de-Menü und -Karten, MDN-Kopf; `paint.ps1`, `compare.ps1`.

## 4. Plan (alles Sonnet, kein Subagent)
1. CSS-Eigenschaften und Kurzformen. 2. `flex.rs` Layout (+ `content_sizes`). 3. Tests, Probe, Korpus-Sichtung.
4. Statusabschnitt hier.

## 5. Umsetzungsstand (Cloud, 2026-12-09)
Fertig: CSS-Eigenschaften und Kurzformen (`flex`, `flex-flow`, `gap`), `flex.rs` (Zeilen/Spalten, Wrap, Grow/Shrink/Basis mit
Einfrieren, `justify-content`, `align-items/-self/-content`, `gap`, `order`, `auto`-Ränder, Rückwärtsrichtungen, Min-/Max-Größen,
automatisches Minimum = Min-Content), Min-/Max-Content der Container, Blockifizieren der Kinder (`build.rs`), Tests
(`crates/nexus-layout/tests/flex.rs`, 17), Probe-Ids `flex-*` in `corpus/probe/flow.html`. `cargo test --workspace --no-fail-fast`:
nur der bekannte Linux-Fehlschlag. Cloud-Sichtung: tagesschau-Menü waagerecht, Wikipedia-Kopf (Logo, Suche, Nutzerlinks) in einer Zeile.

Nicht umgesetzt (siehe §2): Grundlinien-Ausrichtung (gilt als Anfang), `wrap-reverse`-Spiegelung der Zeilen, `min-height: auto` in
Spalten, Floats/absolute Kinder als Items, `visibility: collapse`. Dazu kam in M7b/M8 nebenbei: quadratische `overflow`-Schnitte ohne
Ebene (Streifen sichern/zurücksetzen) und `text-overflow: ellipsis` (einzeilig, `nowrap`).
Messung (Linux, Release, `--bench-scroll median_ms`): news 1,8 · wikipedia 2,5 · mdn 1,5; `first_paint_ms` news 99, wikipedia 93, mdn 73.
Abnahme auf Windows steht aus (`paint.ps1`, `compare.ps1` mit 14 neuen Ids, `shoot.ps1`, Fenster).
