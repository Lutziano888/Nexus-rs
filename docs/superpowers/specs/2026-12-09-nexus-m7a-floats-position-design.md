# Nexus M7a – Floats und Position · Design

Stand: 2026-12-09 · Status: Entwurf, wartet auf Freigabe durch den Nutzer
Grundlage: `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` („Spec“), §7 (M7: Floats, `position`
absolute/fixed/sticky, `z-index`/Stacking, `overflow` clip/scroll, Tabellen; Ziel „Wikipedia sieht gut aus“).
Vorher: M6a (absolute Positionierung, `…/2026-12-08-nexus-m6a-position-design.md`), M6b (Bilder,
`…/2026-12-08-nexus-m6b-images-design.md`; im Code fertig, Abnahme auf Windows offen).

## 1. Absicht und Warum

M7 ist zu groß für einen Schritt und wird geteilt (Entscheidung des Auftrags, 2026-12-09):
- **M7a (dieses Dokument):** Floats (`float`, `clear`, Block-Formatierungskontexte), `position: fixed` und
  `sticky`, die beim Scrollen wirklich stehen bleiben, `position: relative` an Inline-Elementen.
- **M7b (später, eigener Entwurf):** `overflow` clip/scroll (Scroll-Container), `z-index`/Stacking-Feinheiten
  über M4 hinaus, Tabellen-Layout.

Seit M3 behandelt Nexus ein Float wie ein `inline-block` in der Zeile: Es steht dort, wo es im Text stünde, und
der Text fließt nicht darum. Auf `de.wikipedia.org/wiki/Rust_(Programmiersprache)` stehen dadurch Infobox und
Bilder mitten im Fluss statt rechts neben dem Text; die Korpus-Seiten nutzen `float` (Wikipedia 22, News 24,
Blog 12 Regeln) und `clear` (Wikipedia 20, Blog 19). `fixed` scrollt seit M6a mit (damalige Entscheidung des
Nutzers), `sticky` bleibt an seiner Fluss-Position; Kopfleisten von News und MDN verhalten sich dadurch anders
als im Browser.

**Erfolg:** Im Rust-Artikel stehen Infobox und Bilder rechts, der Text fließt links daran vorbei und läuft
unterhalb wieder über die volle Breite; `clear` beginnt unter den Floats. Fixe Kopfleisten bleiben beim Scrollen
am Fensterrand, `sticky`-Elemente kleben, solange ihr Elternelement sichtbar ist. Nichts wird langsamer.

## 2. Ziele, Nicht-Ziele, Anti-Ziele

**Ziele**
- `float: left|right` nach CSS 2.1 §9.5.1 (vereinfacht, §6.2), mit Breite shrink-to-fit wie heute.
- Zeilenboxen werden neben Floats verkürzt; passt in eine verkürzte Zeile nichts, rückt die Zeile unter das
  Float, das sie einengt.
- `clear: left|right|both` an Blöcken (Clearance) und an `<br clear>` (Hinweis aus HTML, schon in `hints.rs`).
- Block-Formatierungskontexte (BFC): Wurzel, Floats, absolute Boxen, `inline-block`, `flow-root`, `overflow` ≠
  `visible`/`clip`, Tabellen und Tabellenzellen (als Block ohne Tabellenlayout bis M7b), ersetzte Elemente.
  Eine BFC-Wurzel mit `height: auto` umschließt ihre Floats. Eine BFC-Wurzel im Fluss überlappt Floats nicht:
  Sie wird daneben gesetzt und schmaler gemacht, wenn ihre Breite `auto` ist, sonst unter die Floats geschoben,
  wenn sie nicht daneben passt.
- `position: fixed` bleibt beim Scrollen am Fensterrand stehen (Entscheidung des Nutzers, 2026-12-09).
- `position: sticky` mit `top` und/oder `bottom` klebt am Fensterrand, solange es in der Content-Box seines
  Elternelements bleibt (Entscheidung des Nutzers, 2026-12-09).
- `position: relative` an Inline-Elementen verschiebt ihre Fragmente (heute nur Block, atomar, Float).
- Treffertest und Mauszeiger folgen fixen und klebenden Boxen.

**Nicht-Ziele (in M7a)**
- `overflow: scroll/auto` als eigener Scroll-Container, `overflow: hidden/clip` als Beschnitt (M7b). Nur die
  BFC-Wirkung von `overflow` ≠ `visible` gehört zu M7a. Klebende Boxen beziehen sich deshalb immer auf das
  Fenster als Scroll-Container.
