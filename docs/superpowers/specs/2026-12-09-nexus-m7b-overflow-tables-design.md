# Nexus M7b – `overflow`, `z-index`/Deckebene, Tabellen · Design

Stand: 2026-12-09 · Status: Entwurf, wartet auf Freigabe durch den Nutzer
Grundlage: `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` („Spec“), §7 (M7: `z-index`/Stacking,
`overflow` clip/scroll, Tabellen; Ziel „Wikipedia sieht gut aus“).
Vorher: M7a (Floats, `fixed`/`sticky`), `docs/superpowers/specs/2026-12-09-nexus-m7a-floats-position-design.md`;
Abnahme und Lücken in `corpus/BASELINE.md`, Abschnitt M7a.

## 1. Absicht und Warum

M7a hat Wikipedia-Artikel in Form gebracht. Was noch kaputt aussieht, hat drei Ursachen, die alle in M7 stehen:
1. **`overflow` schneidet nichts ab.** Auf `www.tagesschau.de` läuft das Menü der klebenden Kopfzeile (38 px hoch,
   `overflow: hidden`) als 352 px hohe Liste über den Aufmacher. Der Korpus hat 133-mal `overflow: hidden`, 24-mal
   `auto`, 12-mal `scroll`, 36-mal `text-overflow: ellipsis`.
2. **Die Reihenfolge der Ebenen stimmt nicht.** `z-index` wirkt nur als Stapelkontext (M4), nicht als Sortierung;
   die Deckebene aus M7a (`fixed`/`sticky`) liegt immer über der Seite, auch wenn die Seite etwas bewusst darüber
   legt.
3. **Es gibt kein Tabellenlayout.** Tabellen sind seit M3 Blöcke, die auf ihre Breite schrumpfen; Zellen stehen
   untereinander. Betroffen: die Wikipedia-Infobox (Zeilen „Paradigmen: …“ stehen als Liste), `wikitable`s, Hacker
   News (ganze Seite eine Tabelle), MDN-Tabellen, Blog (1 Tabelle).

**Erfolg:** Auf tagesschau.de erscheint das Menü nicht mehr über dem Aufmacher. Die Wikipedia-Infobox hat zwei
Spalten (Name links, Wert rechts) wie in Chrome; Hacker News hat Titel, Punkte und Kommentare in Spalten. Die
Seitenabstände bleiben, nichts wird langsamer.

## 2. Ziele, Nicht-Ziele, Anti-Ziele

**Arbeitspaket A: `overflow` und Ebenen**
- `overflow` (x, y) ≠ `visible` schneidet die Nachkommen an der Padding-Box ab, mit den inneren Rundungen von
  `border-radius`. Wert `clip`, `hidden`, `scroll` und `auto` zeichnen gleich (siehe Nicht-Ziele zum Scrollen).
- Der Schnitt gilt für alles, dessen Containing Block die Box oder ein Nachkomme ist: auch für positionierte
  Nachkommen, die später gemalt werden. Absolute Boxen, deren Containing Block außerhalb liegt, und `fixed` werden
  nicht geschnitten.
- `overflow` schneidet auch die Treffer: Was nicht sichtbar ist, trifft die Maus nicht.
- Der Scrollbereich der Seite (`extent`) wächst nicht durch abgeschnittenen Inhalt.
- `text-overflow: ellipsis` (einzeilig, mit `overflow` ≠ `visible` und `white-space: nowrap`): Die Zeile endet mit „…“.
- `z-index` sortiert (CSS 2.1 Appendix E, vereinfacht): negative Werte hinter dem Inhalt des Kontexts, `auto` und 0 in
  Baumreihenfolge, positive aufsteigend (bei Gleichstand Baumreihenfolge).
- Die Deckebene (`fixed`/`sticky`) bekommt ihren Platz in dieser Reihenfolge: Malt die Seite nach der Deckbox noch
  etwas im selben Stapelkontext (anderes positioniertes Element oder höheres `z-index`), wird dieser Rest nach der
  Deckbox noch einmal über sie gemalt.

**Arbeitspaket B: Tabellen** (CSS 2.1 §17, automatisches Layout, vereinfacht)
- `display: table`, `inline-table`, `table-row-group`/`-header-group`/`-footer-group`, `table-row`, `table-cell`,
  `table-caption`, `table-column(-group)` (Breiten), mit anonymen Zeilen und Zellen, wo sie fehlen (§17.2.1).
