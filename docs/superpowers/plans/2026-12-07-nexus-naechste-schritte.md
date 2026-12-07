# Nexus: nächste Schritte nach M4 – Übergabe

> **Für einen neuen Chat:** Diese Datei zuerst ganz lesen, dann mit dem ersten offenen Schritt weitermachen.
> Startsatz zum Kopieren: „Lies `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md` und mach mit
> Schritt N weiter.“ Antworte dem Nutzer auf Deutsch.

**Spec:** `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (Meilensteine in §7)
**Letzter Plan:** `docs/superpowers/plans/2026-12-06-nexus-m4-paint.md`
**Baseline:** `corpus/BASELINE.md`

## Stand am 2026-12-07

- M0–M4 sind fertig und liegen auf `main`, nichts ist gepusht. Der letzte Commit ist `3cc2ad7` (Lücke R11
  geschlossen: Textdekoration eines Inlines erreicht jetzt Blöcke darin, z. B. `<a href><h3>Titel</h3></a>`).
- `cargo test --workspace` ist grün, `cargo build --workspace` hat 0 Warnungen.
- `powershell -File corpus/probe/paint.ps1` steht bei 29 von 29.
- `powershell -File corpus/probe/compare.ps1` steht bei `within 1px: 52 of 53` (die Abweichung `cb-line` ist
  seit M3 bekannt).
- Offen für die formale Abnahme von M4 sind nur noch die zwei Prüfungen durch den Nutzer (Schritt 1).

## Arbeitsregeln (gelten für jeden Schritt)

- Commits direkt auf `main`, nur mit expliziten Pfaden (`git add <pfade>`, nie `git add -A`). Nie pushen, nie
  stash, reset oder Branch wechseln: andere Sitzungen arbeiten im selben Checkout.
- Commit-Nachrichten enden mit `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Zeilenenden je Datei beibehalten. Viele Dateien sind CRLF (z. B. `nexus-layout/src/tree.rs`, `inline.rs`,
  `dump.rs`, `build.rs`, `block.rs`, `nexus-css/src/cascade.rs`), `nexus-paint` ist LF. Vor dem Bearbeiten
  mit `git ls-files --eol <datei>` prüfen. Neue Dateien LF.
- Kein rustfmt; Handstil mit höchstens ~120 Spalten.
- Downloads nur mit Erlaubnis des Nutzers: vor jedem cargo-Befehl, der neue Crates holt, und vor
  `corpus/fetch.ps1` die Crates bzw. Seiten nennen und fragen.
- TDD: erst der fehlschlagende Test, dann der Code (superpowers:test-driven-development).
- Fertig heißt: `cargo test --workspace` grün, `cargo build --workspace` ohne Warnungen, `paint.ps1` weiter
  29 von 29 (oder mehr, wenn Regionen dazukommen), und bei Layout-Änderungen `compare.ps1` weiter 52 von 53.
- Keine Rekursion über Box-Baum oder Display-Liste in `nexus-paint` (Arbeitsstapel), kaputte Seiten führen
  nie zu Panic, NaN oder unbegrenztem Speicher.

## Schritt 1: M4 abnehmen (macht der Nutzer, ca. 15 Minuten)

1. **Sichturteil über die Vergleichsbilder (Entscheidung R14):** `corpus/shots/index.html` im Browser öffnen
   (Nexus links, Chrome rechts, je Korpus-Seite) und beurteilen. Das Urteil ersetzt in `corpus/BASELINE.md`
   die Zeile „Urteil des Nutzers: ausstehend“ im Abschnitt M4.
2. **Fensterprüfung (Entscheidung R12):** Das Fenster mit einer Korpus-Seite starten:
   ```powershell
   cargo run --release -p nexus -- corpus\blog-post\index.html
   ```
   Prüfen: Scrollen mit Mausrad und Tasten flüssig, Größenänderung zeichnet richtig neu, auf einem
   HiDPI-Bildschirm (125 %/150 %) scharf. Die Titelleiste zeigt RAM, Bildzeit und Zeit bis zum ersten Bild.
   Das Ergebnis ersetzt in `BASELINE.md` die Zeile „Die Sichtprüfung des Fensters … steht beim Nutzer aus
   (R12)“.
3. Danach darf der git-ignorierte Arbeitsordner `.superpowers/sdd/2026-12-06-nexus-m4-paint/` gelöscht
   werden (Entscheidung R17). Was daraus später noch gebraucht wird, steht in dieser Datei unter
   „Liegengebliebenes aus M4“.