- Tabellenlayout, `z-index`-Feinheiten (M7b). Fixe und klebende Boxen liegen über der übrigen Seite (§6.6).
- `sticky` mit `left`/`right` (waagerechtes Scrollen gibt es nicht).
- `shape-outside`, `float: inline-start/inline-end`, `clear` an Inline-Elementen außer `<br>`.
- Inline-Elemente als Containing Block für absolute Kinder (Lücke aus M6a bleibt).
- Floats in Flex- und Grid-Containern (M8; dort ist `float` wirkungslos und wird wie heute behandelt).
- `direction: rtl`.

**Anti-Ziele**
- Keine Endlosschleife, keine Panik, kein NaN, kein quadratischer Aufwand bei vielen Floats: Pro BFC höchstens
  1 000 aktive Floats; darüber werden weitere wie heute als Inline-Block gesetzt (Entscheidung des Assistenten).
  Zeilen, die neben keinem Float Platz finden, rücken mindestens unter das unterste Float, das sie einengt; eine
  Zeile, die auch auf voller Breite nicht passt, läuft über wie heute.
- Keine Rekursion über den Box-Baum außerhalb des bestehenden Layout-Threads (wie M6a).
- Scrollen ohne fixe/klebende Boxen bleibt so schnell wie heute (Zeilen-Verschiebung im `Frame`); mit ihnen bleibt
  ein Bild unter 16 ms (Spec), gemessen mit `nexus-shot --bench-scroll`.
- `paint.ps1` (29 von 29) bleibt grün; `compare.ps1` (heute 67 von 68) verschlechtert sich nicht ohne begründete
  Verbesserung.

## 3. Rahmenbedingungen

- Rust 1.95, Edition 2024, keine neuen Crates, kein Netz in Tests, Handstil ohne rustfmt (~120 Spalten), TDD,
  Commits direkt auf `main` mit expliziten Pfaden, Zeilenenden je Datei beibehalten.
- Arbeitsort: Umsetzung in der Linux-Cloud (`cargo test --workspace --no-fail-fast`, `nexus-shot`). Der Test
  `nexus` bin `tests::existing_relative_path_on_the_command_line_opens_the_file` schlägt unter Linux schon vorher
  fehl und zählt nicht. Fenster, `paint.ps1`, `compare.ps1`, `shoot.ps1` und Abnahme nur auf dem Windows-PC.
- Heute: `build.rs` gibt Floats die Rolle `Role::Float` → `Level::Float` und hängt sie als atomares Element in die
  Inline-Inhalte (`text.rs::atomic(id, float=true)`), `inline.rs` richtet sie oben aus. `block.rs::is_bfc_root`
  erkennt BFCs (für Margin-Collapsing). `css` liefert `float`, `clear`, `position` inkl. `sticky`,
  `display: flow-root`. `layout.rs::absolutize` ist der Nachlauf mit eigenem Stapel (relativ, absolut,
  `translate`). `nexus-paint::Frame` verschiebt beim Scrollen Zeilen und malt nur den neuen Streifen (`top`).
  Der Malbaum kennt Stacking-Kontexte seit M4 (`build.rs`).

## 4. Ansätze

**Floats**
- **A – Float-Liste pro BFC im Layouter (gewählt, Entscheidung des Assistenten).** Der Layouter führt beim
  Abstieg einen Stapel von BFCs. Jeder BFC hat eine Liste platzierter Floats (Rand-Box-Rechtecke in
  BFC-Koordinaten, links/rechts). Blöcke kennen beim Layout ihren Versatz im BFC (x aus den Rändern der
  Vorfahren, y aus den schon gesetzten Geschwistern). Zeilenumbruch fragt pro Zeile die freie Breite ab.
  Entspricht dem Vorgehen von Browsern (Exclusion Space), ohne die Layout-Schleife umzubauen.
- **B – Floats im Nachlauf verschieben.** Floats erst in `absolutize` an den Rand schieben. Billig, aber der Text
  fließt nicht herum; das Ziel „Wikipedia sieht gut aus“ wird verfehlt. Verworfen.
- **C – zweiter Layout-Durchgang.** Erst ohne Floats setzen, dann mit bekannten Float-Lagen neu. Doppelte Zeit
  und trotzdem falsch bei Floats in Floats. Verworfen.