- `colspan`, `rowspan`, `<col width>`, `width`-Angaben an Tabelle und Zellen (px, %), `cellpadding`, `cellspacing`,
  `border` (Attribute aus HTML, schon in `hints.rs`), `border-collapse` (`separate`, `collapse`), `border-spacing`,
  `table-layout: fixed`, `vertical-align` in Zellen (`top`, `middle`, `bottom`, `baseline`), `empty-cells`,
  `caption-side: top|bottom`.
- Spaltenbreiten: Min-/Max-Content je Zelle (vorhandene Größenfunktionen), Verteilen nach Max-Content, Prozent und
  festen Breiten; Zeilenhöhen aus den höchsten Zellen, `rowspan` verteilt auf die Zeilen.
- Malen: Hintergründe in der Reihenfolge Tabelle, Spaltengruppe/Spalte, Zeilengruppe, Zeile, Zelle; Rahmen getrennt
  oder zusammengefallen (1-px-Gitter wie Chrome, höchster Rang gewinnt: Breite, dann Stil, dann Zelle vor Zeile vor
  Tabelle).

**Nicht-Ziele (in M7b)**
- **Scrollen in `overflow: scroll/auto`** (Mausrad, Scrollbalken): Der Inhalt wird abgeschnitten, aber nicht
  verschiebbar; wer ihn sehen will, sieht ihn nicht. Das ist eine Entscheidung des Assistenten: Echte Scroll-
  Container brauchen Zustand je Box, Mausrad-Ziel und Balken und sind für Lesen von Wikipedia nicht nötig. Kommt
  nach M8, wenn der Bedarf klar ist. Seiten mit `overflow-x: auto` um breite Tabellen zeigen sie abgeschnitten.
  (Der Nutzer kann das ändern.)
- `sticky` bezieht sich weiter auf das Fenster, nicht auf einen Scroll-Container.
- `position: sticky` an Tabellenköpfen (`thead`), `table-layout` mit `min-content`/`max-content`, `display: table`
  mit `float` an Zellen, Spalten mit `visibility: collapse`, `border-style: groove/ridge` zusammengefallen (wie
  `solid`), mehrspaltige Tabellen mit `writing-mode`, Tabellen in Flex-/Grid-Containern (M8/M9).
- `clip`/`clip-path`, `mask`, `overscroll-behavior`, `scrollbar-width` und Scrollbalken-Malerei.
- Das Ende des Stapelkontexts: Inhalt, den nur ein äußerer Kontext später malt, wird über einer Deckbox nicht neu
  gemalt (bekannte Lücke).

**Anti-Ziele**
- Keine Rekursion über den Box-Baum außerhalb des Layout-Threads (wie M6a/M7a); Tabellen mit 10 000 Zellen und
  verschachtelte Tabellen (Tiefe 20) laufen ohne Stapelüberlauf und in unter 100 ms (Debug-Build: unter 1 s).
- Kein NaN, keine Endlosschleife, kein unbegrenzter Speicher: `colspan`/`rowspan` bis 1 000 (wie Chrome), Spalten
  höchstens 1 000, Zeilen höchstens 65 000; mehr wird abgeschnitten.
- Scrollen bleibt unter 16 ms (Spec); ein Schnitt kostet beim Malen nur, wo er wirkt (Bänder, Bounds).
- Seiten ohne `overflow` ≠ `visible`, ohne Tabellen und ohne Deckebene malen bitgleich wie vorher.
- `paint.ps1` (29 von 29) bleibt; `compare.ps1` (74 von 75) verschlechtert sich nicht ohne begründete Verbesserung.

## 3. Rahmenbedingungen

- Rust 1.95, Edition 2024, keine neuen Crates, kein Netz in Tests, Handstil ohne rustfmt (~120 Spalten), TDD,
  Commits direkt auf `main` mit expliziten Pfaden, Zeilenenden je Datei beibehalten.
- Umsetzung in der Linux-Cloud (`cargo test --workspace --no-fail-fast`, `nexus-shot`); Fenster, `paint.ps1`,
  `compare.ps1`, `shoot.ps1` und Abnahme auf dem Windows-PC.
- Heute: `css` liefert `overflow_x/y`, `display` kennt alle Tabellenwerte, `hints.rs` kennt `cellpadding`,
  `cellspacing`, `border`, `width`, `align`/`valign`. `block.rs::is_bfc_root` kennt `overflow` ≠ `visible` als BFC.
  `build.rs` (Layout) macht Tabellen zu Blöcken (`Display::Table` schrumpft in `layout_box`), Tabellenteile zu
  Blöcken; `TableColumn(Group)` sind `Skip`. `nexus-paint` malt Stapelkontexte (M4) mit zurückgestellten
  positionierten Boxen, Deckgruppen (M7a), kennt für Bilder eine Schnittmaske (`Item::Image { clip, radii }`), aber
  keinen allgemeinen Schnitt. `extent` summiert Rechtecke der Seitenliste.

