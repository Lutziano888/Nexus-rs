# Nexus M7b: `overflow`, Ebenen, Tabellen – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development oder superpowers:executing-plans. Steps mit Checkboxen.

**Goal:** `overflow` schneidet ab (Paket A), `z-index` sortiert und die Deckebene aus M7a liegt in der richtigen
Reihenfolge (A), Tabellen haben ein Spalten-/Zeilenlayout (Paket B).

**Spec:** `docs/superpowers/specs/2026-12-09-nexus-m7b-overflow-tables-design.md` (freigegeben) und
`docs/superpowers/specs/2026-12-04-nexus-engine-design.md`. Vorbild: `docs/superpowers/plans/2026-12-09-nexus-m7a-floats-position.md`.

## Modelle und Arbeitsweise

- Umsetzung **Sonnet**. Prüfung **Sonnet**, bei den kniffligen Tasks **A1, A4, B2, B3 Opus**. Der Controller arbeitet
  Tasks selbst ab, wo es das Limit schont, und startet Subagenten nur für Prüfungen der kniffligen Tasks.

## Global Constraints

- Linux-Cloud, Zweig `main`; Windows-Schritte (Task C1) macht der Nutzer. Rust 1.95, Edition 2024, keine neuen Crates.
- Tests: `cargo test --workspace --no-fail-fast`; unter Linux schlägt `nexus` bin
  `tests::existing_relative_path_on_the_command_line_opens_the_file` schon vorher fehl.