**fixed/sticky**
- **A – Deckebene (gewählt, Entscheidung des Assistenten).** Die Anzeigeliste wird in eine Seitenliste und eine
  Deckliste geteilt. Die Seite wird wie heute im `Frame` gecacht und zeilenweise verschoben; fixe und klebende
  Teilbäume liegen nur in der Deckliste und werden bei jedem Bild über eine Kopie des Seitenbilds gemalt, an
  ihrer vom Scrollwert abhängigen Lage. Kein Eingriff in das Layout beim Scrollen.
- **B – bei jedem Scrollen neu malen.** Einfach, aber jede Seite mit einer fixen Kopfleiste verliert den
  Zeilen-Cache und damit flüssiges Scrollen. Verworfen.

## 5. Entscheidungen des Nutzers

- M7 wird in M7a (Floats, `position`) und M7b (`overflow`, `z-index`, Tabellen) geteilt; M7a zuerst
  (Auftrag, 2026-12-09).
- `fixed` und `sticky` kleben in M7a wirklich (2026-12-09); das ersetzt die M6a-Entscheidung „fixed scrollt mit“.
- Abnahme mit dem vorhandenen Korpus-Artikel `de.wikipedia.org/wiki/Rust_(Programmiersprache)`; kein neuer
  Korpus-Abruf (2026-12-09).

## 6. Design

### 6.1 Box-Baum

- Ein Float wird ein Block-Kind seines Elternelements, auch wenn es zwischen Text steht: In Inline-Inhalten bleibt
  ein Platzhalter (Anker) an seiner Textstelle, damit der Zeilenumbruch weiß, ab welcher Zeile es gilt; die Box
  selbst liegt außerhalb der Zeilen. Floats tragen zu Min-/Max-Content wie atomare Elemente bei (Max-Content:
  Float-Breite plus Zeilenbreite; Min-Content: Maximum). Die genaue Darstellung im Baum (eigene `Children`-Art,
  Feld im Inline-Inhalt) entscheidet der Builder.
- Ein Float in einem Flex- oder Grid-Container (heute als Block gesetzt) bleibt, wie es ist.
- `display` eines Floats wird nach CSS 2.1 §9.7 blockifiziert (`inline` → `block`); schon heute so in `css`,
  sonst nachziehen.

### 6.2 Float-Platzierung (CSS 2.1 §9.5.1, vereinfacht)

- Jeder BFC hat eine Float-Liste. Ein neues Float wird erst gelayoutet (Breite shrink-to-fit gegen die
  Content-Breite des Elternelements), dann gesetzt:
  - Oberkante = max(aktuelle Lage im Fluss, Oberkante des zuletzt gesetzten Floats, Unterkante aller Floats der
    Gegenseite bzw. derselben Seite, die `clear` des Floats verlangt). Für ein Float in Text: die Oberkante der
    Zeile, in der sein Anker steht; passt es neben den Inhalt dieser Zeile nicht mehr, die Oberkante der nächsten
    Zeile (Browser setzen es dann unter die Zeile).
  - Waagerecht: links an die rechte Kante der linken Floats, die diese Höhe schneiden (rechts gespiegelt),
    innerhalb der Content-Box des Elternelements.
  - Passt es dort nicht (Rand-Box breiter als der freie Raum, und mindestens ein Float schneidet die Höhe), rückt
    die Oberkante an die nächste Unterkante eines schneidenden Floats und es wird neu versucht. Breiter als das
    Elternelement: steht dann links (rechts) bündig und läuft über.
- Ränder von Floats fallen nie mit anderen zusammen. Prozent-Ränder gegen die Content-Breite des Elternelements.
- Die freie Breite einer Höhe `[y, y+h)` im BFC ist die Content-Breite des Blocks minus die Floats, die diese
  Höhe schneiden und auf seiner Seite in seine Content-Box hineinragen.

### 6.3 Zeilen neben Floats

- Der Zeilenumbruch (`inline.rs::break_lines`) bekommt die verfügbare Breite pro Zeile statt einer festen Breite:
  Für jede Zeile fragt er die freie Breite ab der Zeilen-Oberkante für die Höhe der Zeile ab. Weil die Zeilenhöhe
  erst nach dem Füllen feststeht, wird mit der `line-height` des Containers als Höhe gefragt; ist die fertige
  Zeile höher und schneidet dadurch ein weiteres Float, bleibt sie trotzdem (Entscheidung des Assistenten;
  Browser setzen sie neu, der Unterschied ist meist unsichtbar).
- Passt auf die verkürzte Zeile nicht einmal die erste Umbruchstelle, rückt die Zeile an die nächste Unterkante
  eines Floats, das sie einengt, und es wird neu versucht; ohne Floats läuft sie über wie heute.