## 4. Ansätze

**Schnitt**
- **A – Schnitt-Einträge in der Anzeigeliste (gewählt, Entscheidung des Assistenten).** `Item::PushClip { rect,
  radii }` / `Item::PopClip` um die Nachkommen einer `overflow`-Box. Positionierte Nachkommen, die zurückgestellt
  gemalt werden, bekommen die Schnitte ihrer Vorfahren bis zu ihrem Containing Block beim Malen neu aufgesetzt. Der
  Rasterer führt einen Stapel von Masken (wie bei Deckkraft-Gruppen); Bounds machen Culling billig.
- **B – Schnitt im Layout** (Boxen abschneiden). Verwirft Inhalt, trifft Text und Rundungen nicht. Verworfen.

**Deckebene und `z-index`**
- **A – Rest nach der Deckbox neu malen (gewählt, Entscheidung des Assistenten).** Jede Deckgruppe merkt sich, wo in
  der Seitenliste sie stand und wo ihr Stapelkontext endet. Das `Frame` malt die Seite wie heute (gecacht,
  gescrollt), dann die Deckgruppe, dann nur diesen Rest (Bereich der Seitenliste) noch einmal über das Fenster. Der
  Rest ist klein: unter den Boxen sind nur die später gemalten, positionierten.
- **B – alles in einer Liste mit Schichten** (Seite in „unter“ und „über“ teilen, beide gecacht). Mehr Speicher und
  Komplexität für denselben Gewinn. Verworfen.

**Tabellen**
- **A – eigener Tabellen-Layouter (gewählt, Entscheidung des Assistenten).** `Display::Table` bekommt eine eigene
  Box-Art im Baum (Gitter aus Zeilen und Zellen); das Layout setzt Spalten und Zeilen, dann jede Zelle als
  BFC-Wurzel in ihrer Breite. Wiederverwendet `intrinsic()` (Min-/Max-Content) und `layout_box`.
- **B – Tabellen als Flex/Grid nachbilden.** Gibt es noch nicht (M8/M9) und passt nicht zu `colspan`. Verworfen.

## 5. Entscheidungen des Nutzers

- M7 ist in M7a und M7b geteilt (Auftrag, 2026-12-09). Das Scrollen in `overflow: scroll/auto` ist nicht in M7b
  (Entscheidung des Assistenten, 2026-12-09, vom Nutzer änderbar).
- Weitere Entscheidungen stehen unter „Dem Builder überlassen“ und in den Ansätzen.

## 6. Design

### 6.1 Schnitt (Arbeitspaket A)

- Eine Box schneidet, wenn `overflow_x` oder `overflow_y` ≠ `visible` ist. Der Schnitt ist ihre Padding-Box (Rahmen
  abgezogen) mit den Rundungen minus Rahmenbreite; bei nur einer geschnittenen Achse ist die andere unbegrenzt.
  Die Box selbst (Hintergrund, Rahmen) wird nicht geschnitten.
- `Item::PushClip { rect, radii }` und `Item::PopClip` umschließen Inhalt und Nachkommen einer Box (in Block- und
  Inline-Reihenfolge). Verschachtelte Schnitte schneiden sich (Schnittmenge, Stapel im Rasterer). `bounds` des
  Paars = der Schnitt; der Rasterer überspringt das Paar samt Inhalt, wenn das Band es nicht trifft.
- Zurückgestellte (positionierte, transluzente) Nachkommen: Beim Malen ruft der Malbaum die Schnitte der Vorfahren
  bis zum Containing Block auf (nächster positionierter oder transformierter Vorfahr; für `fixed` nur bis zum
  transformierten Vorfahr). Dafür braucht er die Elternbeziehung, die der Box-Baum nicht speichert: einmal beim
  Start eine Elternliste bauen.
- `extent`: Rechtecke von Einträgen innerhalb eines Schnitts zählen nur, soweit sie den Schnitt schneiden.
- Treffertest: ein Punkt außerhalb des Schnitts trifft nichts in der Box (Teilbaum), wohl aber die Box selbst.
  Für zurückgestellte Nachkommen gilt dasselbe Vorfahrenstück wie beim Malen.