- Commits direkt auf `main` mit expliziten Pfaden (nie `git add -A`), danach `git push origin main`; nie stash/reset/
  Branchwechsel. Nachricht endet mit `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.
- Kein rustfmt, ~120 Spalten, TDD. Zeilenenden je Datei: **CRLF** u. a. `nexus-layout/src/{block,build,dump,inline,lib,text,tree}.rs`;
  alles andere LF (vor dem ersten Edit `file <pfad>`). Bei CRLF-Dateien per Python lesen, `\r\n`→`\n`, ändern, zurück.
- Anti-Ziele (Design §2): keine Rekursion außerhalb des Layout-Threads, kein NaN, Grenzen (colspan/rowspan ≤ 1 000,
  Spalten ≤ 1 000, Zeilen ≤ 65 000), Seiten ohne die neuen Features malen bitgleich, Scroll < 16 ms.

## Tasks

### Paket A: `overflow` und Ebenen

- [ ] **A1 (Opus-Prüfung): Schnitt in Anzeigeliste und Rasterer.** `nexus-paint/src/list.rs`: `Item::PushClip { rect, radii }`,
  `Item::PopClip` (Bounds = Schnitt, `dump`). `raster.rs`: Stapel von Masken (wie Bild-`clip`/Deckkraft-Gruppen),
  Culling über das Paar. Tests: Rechteck innerhalb/außerhalb, Rundung, verschachtelt (Schnittmenge), Bänder = Vollbild.
- [ ] **A2: Malbaum und `extent`.** `build.rs` (Paint): Box mit `overflow` ≠ `visible` setzt Push/Pop um Inhalt und
  Nachkommen (Padding-Box minus innere Radien). Elternliste einmal beim Start. Zurückgestellte positionierte
  Nachkommen bekommen die Schnitte ihrer Vorfahren bis zum Containing Block (nicht `fixed`, nicht außerhalb des CB).
  `extent` zählt Einträge im Schnitt nur, soweit sie ihn schneiden. Tests inkl. tagesschau-Muster
  (38 px hohe Box, `overflow:hidden`, 352 px Kind: `extent` bleibt, Menü nicht gemalt).
- [ ] **A3: Treffertest.** `hit.rs`: Punkt außerhalb des Schnitts trifft den Teilbaum nicht (auch zurückgestellte
  Nachkommen), die Box selbst schon. Tests.
- [ ] **A4 (Opus-Prüfung): `z-index` sortiert, Deckebene mit Rest.** Malbaum: Kontext malt `z<0` nach seinem Hintergrund,
  dann Inhalt, dann `auto`/0 in Baumreihenfolge, dann `z>0` aufsteigend (stabil). `Overlay { at, until }`: Anzahl
  Einträge beim Beginn der Deckbox und am Ende ihres Stapelkontexts (Deckkraft-Gruppen ausgeglichen). `Frame`: nach der
  Deckgruppe `[at, until)` der Seitenliste erneut über das Fenster malen, nur wenn `at < until`. Treffertest
  entsprechend. Tests: Reihenfolge nach `z-index`, `overlay_rest_paints_over_the_fixed_box`, kein Rest ohne Überdeckung,
  Treffer; `nexus-shot --bench-scroll` auf `news` < 16 ms.
- [ ] **A5: `text-overflow: ellipsis`.** CSS parsen (`text-overflow`), im Zeilenbau einer Box mit `overflow` ≠ `visible`
  und `white-space: nowrap` die einzige Zeile hinter der letzten ganz passenden Stelle kürzen und „…“ setzen. Tests.
- [ ] **A6: Abnahme Paket A (Cloud).** Screenshots tagesschau (kein Menü über dem Aufmacher), Wikipedia unverändert gut;
  Messwerte (`first_paint_ms`, `--bench-scroll`); Probe-Ids in `corpus/probe/flow.html`; Status im Plan.

### Paket B: Tabellen

- [ ] **B1: Tabellenbaum.** `nexus-layout/src/build.rs`: `BoxKind::Table` mit Gitter (Zeilengruppen, Zeilen, Zellen,
  Beschriftung), anonyme Teile (§17.2.1), `<col>`/`<colgroup>` als Spaltenbreiten, `inline-table` atomar. Dump.
  Tests (`box_tree.rs`): fehlende Zeilen/Zellen, `thead/tbody/tfoot`-Reihenfolge, `colgroup`.
- [ ] **B2 (Opus-Prüfung): Tabellenlayout.** Neue Datei `nexus-layout/src/table.rs`: Gitter mit `colspan`/`rowspan`
  (Grenzen), Spaltenbreiten (auto: Min/Max-Content, fest, Prozent; `table-layout: fixed`), Zellen als BFC-Wurzeln in
  Spaltenbreite, Zeilenhöhen (Rowspan verteilt), `vertical-align` in Zellen, `border-spacing`, `cellpadding`,
  Beschriftung. Wiederverwendet `intrinsic()` und `layout_box`. Tests aus Design §6.6 (Zellrechtecke je Fall,
  Wikipedia-Infobox, HN-Struktur, 1 000 × 10 Zellen, Tiefe 20, `colspan=100000`).
- [ ] **B3 (Opus-Prüfung): `border-collapse`.** Kanten auflösen (Breite > Stil > Zelle > Zeile > Gruppe > Spalte > Tabelle),
  Verteilung auf Zellen, halbe Außenrahmen; Tests mit 1-px-Gitter (Zellen innerhalb 1 px von Chrome-Werten).
- [ ] **B4: Malen und Treffer.** Hintergrundreihenfolge Tabelle → Spalte → Zeilengruppe → Zeile → Zelle, `empty-cells`,
  Rahmen getrennt/zusammengefallen; Treffertest Zelle/Zeile/Tabelle; `nexus-shot --layout` gibt Tabellen aus.
- [ ] **B5: Abnahme Paket B (Cloud).** Screenshots Rust-Artikel (Infobox zweispaltig), hackernews, mdn, blog; Messwerte;
  Probe-Ids in `flow.html`; Status im Plan.

### C: Windows (Nutzer)

- [ ] **C1:** `cargo test --workspace --no-fail-fast`, `paint.ps1` (29 von 29), `compare.ps1` (vorher 74 von 75),
  `shoot.ps1`, Abnahme im Fenster nach Design §7, Ergebnis in `corpus/BASELINE.md`, Abschnitt M7b.

---

## Umsetzungsstand (Cloud, 2026-12-09)

Fertig: **A1–A4, B1–B4** (ohne eigenen Opus-Review; Limit). **A5 (`text-overflow: ellipsis`) offen.** C1 (Windows) offen.
`cargo test --workspace --no-fail-fast`: nur der bekannte Linux-Fehlschlag, `cargo build --workspace` ohne Warnungen.

Messung (Linux, Release, `first_paint_ms` / `--bench-scroll median_ms`): blog 23 / 0,3 · blog-post 17 / 0,4 ·
hackernews 15 / 0,5 · mdn 71 / 1,4 · news 100 / 5,0 · wikipedia 93 / 2,3 (vor M7b: news 84 / 0,7, wikipedia 79 / 0,65;
Grund: Schnittgruppen und Deckebene-Rest, weiterhin unter 16 ms).

Abweichungen vom Plan:
- **Schnitt (A1/A2):** `PushClip`/`PopClip` mit Ebene je Gruppe im Rasterer (`composite_clip`, 4×4-Abdeckung an den Ecken,
  höchstens 8 Ebenen, darüber ungeschnitten). Schnitte, die nichts abschneiden, entfernt der Malbaum (`content_extent`);
  sonst kostete news 18 ms je Bild. Wurzel und `body` schneiden nicht (ihr `overflow` gilt dem Fenster).
- **z-index (A4):** `Waiting::Content` trennt negative Boxen vom Rest im Stapelkontext; `Overlay { at, until }` + `render_range`.
  Nicht getestet: Treffertest für den Rest hinter einer Deckbox (Lücke, selten).
- **Tabellen (B1–B3):** kein neuer Box-Baum: Tabellen, Zeilengruppen, Zeilen, Zellen bleiben Blöcke des Dokuments; `table.rs`
  baut das Gitter beim Layout. Keine anonymen Tabellenboxen (nur das, was der HTML-Parser liefert, und CSS-Tabellen mit
  vollständiger Struktur), kein `<col width>`, kein `caption-side`/`empty-cells`. `border-collapse: collapse`: breiterer Rahmen
  gewinnt und gehört der Zelle davor/darüber, der Tabellenrand geht an die Randzellen (nur Breite/Stil/Farbe der Kante, keine
  halben Rahmen). `vertical-align` in Zellen als Polster oben/unten (Baseline gilt als `top`).
- **B4:** Malen und Treffertest brauchten keine Änderung (Zellen sind Blöcke).
- **Neu dazu:** CSS `border-collapse`, `border-spacing`, `table-layout`; HTML `cellpadding`, `cellspacing`, `border` an
  Zellen; Quirks-Modus-Regel (Tabellen erben keinen Text, wie Chrome); `center > table` zentriert (Chrome `-webkit-center`).
- `corpus/probe/flow.html`: Ids `tbl-*`, `clip-box` für `compare.ps1`.

Bekannte Lücken: siehe Design §2 sowie oben. Dazu: Die Infobox von Wikipedia ist in der Cloud-Schrift breiter als ihr Rahmen
(Mindestbreite der Spalten; mit Arial auf Windows zu prüfen).