- Die Zeile beginnt an der rechten Kante der linken Floats; `text-align` richtet innerhalb der verkürzten Zeile
  aus.
- Ein Float-Anker in der Zeile setzt das Float, sobald der Umbruch seine Stelle erreicht (§6.2); danach gilt die
  neue freie Breite ab der nächsten Zeile, wenn das Float neben die aktuelle Zeile passt, ab dieser Zeile.
- Leere Zeilen (nur Anker, Leerraum) erzeugen keine Höhe.

### 6.4 Blöcke, `clear` und BFC-Wurzeln

- Normale Blöcke im Fluss ignorieren Floats (ihr Hintergrund läuft darunter durch); nur ihre Zeilen weichen aus.
- Margin-Collapsing bleibt; Floats unterbrechen es nicht. Ein Block, an dem `clear` wirkt, bekommt Clearance:
  Seine Rahmen-Oberkante liegt mindestens an der Unterkante der betroffenen Floats; ist die Clearance > 0, fällt
  sein oberer Rand nicht mit dem vorigen zusammen (vereinfacht gegenüber CSS 2.1 §9.5.2, Entscheidung des
  Assistenten).
- Eine BFC-Wurzel im Fluss (z. B. `overflow:hidden`, `flow-root`, Tabelle als Block) wird an der ersten Höhe
  gesetzt, an der ihre Rand-Box neben die Floats passt: mit `width: auto` füllt sie die freie Breite neben den
  Floats (wie Chrome), mit fester Breite rückt sie unter Floats, wenn sie nicht daneben passt.
- Eine BFC-Wurzel mit `height: auto` wächst bis zur Unterkante ihrer Floats (Rand-Box inkl. Rand). Die Wurzel des
  Dokuments wächst ebenso, damit der Scrollbereich alle Floats enthält.
- Floats eines Kind-BFC bleiben in dessen Liste und wirken außen nicht.
- Ein absolutes Element in einem Bereich mit Floats nimmt seine statische Lage wie heute (ohne Rücksicht auf
  Floats; bekannte kleine Lücke).

### 6.5 `position: relative` an Inline-Elementen

- Ein Inline-Element mit `position: relative` und `top/right/bottom/left` verschiebt im Nachlauf alle seine
  Fragmente samt Inhalt (Text, atomare Kinder) um den Versatz; Prozent gegen den Containing Block wie bei
  Blöcken. Die Zeilen bleiben, wie sie sind.

### 6.6 `fixed` und `sticky`: Deckebene

- **Layout:** unverändert. Fixe Boxen liegen wie seit M6a an ihrer Lage im ersten Bildschirm (Dokument-
  Koordinaten bei Scroll 0). Für jede klebende Box merkt sich das Layout ihre Fluss-Lage, `top`/`bottom` (aufgelöst,
  Prozent gegen die Viewport-Höhe) und die Content-Box ihres Elternelements als Grenze.
- **Anzeigeliste:** Der Malbaum malt fixe und klebende Teilbäume nicht in die Seitenliste, sondern in eine
  Deckliste, je Teilbaum eine Gruppe mit Art (fest oder klebend) und den Klebe-Daten. Ihre Malreihenfolge
  untereinander bleibt die heutige (Stacking nach M4). Sie liegen immer über der Seite; eine Seite, die
  Inhalt mit höherem `z-index` über eine fixe Leiste legt, zeigt ihn darunter (bekannte Lücke bis M7b).
  Eine fixe Box in einer klebenden (oder umgekehrt) gehört zur äußeren Gruppe.
- **Versatz je Bild:** fest: + Scrollwert (steht damit am Fensterrand). Klebend mit `top: t`: Versatz =
  clamp(Scroll + t − Fluss-Oberkante, 0, Grenze-Unterkante − Fluss-Unterkante); mit `bottom` gespiegelt gegen die
  Fensterunterkante; beide gesetzt: `top` gewinnt (vereinfacht).
- **Frame:** Das Seitenbild wird wie heute gecacht und verschoben. Gibt es Deckgruppen, malt das Bild die
  Seitenzeilen in einen Ausgabepuffer und darüber die Deckgruppen mit ihrem Versatz, beschnitten auf das
  Fenster. Ohne Deckgruppen kein zusätzlicher Aufwand. Wo der Puffer liegt und wie die Fenster-Kopie
  (`copy_xrgb`) ihn nutzt, entscheidet der Builder.