- Layout: `overflow` ≠ `visible` macht die Box zur BFC-Wurzel (schon so); `scroll` reserviert keinen Balken.
- `text-overflow: ellipsis`: Beim Zeilenbau einer Box mit `overflow` ≠ `visible`, `white-space: nowrap` und
  `text-overflow: ellipsis` wird die einzige Zeile hinter der letzten ganz passenden Stelle gekürzt; das Zeichen „…“
  wird mit der Schrift der Zeile gesetzt. Wo es nicht passt (zwei Zeilen, `pre`), bleibt es beim Schnitt.

### 6.2 `z-index` und Deckebene (Arbeitspaket A)

- Der Malbaum sortiert die zurückgestellten Boxen eines Stapelkontexts: `z-index` < 0 vor dem Inhalt des Kontexts
  (nach dessen Hintergrund), dann Inhalt, dann `auto`/0 in Baumreihenfolge, dann > 0 aufsteigend. Bisher gilt
  durchgehend Baumreihenfolge.
- `Overlay` bekommt `at: usize` (Anzahl der Einträge der Seitenliste, als die Deckbox begann) und `until: usize`
  (Einträge, als ihr Stapelkontext endete). Gilt `at < until`, malt das `Frame` nach der Deckgruppe die Einträge
  `[at, until)` der Seitenliste erneut über das ganze Fenster (Band = Fenster; Einträge, die das Fenster nicht
  treffen, fallen durch die Bounds heraus). Ausgeglichene Deckkraft-Gruppen in diesem Bereich bleiben ausgeglichen;
  das stellt der Builder beim Aufzeichnen sicher (Bereich an den Gruppen ausrichten).
- Ein Deckgruppen-Paar, das sich nicht schneidet, bleibt ohne Rest (kein Mehraufwand ohne Überdeckung).
- Der Treffertest folgt derselben Reihenfolge: ein Eintrag im Rest liegt über der Deckbox.

### 6.3 Tabellenbaum (Arbeitspaket B)

- Box-Baum: `BoxKind::Table` mit Spaltenzahl, Spaltenbreiten und Zellraster; Kinder sind Zeilengruppen, Zeilen und
  Zellen als Boxen (Level `Block`, eigene `BoxKind`-Rolle), Beschriftungen als Block über oder unter dem Gitter.
  Fehlende Teile ergänzt der Baumbau als anonyme Boxen (§17.2.1): Zellen ohne Zeile, Zeilen ohne Tabelle, Text
  direkt in Tabellen und Zeilen. `<col>`/`<colgroup>` gehen als Spaltenbreiten, nicht als Boxen in den Baum.
- Die Zelle ist eine BFC-Wurzel (`is_bfc_root`); ihr Inhalt wird mit der Spaltenbreite gesetzt.
- `inline-table` ist atomar (wie `inline-block`), `table` im Fluss ein Block, der sich nicht von Floats überlappen
  lässt (BFC-Wurzel, M7a §6.4).

### 6.4 Tabellenlayout (Arbeitspaket B)

1. **Gitter:** Zellen auf Zeilen und Spalten legen (`colspan`/`rowspan`, belegte Felder überspringen), Spalten- und
   Zeilenzahl begrenzen (§2).
2. **Spaltenbreiten (auto):** Je Spalte Min- und Max-Content aus den einspaltigen Zellen; mehrspaltige verteilen
   ihren Bedarf auf ihre Spalten. Feste und Prozent-Breiten setzen Spalten fest. Verfügbar: bei `width: auto` die
   Breite des Containing Blocks (die Tabelle schrumpft auf ihren Inhalt, höchstens bis dahin), sonst die gesetzte
   Breite. Reicht der Platz für Max-Content, bekommen die Spalten ihn; sonst von Min-Content aus nach Max-Content
   verteilen; unter Min-Content wird die Tabelle breiter als ihr Container. Überschuss bei fester Breite geht
   anteilig nach Max-Content auf die Spalten ohne feste Breite.
3. **`table-layout: fixed`:** Breiten aus der ersten Zeile (Zellen und `col`), Rest gleichmäßig; Inhalt bestimmt
   nichts.
4. **Zeilenhöhen:** Jede Zelle mit ihrer Spaltenbreite setzen; Zeilenhöhe = höchste Zelle (und gesetzte `height`);
   `rowspan`-Zellen verteilen Fehlhöhe auf ihre Zeilen. Zelleninhalt nach `vertical-align` in der Zeile verschieben
   (Baseline: erste Zeilengrundlinie, an der höchsten ausgerichtet).