4. Die BASELINE-Änderung mit explizitem Pfad committen.

## Schritt 2: Deckkraft eines aufgespaltenen Inlines erreicht den Block darin (klein, TDD)

**Befund (in Chrome 158 headless geprüft am 2026-12-07):** Bei
`<span style="opacity:.3">A<p>B</p>C</span>` blendet Chrome alle drei Zeilen ab. Nexus blendet nur A und C
ab, B im Block bleibt voll deckend. Hintergrund (`background` am Span) und `visibility` verhalten sich in
Nexus schon wie in Chrome: Chrome malt den Inline-Hintergrund nicht hinter den Block, und `visibility` erbt.

**Ursache:** `inline_alpha` in `crates/nexus-paint/src/build.rs` wirkt nur auf Fragmente der Inline-Inhalte
(über `item_boxes`). Ein Block im aufgespaltenen Inline gehört zu keinem davon, genau wie bei Lücke R11.

**Ansatz:** `block_inlines` in `crates/nexus-paint/src/text.rs` (aus dem R11-Fix) liefert schon pro Box das
innerste Inline, in dem ein Block sitzt. Dessen Deckkraft ist `inline_alpha[ib]`, das Produkt mit allen
Inlines außen herum.
- Empfohlen: Einen solchen Block wie einen Block mit `opacity` < 1 behandeln, mit Deckkraft
  `opacity(style) × inline_alpha[ib]`. Er wird dann in `deferred` erkannt und in `context` als ganze
  Deckkraft-Gruppe gemalt. Verschachtelte Gruppen über denselben Inhalt dürfen zu einer Gruppe mit dem
  Produkt zusammengefasst werden.
- Folge: Der Block wird wie andere durchscheinende Blöcke am Ende seines Stapelkontexts gemalt. In Chrome ist
  das Inline mit `opacity` selbst ein Stapelkontext, der ebenfalls nach dem Fluss-Inhalt kommt. Abweichen kann
  nur die Reihenfolge gegenüber A und C bei Überlappung; das im Test-Kommentar festhalten.
- `opacity:0` am Inline: der Block malt nichts (wie `context` bei Deckkraft 0).

**Tests zuerst** (`crates/nexus-paint/tests/display.rs` oder `text.rs`, Dump-Zeilen wie `push 0.5` / `pop`):
- `<span style="opacity:.5">a<p>b</p>c</span>`: der Text von b steht zwischen `push 0.5` und `pop`; a und c
  haben die Farbe `#00000080` wie bisher.
- Verschachtelt `.5` in `.5` ergibt 0.25 für den Block; ein Block mit eigener `opacity:.5` im Span `.5`
  ergibt 0.25.
- `opacity:0` am Span: kein Text von b im Dump.
- Ein Block nach dem schließenden Span: keine Gruppe.
- Optional eine neue Region in `corpus/probe/paint.html` (dann zählt `paint.ps1` 30 Regionen).

**Fertig:** Die Arbeitsregeln oben sind erfüllt. In `BASELINE.md` gibt es dazu keinen Eintrag zu entfernen,
die Lücke war noch nicht notiert.

## Schritt 3: `position: relative` an Inline-Boxen als bekannte Lücke notieren (5 Minuten)

**Befund (Chrome 2026-12-07):** `<span style="position:relative;left:200px">A<p>B</p>C</span>`: Chrome
verschiebt alle drei Zeilen um 200 px. Nexus verschiebt keine, auch ohne Block darin nicht.
`relative_offset` in `crates/nexus-layout/src/layout.rs` wirkt nur auf Block-, atomare und Float-Boxen.
`position` gehört laut Spec zu M7. Jetzt nur als bekannte Lücke in `corpus/BASELINE.md` (Abschnitt M4,
„Bekannte Lücken“) eintragen und für M7 vormerken (siehe unten).

## Schritt 4: M5 Netzwerk planen

Spec §7: „Netzwerk: ureq, Weiterleitungen, Kompression, Cookies (einfach), externes CSS, Adressleiste, Links,
Zurück“; danach sichtbar: „echte URLs ladbar“.

**Ablauf wie bei M2–M4:**
1. superpowers:brainstorming mit dem Nutzer: die offenen Fragen unten klären.
2. Entscheidungen in die Spec bzw. in den Plan-Kopf übernehmen.
3. superpowers:writing-plans → `docs/superpowers/plans/<datum>-nexus-m5-net.md`, im Stil des M4-Plans
   (Global Constraints, Review Focus, Tasks mit Tests zuerst, Abnahme).
