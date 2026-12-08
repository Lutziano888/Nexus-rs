# Nexus M6a – Absolute Positionierung · Design

Stand: 2026-12-08 · Status: Entwurf nach Builder-Prüfung, Freigabe durch den Nutzer ausstehend
Grundlage: `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (im Folgenden „Spec“), §7 (Meilensteine).
Übergabe nach M5: `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`.

## 1. Absicht und Warum

Nach M5 lädt Nexus echte Seiten. Die Startseite `www.wikipedia.org` sieht aber kaputt aus: Die zehn großen
Sprachen („English“, „Deutsch“, „日本語“ …), die rund um den Globus stehen sollen, liegen alle übereinander an
derselben Stelle. Der Grund: Seit M3 legt Nexus Elemente mit `position: absolute/fixed` an ihre statische
Position (dorthin, wo sie im Fluss stünden) und ignoriert `top`, `right`, `bottom` und `left`; der M3-Plan hat
das bis M7 aufgeschoben.

Der Nutzer hat entschieden (2026-12-08), die absolute Positionierung vorzuziehen: als ersten Teil von M6, vor den
Bildern. Viele Seiten setzen Menüs, Abzeichen, Overlays und Kopfleisten so; alle sechs Korpus-Seiten benutzen
`position: absolute` (News 177-mal). JavaScript-Unterstützung bleibt bewusst später (M10): Sie hilft ohne
Layout-Grundlagen kaum.

**Erfolg:** Auf `www.wikipedia.org` stehen die zehn Sprachen im Kreis um die (noch leere) Globus-Fläche, so wie in
Chrome, nur ohne Bilder. Auf den Korpus-Seiten wird nichts schlechter.

## 2. Ziele, Nicht-Ziele, Anti-Ziele

**Ziele**
- `position: absolute`: `top`, `right`, `bottom`, `left` (Längen, Prozent, `auto`) gegen den Containing Block
  (CB) = Padding-Box des nächsten positionierten Vorfahren (`relative`, `absolute`, `fixed`, `sticky`); ohne einen
  solchen der initiale CB (Viewport-Größe an Dokument-Position 0,0).
- Breite: `width: auto` mit `left` und `right` gesetzt füllt den CB (CB-Breite − left − right − Ränder); sonst
  Shrink-to-fit wie heute, aber gegen die CB-Breite statt gegen die Breite des Elternelements. Prozentwerte von
  `width`, `left`, `right` und waagerechten Rändern beziehen sich auf die CB-Breite.
- Höhe: `height: auto` mit `top` und `bottom` gesetzt streckt die Box auf CB-Höhe − top − bottom − Ränder.
- `position: fixed` wie `absolute` mit dem initialen CB (siehe Nicht-Ziele: es klebt noch nicht).
- `position: sticky` bleibt an seiner Fluss-Position (wie heute), ist aber CB für absolute Nachkommen.
- Typische Screenreader-Texte (`position: absolute`, ≤ 1 × 1 px, `overflow: hidden`) bleiben unsichtbar, statt
  an ihrer neuen Stelle überzulaufen.

**Nicht-Ziele (in M6a)**
- Fixe Elemente bleiben beim Scrollen nicht stehen; sie stehen richtig im ersten Bildschirm und scrollen mit.
  Echtes Kleben (eigene Ebene wie die Adressleiste) kommt mit `sticky` später. Entscheidung des Nutzers
  (2026-12-08).
- `overflow` und `clip`/`clip-path` allgemein (M7). Nur der Screenreader-Fall oben.
- Inline-Elemente als CB (`position: relative` an einem `span`): Ein absolutes Kind nimmt den nächsten
  positionierten Vorfahren auf Block-Ebene (oder atomar). Bekannte Lücke.
- Kein neues Umbrechen des Inhalts, wenn `top`+`bottom` die Höhe strecken (siehe §4, Ansatz A).
- `z-index`, Malreihenfolge und Stacking: schon seit M4 vorhanden, unverändert.
- Bilder (M6b), Floats, Tabellen (M7).

**Anti-Ziele**
- Ein positioniertes Element, das die Seite bewusst außerhalb des Bildes setzt (`left: -9999px`), darf nicht
  sichtbar werden und den Scrollbereich nicht nach links oder oben verschieben.
- Keine Panik, kein NaN, keine Endlosschleife, kein unbegrenzter Speicher, auch bei riesigen oder negativen
  Werten, tief verschachtelten CBs oder `calc()`-Ausdrücken. Keine Rekursion über den Box-Baum außerhalb des
  bestehenden Layout-Threads; die Nachbearbeitung läuft wie `absolutize` mit eigenem Stapel.
- Die Zeichenprüfungen (`corpus/probe/paint.ps1`, heute 29 von 29) bleiben grün; der Vergleich mit Chrome
  (`compare.ps1`, heute 52 von 53 innerhalb 1 px) darf sich nicht verschlechtern, ohne dass die Abweichung als
  Verbesserung begründet ist.

## 3. Rahmenbedingungen

- Wie bisher: Rust 1.95, Edition 2024, keine neuen Crates, kein Netz in Tests, Handstil ohne rustfmt
  (~120 Spalten), TDD, Commits direkt auf `main` mit expliziten Pfaden.
- Betroffen ist fast nur `nexus-layout`; `nexus-css` liefert `position`, `inset`, `overflow_x/y` schon.
- Heute: `block.rs::layout_children` und `inline.rs` legen Out-of-flow-Boxen mit der Breite des Elternelements
  shrink-to-fit an ihre statische Position (relativ zur Content-Box des Elternelements);
  `layout.rs::absolutize` macht danach alle Koordinaten absolut und verschiebt `position: relative`.

## 4. Ansätze

- **A – Nachlauf (gewählt).** Das Layout bleibt in seiner Reihenfolge. Neu: (1) Beim Layout kennt der Layouter
  die CB-Breite jedes absoluten Elements (Stapel der positionierten Vorfahren, Breiten sind beim Abstieg schon
  bekannt) und rechnet Breite und waagerechte Prozente dagegen. (2) Im Abschlussdurchlauf (`absolutize`), in dem
  die absoluten Koordinaten des CB schon feststehen, setzt er die Box nach `top/right/bottom/left` gegen die
  Padding-Box des CB; ohne Angabe bleibt die statische Position. `top`+`bottom` strecken nur die Höhe.
  Klein, geringes Risiko für das Bestehende.
- **B – wie Browser.** Absolute Boxen erst layouten, wenn ihr CB fertig ist (CSS 2.1 §10.3.7, §10.6.4), mit
  vollem Neu-Layout bei gestreckter Höhe. Korrekter in Sonderfällen (Prozent-Höhen von Kindern einer gestreckten
  Box), aber ein tiefer Umbau der Layout-Schleife. Später möglich, wenn A nicht reicht.
- **C – nur verschieben.** Offsets gegen das Elternelement anwenden, ohne CB. Bricht bei `right: 0` und Prozenten;
  hilft dem Portal nicht. Verworfen.

Der Nutzer hat das Wie überlassen; gewählt ist A (Entscheidung des Assistenten).

## 5. Entscheidungen des Nutzers

- Absolute Positionierung vor den Bildern, als erster Teil von M6 (2026-12-08).
- `position: fixed` scrollt vorerst mit; richtig im ersten Bildschirm reicht (2026-12-08).
- JavaScript später, nach Layout-Grundlagen und Bildern (2026-12-08).

## 6. Design

### 6.1 Containing Block

- Positioniert = `position` ≠ `static`. Der CB eines `absolute`-Elements ist die Padding-Box des nächsten
  Vorfahren-Box auf Block-Ebene oder atomar, die positioniert ist; Inline-Vorfahren werden übersprungen.
  Für `fixed` und ohne solchen Vorfahren: der initiale CB, Rechteck (0, 0, Viewport-Breite, Viewport-Höhe) in
  Dokument-Koordinaten.
- CB-Breite ist beim Layout des absoluten Elements bekannt: Auch ein shrink-to-fit-CB (inline-block, Float,
  anderes absolutes Element) legt seine Breite aus seinen Min-/Max-Content-Größen fest, bevor er seine Kinder setzt.
  Absolute Kinder tragen zu diesen Größen nichts bei (wie heute, CSS 2.1). Der Stapel der CBs im Layouter trägt
  Padding-Box-Breite und, falls schon bekannt, die definite Höhe (CB mit fester `height`).
- CB-Höhe und CB-Lage werden sonst erst im Nachlauf gebraucht, wenn sie feststehen.
- Der initiale CB nutzt die Viewport-Größe des Layout-Laufs. Weil das Fenster seit M5 bei reiner Höhenänderung nicht
  neu layoutet (R16), bleiben `fixed`-Boxen mit `bottom`/Prozent-Höhe dann bis zum nächsten Layout stehen – wie
  `vh`-Einheiten heute. Bekannte Lücke (Entscheidung des Assistenten).

### 6.2 Waagerecht (CSS 2.1 §10.3.7, vereinfacht)

- `left` gesetzt: Rand-Box beginnt bei CB.x + left. Sonst `right` gesetzt: Rand-Box endet bei CB.x + CB.Breite −
  right. Sonst statische Position (wie heute).
- `width: auto`, `left` und `right` gesetzt: Breite = CB-Breite − left − right − waagerechte Ränder, Polster und
  Rahmen, mindestens 0; der Inhalt wird mit dieser Breite gesetzt. Sonst `width: auto`: shrink-to-fit gegen die
  verfügbare Breite nach CSS 2.1 §10.3.7: nur `left` gesetzt → CB-Breite − left; nur `right` gesetzt →
  CB-Breite − right; keins gesetzt → wie heute (Breite des Elternelements ab der statischen Position), weil die
  statische Lage relativ zum CB beim Layout noch nicht feststeht (Entscheidung des Assistenten). `margin: auto`
  waagerecht zählt als 0 (Zentrieren mit `left:0;right:0;margin:auto`
  ist eine bekannte Lücke, falls der Builder es nicht billig mitnimmt – dann im Plan nennen).
- `direction: rtl` wird nicht gesondert behandelt (wie im übrigen Layout).

### 6.3 Senkrecht (CSS 2.1 §10.6.4, vereinfacht)

- `top` gesetzt: y = CB.y + top. Sonst `bottom` gesetzt: Box endet bei CB.y + CB.Höhe − bottom. Sonst statisch.
- Prozente von `top`/`bottom` beziehen sich auf die CB-Höhe (im Nachlauf bekannt).
- `height: auto`, `top` und `bottom` gesetzt: Höhe = CB-Höhe − top − bottom − senkrechte Ränder, Polster, Rahmen,
  mindestens 0. Kinder werden nicht neu gesetzt (Ansatz A).
- Prozent-`height` (und `min-/max-height`) der absoluten Box selbst, etwa das häufige Overlay
  `top:0;left:0;width:100%;height:100%`: gegen die CB-Höhe. Ist sie beim Layout definit (Stapel, §6.1), wird damit
  gesetzt; sonst löst der Nachlauf den Prozentwert gegen die dann bekannte CB-Höhe auf und streckt die Box, ohne
  die Kinder neu zu setzen (Entscheidung des Assistenten).
- Die statische Lage berechnet das Layout wie heute (auch beim Margin-Collapsing durch das Elternelement); der
  Nachlauf überschreibt sie nur in der Achse, in der ein Offset gesetzt ist.

### 6.4 Verschieben samt Inhalt

- Die neue Lage gilt für die Box und ihren ganzen Teilbaum (Kinder, Inline-Fragmente, Marker); der Nachlauf
  arbeitet mit Versatz, wie heute bei `position: relative`.
- Ein absolutes Element in einem absoluten Element nutzt die schon verschobene Lage seines CB.
- Ein relativ positionierter CB verschiebt seine absoluten Nachkommen mit (er ist CB in seiner verschobenen Lage).

### 6.5 Screenreader-Texte

Ein Element mit `position: absolute`/`fixed`, `overflow` (x oder y) ≠ `visible` und einer Rahmen-Box von höchstens
1 × 1 px (gemessen nach dem Nachlauf) zeichnet weder sich noch seinen Teilbaum und wird samt Teilbaum vom
Treffertest nicht getroffen (`clip: rect(0 0 0 0)` und
`clip-path` werden nicht geparst; dieses Muster deckt `.sr-only`/`.visually-hidden` der gängigen Frameworks
ab). Wo im Code das sitzt (Layout-Markierung, Paint oder beides), entscheidet der Builder.

### 6.6 Malen, Treffertest, Scrollbereich

- Malreihenfolge und Stacking bleiben (positionierte Boxen werden seit M4 zurückgestellt gemalt).
- Der Treffertest folgt den neuen Koordinaten von selbst.
- Der Scrollbereich (`DisplayList::extent`) wächst mit Boxen, die unter das bisherige Seitenende reichen; Boxen
  links oder oberhalb von 0 erweitern ihn nicht (Anti-Ziel).

### 6.7 Tests

- Layout-Tests mit kleinem HTML und erwarteten Box-Positionen (wie in `crates/nexus-layout/tests`): je Fall in
  §6.1–6.5, darunter: `right:0`, Prozent-Offsets, `left`+`right` mit `width:auto`, `top`+`bottom`, kein
  positionierter Vorfahr (initialer CB), `fixed`, `sticky` als CB, Inline-`relative` übersprungen, verschachtelte
  absolute Elemente, relativer CB mit Versatz, `left:-9999px`, riesige und NaN-artige Werte (`calc`), 1×1-Fall.
- Ein Nachbau der Portal-Mitte als Layout-Test. Das echte Portal-CSS (abgerufen 2026-12-08, `<style>` im HTML von
  `www.wikipedia.org`) nutzt nur: `.central-featured{position:relative;height:32.5rem;width:54.6rem;max-width:100%;
  margin:0 auto}`, `.central-featured-lang{position:absolute;width:15.6rem}` und
  `.lang1{top:0;right:60%}` `.lang2{top:0;left:60%}` `.lang3{top:20%;right:70%}` `.lang4{top:20%;left:70%}`
  `.lang5{top:40%;right:72%}` `.lang6{top:40%;left:72%}` `.lang7{top:60%;right:70%}` `.lang8{top:60%;left:70%}`
  `.lang9{top:80%;right:60%}` `.lang10{top:80%;left:60%}` (kein `transform`). Der Test prüft die zehn erwarteten
  Positionen daraus.
- Ob das Portal zusätzlich als Korpus-Seite mit Chrome-Referenzbild aufgenommen wird (dafür ein Abruf von
  `www.wikipedia.org` samt CSS), entscheidet der Plan; ohne Referenzbild prüft der Nutzer bei der Abnahme.
- Korpus: `paint.ps1` 29 von 29; `compare.ps1` vorher und nachher je Seite messen und in `BASELINE.md`
  festhalten; jede Seite, die sich verschlechtert, mit Grund.

## 7. Abnahme

Durch den Nutzer, im Fenster (Release-Build):
1. `www.wikipedia.org` eintippen → die zehn Sprachen stehen im Kreis um die leere Globus-Fläche, nicht übereinander.
2. `de.wikipedia.org/wiki/Rust_(Programmiersprache)` → sieht mindestens so gut aus wie vorher; keine Sprungmarken
   („Zum Inhalt springen“) oder Screenreader-Texte sichtbar, die vorher versteckt waren.
3. Die Korpus-Seiten Blog, News, MDN im Fenster durchblättern: nichts liegt schlimmer übereinander als vorher.

Automatisch: `cargo test --workspace`, `paint.ps1`, `compare.ps1` (Ergebnis in `corpus/BASELINE.md`, Abschnitt M6a).

## 8. Dem Builder überlassen

- Datenstruktur für den Stapel der CBs im Layouter und wie die CB-Box im Nachlauf gefunden wird.
- Ob `left:0;right:0;margin:auto` (Zentrieren) mitgenommen wird.
- Wo die Screenreader-Regel sitzt (§6.5).
- Aufteilung in Tasks; ob `nexus-shot --layout` die CB-Zuordnung ausgibt.