5. **Maße:** Zwischenräume (`border-spacing`) um und zwischen Zellen; Tabellenrand und -polster außen. Mit
   `border-collapse: collapse` fallen Rahmen zu einem Gitter zusammen: je Kante gewinnt breiterer Rahmen vor Stil
   (`double` > `solid` > `dashed` > …) vor Zelle > Zeile > Zeilengruppe > Spalte > Tabelle; die Tabelle trägt die halbe
   Rahmenbreite außen. Die Verteilung auf Zellen entscheidet der Builder; Ziel: Lage der Zellen innerhalb 1 px von Chrome.
6. **Beschriftung:** über oder unter dem Gitter, so breit wie die Tabelle.

### 6.5 Malen und Treffer (Arbeitspaket B)

- Hintergründe in der Reihenfolge aus §2; Zellen malen ihren Hintergrund nur mit `empty-cells: show` oder
  Inhalt, wenn `border-collapse: separate`.
- Treffertest: Zelle, dann Zeile, dann Tabelle, wie Blöcke (die Hintergründe liegen übereinander).
- `nexus-shot --layout` gibt Tabellen mit Spalten und Zeilen aus.

### 6.6 Tests

- Layout: je Fall in §6.4 ein Test mit kleinem HTML und erwarteten Zellrechtecken (feste Spalten, Prozent,
  automatisch, `colspan`, `rowspan`, `vertical-align`, `table-layout: fixed`, `cellspacing`/`cellpadding`,
  `border-collapse`, Beschriftung, fehlende Zeilen und Zellen, Tabelle in Tabelle, `inline-table`, Tabelle neben Float,
  1 000 × 10 Zellen, Tiefe 20, `colspan=100000`, NaN-artige Werte).
- Nachbauten: Wikipedia-Infobox (`float:right; width:22em`, Kopfzeile mit `colspan=2`, Zeilen mit `th`/`td`), `wikitable`
  mit `border-collapse`, die Hacker-News-Zeilenstruktur (`tr.athing` + `tr` mit `td.subtext`).
- Schnitt: Paint-Tests (Schnitt umschließt Inhalt, verschachtelt, mit Rundung, positioniertes Kind eines
  geschnittenen Vorfahren geschnitten, `fixed` nicht; `extent`; Treffertest; `text-overflow`).
- Ebenen: Sortierung nach `z-index`; Deckbox mit Rest (`overlay_rest_paints_over_the_fixed_box`), Deckbox ohne
  Überdeckung hat keinen Rest; Treffer.
- `corpus/probe/flow.html`: neue Ids für `compare.ps1` (Tabellenzellen in jedem Fall von §6.4, `overflow` mit
  `text-overflow`).
- Korpus: `paint.ps1` 29 von 29, `compare.ps1` vorher/nachher; `nexus-shot --bench-scroll` auf `news` und Tabellen-
  lastigen Seiten (`hackernews`); `first_paint_ms` je Seite nicht schlechter als +5 %. Ergebnis in
  `corpus/BASELINE.md`, Abschnitt M7b.

## 7. Abnahme

Durch den Nutzer, im Fenster (Release-Build). Nach Arbeitspaket A:
1. `www.tagesschau.de`: Kein Menü mehr über dem Aufmacher; die Kopfzeile bleibt beim Scrollen stehen.
2. `de.wikipedia.org/wiki/Rust_(Programmiersprache)`: sieht mindestens so gut aus wie nach M7a.

Nach Arbeitspaket B:
3. Rust-Artikel: Infobox mit zwei Spalten (Name | Wert), Tabellen im Text mit Gitter.
4. `news.ycombinator.com` (Korpus `hackernews`): Rang, Titel, Punkte und Kommentare in Spalten wie in Chrome.
5. MDN, Blog: nichts schlechter als vorher.

Automatisch: `cargo test --workspace --no-fail-fast`, `paint.ps1`, `compare.ps1` (`BASELINE.md`, Abschnitt M7b),
`nexus-shot --bench-scroll`.

## 8. Dem Builder überlassen

- Form der Schnitt-Einträge im Rasterer (Maskenstapel, Pixmap-Ebene) und der Elternliste.
- Darstellung von Aufzeichnungsposition und Ende im `Overlay` und im Malbaum (Bereiche, Marken).
- Datenstruktur des Tabellengitters im Box-Baum, Verteilung der Spaltenbreiten im Einzelnen, Rundung auf Pixel.
- Wie die zusammengefallenen Rahmen auf Zellen verteilt und gemalt werden.
- Aufteilung in Tasks; ob `text-overflow` in Paket A oder als letzter Task folgt.