4. Ausführen mit superpowers:subagent-driven-development.

**Offene Fragen für das Brainstorming:**
- ureq-Version und Features. Build ohne CMake und NASM ist Pflicht, deshalb prüfen, dass der TLS-Stack das
  erfüllt (z. B. rustls mit `ring` statt `aws-lc-rs`). Den Download der Crates vorher mit dem Nutzer
  abstimmen.
- Welche Kompression: gzip/deflate sicher; brotli kostet Binärgröße, das gegen den Nutzen abwägen.
- Cookies: nur im Speicher pro Sitzung?
- Wo das Laden hinkommt: `nexus-engine` hat heute `open_file` und `CorpusLoader` (Korpus-Seiten mit
  `url.txt`/`resources.txt`). Gesucht ist eine gemeinsame Schnittstelle für Datei, Korpus und URL. Die
  Korpus-Seiten müssen offline weiter laufen (die Probes hängen davon ab).
- Adressleiste und Zurück-Knopf: im Fenster selbst zeichnen (mit `nexus-paint` und der Systemschrift) oder
  minimal per Titelleiste und Tastatur? Spec §9: „minimal, mit Adressleiste, Zurück-Knopf und RAM-Anzeige“.
- Links: Klick → Treffertest Punkt → Box → Element → `href`, URL auflösen, navigieren, Verlauf für Zurück.
  Ein Treffertest existiert noch nicht.
- `nexus-shot` mit URL statt Datei? Netzwerktests ohne Internet: lokaler Test-Server im Test oder nur
  Einheitentests der Bausteine.
- Budgets für Netzwerkseiten (Spec §6 nennt sie für lokale Seiten).

**Aus M4 an M5 übergeben (Entscheidung R16):**
- Das Fenster behandelt `ScaleFactorChanged` mit dem `Resized`-Handler, dadurch ist ein Relayout pro Bild
  möglich. Das gehört in den Umbau der App in M5.
- Die Größe der Deckkraft-Ebenen bei HiDPI ist nicht optimiert.
- `mask-image` wird nicht unterstützt (MDN-Symbole als volle Flächen); später, nicht M5.

## Danach (Spec §7)

M6 Bilder · M7 Floats, `position` absolute/fixed/sticky, `z-index`, `overflow`, Tabellen · M8 Flexbox ·
M9 Grid · M10 JavaScript (Boa).

**Für M7 vormerken:**
- `position: relative` an Inline-Boxen, auch über Blöcke darin hinweg (Schritt 3).
- Floats werden seit M3 wie Inline-Blöcke oben in der Zeile gesetzt (`inline.rs`), auch `float:right`
  landet dadurch links im Fluss.

## Liegengebliebenes aus M4 (klein, bei Gelegenheit)

Aus dem M4-Arbeitsordner übernommen, damit er gelöscht werden kann:
- Rasterung: `fill_shape` (`path.rs`) ist O(Zeilen × Segmente) pro Zeile. Ebenen-Pixmaps (`pool` in
  `raster.rs`) werden pro `render`-Aufruf neu angelegt statt über Bilder hinweg gehalten. Gepunktete
  300×300-Kreise wurden durch das Bündeln langsamer (2,9 → 5,7 ms).
- Ein von Hand gebautes `DisplayList` mit falschem Gruppen-`end` kann alte Pixel aus wiederverwendeten Ebenen
  zeigen (mit der API gebaute Listen sind nicht betroffen).
- Engine: Eine NaN-Gerätebreite löst bei jeder Größenänderung ein Relayout aus, `open_file` dekodiert doppelt.
- `nexus-shot`: `--bench-scroll` bleibt stumm ohne Display-Liste; die `USAGE`-Zeile ist über 120 Spalten lang.
- Skripte: `corpus/shots/shoot.ps1` hat falsch dokumentierte Exit-Codes, kein Chrome-Timeout, ein leeres
  weißes PNG gilt als Erfolg, `@import` in `<style>` wird nicht umgeschrieben. `fetch.ps1 -Only <unbekannt>`
  tut still nichts. `paint.ps1 -SelfTest` ignoriert für den Exit-Code die übrigen Regionen.
- `Fonts::metrics` panikt bei einer fremden `FaceId` (nur im Layout erreichbar). Der Generationszähler der
  Display-Liste sieht direkte Schreibzugriffe auf öffentliche Felder nicht (dokumentiert).
- Testlücken in `nexus-paint`: NBSP mit `justify`, RTL mit `justify`, ein Fragment über zwei Runs mit
  `spacing`, Sichtbarkeit von Markern.