- **Treffertest:** zuerst die Deckgruppen (oberste zuerst) mit ihrem aktuellen Versatz, dann die Seite. Der
  Scrollwert kommt aus dem Fenster wie heute bei `page_point`.
- **Scrollbereich:** fixe Gruppen erweitern `extent` nicht; klebende zählen mit ihrer Fluss-Lage.
- **`nexus-shot`:** malt Scroll 0 wie heute (Deckgruppen mit Versatz bei Scroll 0 = unverändertes Bild); falls
  `nexus-shot` einen Scrollwert kennt oder bekommt, malt es die Deckgruppen mit dessen Versatz.

### 6.7 Tests

- Layout-Tests (`crates/nexus-layout/tests`, neue Datei `float.rs`): links/rechts, mehrere nebeneinander,
  Float breiter als der Rest (rückt nach unten), Text um Float (Zeilenanfang und -breite), Zeile passt nicht
  neben das Float, Float mitten im Text, `clear` left/right/both mit und ohne Rand, `<br clear=all>`,
  BFC-Wurzel umschließt Floats, `overflow:hidden`-Block neben Float (schmaler) und mit fester Breite (darunter),
  verschachtelter BFC isoliert, Float in Float, Prozent-Ränder, riesige/negative Ränder und Breiten, 2 000 Floats
  (Grenze aus §2, Laufzeit linear begrenzt), Min-/Max-Content mit Floats (`inline-block` mit Float darin).
- Nachbau Wikipedia: `div.infobox`-artige Tabelle `float:right;width:22em`, danach Absätze und ein
  `figure`/`div.thumb` `float:right;clear:right` und eine Überschrift mit `overflow:hidden` (wie `h2` in Vector);
  geprüft werden Lagen und Zeilenbreiten.
- Inline-`relative`: Fragmente verschoben, Zeilen unverändert.
- Paint-Tests (`nexus-paint`): Teilung in Seite und Deckgruppen; Versatz für fest und klebend (vor, während und
  nach dem Kleben, an der Grenze des Elternelements); Treffertest mit Scroll; `extent` ohne fixe Gruppe;
  `Frame` mit Deckgruppe: Seitenpixel unverändert gecacht, Deckpixel an der richtigen Stelle nach Scrollen.
- `corpus/probe/flow.html`: neue Ids für `compare.ps1` (Float links/rechts, Text daneben als Absatz-Box,
  `clear`, BFC daneben, BFC umschließt, Inline-`relative`). Fixe/klebende Fälle nicht (Chrome-Bild bei Scroll 0
  sagt dazu nichts).
- Korpus: `paint.ps1` 29 von 29; `compare.ps1` vorher/nachher in `corpus/BASELINE.md`, Abschnitt M7a.

## 7. Abnahme

Durch den Nutzer auf Windows, im Fenster (Release-Build), nach den offenen Schritten von M5/M6b:
1. `de.wikipedia.org/wiki/Rust_(Programmiersprache)`: Infobox rechts oben, Text links daneben und darunter über
   die volle Breite; Bilder im Text rechts mit Text daneben; Überschriften laufen nicht unter die Infobox.
2. Eine Seite mit fixer Kopfleiste (Korpus News) und eine mit `sticky` (Korpus MDN): beim Scrollen bleiben sie
   stehen bzw. kleben; Klicks auf die Leiste treffen die Leiste; Scrollen bleibt flüssig.
3. Korpus Blog, Blog-Post, HN durchblättern: nichts liegt schlimmer übereinander als vorher.

Automatisch: `cargo test --workspace --no-fail-fast`, `cargo build --workspace` ohne Warnungen, `paint.ps1`,
`compare.ps1` (Windows), `nexus-shot --bench-scroll` auf News (Cloud).

## 8. Dem Builder überlassen

- Datenstruktur der Float-Liste und des BFC-Stapels; wie der BFC-Versatz beim Abstieg mitgeführt wird.
- Darstellung des Float-Ankers im Box-Baum und in den Inline-Inhalten.
- Wie die freie Breite pro Zeile in `break_lines` hineinkommt (Rückruf, Liste, Iterator).
- Form der Deckliste (eigene `DisplayList` je Gruppe oder Bereiche in einer Liste) und des Ausgabepuffers im
  `Frame`.
- Ob `nexus-shot --layout` Floats und Klebe-Daten ausgibt; ob `nexus-shot` einen Scrollwert bekommt.
- Aufteilung in Tasks.
