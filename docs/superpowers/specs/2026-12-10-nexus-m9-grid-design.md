# Nexus M9 – Grid · Design und Stand (kompakt)

Stand: 2026-12-10 · Auftrag des Nutzers („M9 noch machen, dann teste ich alles auf einmal“). Entwurf, Plan und Stand in einem
Dokument, weil das Limit knapp ist. Grundlage: Spec §7 (M9 Grid, „MDN, moderne Seiten“); Vorbild: M8-Dokument.

## Umfang (Entscheidungen des Assistenten, nach dem Korpus: MDN nutzt `grid-template-columns` mit `fr`, `min-content`, `minmax()`,
`repeat(auto-fit, …)` und `grid-template-areas`)
**Ziele:** `display: grid | inline-grid`; `grid-template-columns/-rows` (`px`, `%`, `fr`, `auto`, `min-content`, `max-content`,
`minmax()`, `fit-content()` als `auto`, `repeat(n | auto-fill | auto-fit, …)`, Linienamen überlesen); `grid-auto-columns/-rows`;
`grid-auto-flow` (`row`, `column`, `dense` gilt als `row`); `grid-column/-row(-start/-end)`, `grid-area` mit Zahlen/`span`;
`grid-template-areas` mit `grid-area: name`; `gap`; `justify-items/-self`, `align-items/-self`; `justify-content`, `align-content`;
Platzieren mit Cursor (sparse), implizite Spuren, `auto-fit` ohne Items kollabiert; Min-/Max-Content des Containers.
**Nicht-Ziele:** benannte Linien, `subgrid`, `grid-template`/`grid`-Kurzformen, echtes `dense`, Baseline-Ausrichtung, `masonry`,
Prozent-Ränder von Items gegen die Spur, `auto`-Ränder an Items (gelten 0), Floats/absolute Kinder als Items.
**Anti-Ziele:** höchstens 1 000 Spuren und 1 000 Items je Container; kein NaN, keine Endlosschleife, keine Rekursion.

## Umsetzung
`nexus-css`: Eigenschaften und Kurzformen (`properties.rs`, `computed.rs`, `cascade.rs`). `nexus-layout/src/grid.rs`: Spuren
ausdehnen, Items platzieren, Spalten und Zeilen nach CSS Grid §12 vereinfacht (Basis/Grenze aus Min-/Max-Beitrag, Maximieren, `fr`
mit Min-Content-Untergrenze, Dehnen von `auto`), Items mit der Spaltenbreite setzen (`forced_width`), Zeilen aus den Höhen,
Ausrichtung. Kinder eines Grid-Containers werden wie bei Flexbox blockifiziert (`build.rs`). Tests: `crates/nexus-layout/tests/grid.rs`
(17); Probe-Ids `grid-*` in `corpus/probe/flow.html`.

## Stand (Cloud, 2026-12-10)
Fertig und getestet; `cargo test --workspace --no-fail-fast`: nur der bekannte Linux-Fehlschlag. Cloud-Sichtung: MDN steht in drei Spalten
(Seitenleiste, Artikel, Inhaltsverzeichnis) wie die echte Seite; news und wikipedia unverändert. Messung (Linux, Release, `--bench-scroll
median_ms` / `first_paint_ms`): mdn 1,3 / 94 · news 2,0 / 126 · wikipedia 2,3 / 120 · blog 0,3 / 27.
Abnahme auf Windows steht aus (`paint.ps1`, `compare.ps1`, `shoot.ps1`, Fenster: MDN).
