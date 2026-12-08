# Nexus: nächste Schritte nach M5 – Übergabe

> **Für einen neuen Chat:** Diese Datei zuerst ganz lesen, dann mit dem ersten offenen Schritt weitermachen.
> Startsatz zum Kopieren: „Lies `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md` und mach mit
> Schritt N weiter.“ Antworte dem Nutzer auf Deutsch.

**Spec:** `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (Meilensteine in §7)
**Letzter Plan:** `docs/superpowers/plans/2026-12-07-nexus-m5-net.md`
**Baseline:** `corpus/BASELINE.md` (Abschnitte M4 und M5)

## Stand am 2026-12-08

- M0–M4 sind fertig. M5 (Netz, Adressleiste, Links, Zurück/Vor) ist umgesetzt: Commits `92d8f81^..99d3896`
  (erster `92d8f81`) auf `main`, nichts ist gepusht. **Die Abnahme von M5 ist offen** (Schritt 1).
- `cargo test --workspace`: 472 Tests grün, `cargo build --workspace --release` 0 Warnungen,
  `cargo tree -i aws-lc-sys` und `-i aws-lc-rs` finden nichts (kein CMake, kein NASM nötig).
- `corpus/probe/paint.ps1`: 29 von 29. `corpus/probe/compare.ps1`: `within 1px: 52 of 53` (`cb-line`, seit M3).
- Gemessen ohne Netz (`corpus/BASELINE.md`, Abschnitt M5): `nexus.exe` 4 173.5 → 6 452.0 KB. Die Live-Messung
  ist erledigt (Abruf freigegeben am 2026-12-08): Wikipedia live `ram_mb` 32.2 (unter 80 MB), `first_paint_ms`
  Median 267.6 ms mit Netz (5 Läufe), lokal warm im Median 130.6 ms (M4: 176.0); `net_ms` zeigt nur der
  Fenstertitel. Sichtvergleich live gegen lokal im ersten Bildschirm ohne Unterschied.
  Die Abnahme durch den Nutzer steht aus.

**Erledigt seit der letzten Übergabe:** Deckkraft eines aufgespaltenen Inlines erreicht den Block darin
(`d8f2b57`); Sichturteil R14 vom Nutzer gegeben und in `BASELINE.md` eingetragen (`11d753a`); `position: relative`
an Inline-Boxen als bekannte Lücke notiert (`1bad24c`); M5 geplant und umgesetzt.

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

## Schritt 1: M5 und die offene M4-Fensterprüfung abnehmen (macht der Nutzer)

**a) M4-Fensterprüfung (R12), falls noch offen.** Fenster mit einer Korpus-Seite starten:
```powershell
cargo run --release -p nexus -- corpus\blog-post\index.html
```
Prüfen: Scrollen mit Mausrad und Tasten flüssig, Größenänderung zeichnet richtig neu, auf einem
HiDPI-Bildschirm (125 %/150 %) scharf. Das Ergebnis ersetzt in `corpus/BASELINE.md` (Abschnitt M4, „Bekannte
Lücken“) die Zeile „Die Sichtprüfung des Fensters … steht beim Nutzer aus (R12)“.

**b) Abnahme für M5.** Die Abrufe von `de.wikipedia.org` und `html.duckduckgo.com` sind freigegeben
(2026-12-08), die Live-Messung ist erledigt und in `corpus/BASELINE.md` (Abschnitt M5) eingetragen. Offen ist,
ob DuckDuckGo eine Prüfseite zeigt (die Suche wurde noch nicht aufgerufen). Die Abnahme selbst:
- Abnahme für M5, im Fenster (Release-Build), nach Design §7:
  1. `de.wikipedia.org/wiki/Rust_(Programmiersprache)` eintippen → lädt, sieht aus wie die Korpus-Kopie.
  2. Drei Links nacheinander, dann dreimal Zurück und dreimal Vor; Scrollpositionen stimmen.
  3. Inhaltsverzeichnis-Eintrag und Fußnote → die Seite scrollt dorthin.
  4. `Borrow Checker` → DuckDuckGo-Treffer, ein Treffer lässt sich öffnen.
  5. Nicht existierende Domain → Nexus-Fehlerseite; nicht existierender Artikel → 404-Seite von Wikipedia.
  6. Während des Ladens lässt sich die alte Seite scrollen.
  7. RAM nach dem Laden des Artikels unter 80 MB (Obergrenze 120 MB).
- Das Urteil ersetzt in `BASELINE.md` die Zeile „Abnahme durch den Nutzer: ausstehend“ (Abschnitt M5).

**c) Fensterprüfungen aus Task 9 und 10 (ohne Netz, mit Korpus-Seiten oder Dateipfaden):**
1. Strg+L, `D:\ZMC\Nexus-rs\corpus\news\index.html` tippen (`\` mit AltGr+ß), Enter → Seite lädt, die Leiste
   zeigt die Datei-URL, der Fokus verlässt das Feld. Esc nach dem Tippen stellt die URL wieder her und nimmt den
   Fokus.
2. Im Feld: Strg+A/C/X/V (auch mit Zwischenablage einer anderen Anwendung), Umschalt+Pos1/Ende,
   Umschalt+←/→, Rücktaste, Entf. Klick ins Feld setzt den Cursor an die Klickstelle, Klick in die Seite nimmt
   den Fokus.
3. Mit Fokus im Feld scrollen Pfeile, Leertaste und Bild-ab nicht; das Mausrad scrollt.
4. Breite ändern → Seite wird neu gesetzt; nur die Höhe ändern → kein neuer Satz (R16). Fenster auf einen
   Monitor mit anderer Skalierung ziehen (Leiste bleibt 40 CSS-px hoch, die Seite darunter, höchstens ein
   Relayout), minimieren und wiederherstellen.
5. Klick auf einen Inhaltsverzeichnis-Eintrag und eine Fußnote: Seite scrollt ohne Laden, die Leiste zeigt die
   URL mit Fragment. Zurück scrollt an die frühere Stelle, Vor kehrt zurück; Alt+←/→ und die Maus-Seitentasten
   tun dasselbe.
6. Mauszeiger: Hand über Links und aktiven Zurück-/Vor-Knöpfen, Textcursor über dem Feld, sonst Pfeil. Die Knöpfe
   sind grau ohne Eintrag, ein Klick darauf tut nichts. Ein Linkklick bei fokussiertem Feld lässt den getippten
   Text unberührt.
7. Klick auf einen http-Link (braucht Netz): lädt die Zielseite.
8. Mit Netz (Freigabe liegt vor): `example.com` lädt, die Titelleiste zeigt `Netz … ms`, der Ladestreifen ist
   sichtbar, die alte Seite lässt sich währenddessen scrollen. Strg+L und Tippen während eines langsamen Ladens:
   Beim Eintreffen der Seite bleiben Text, Cursor und Fokus; die Leiste wird nur bei unfokussiertem Feld
   aktualisiert.

Danach darf der git-ignorierte Arbeitsordner `.superpowers/sdd/2026-12-07-nexus-m5-net/` gelöscht werden. Was
daraus gebraucht wird, steht in dieser Datei und in `BASELINE.md`.

## Schritt 2: M6 (Bilder) planen

Spec §7: Bilder. Ablauf wie bei M2–M5: superpowers:brainstorming mit dem Nutzer, Entscheidungen in Spec bzw.
Plan-Kopf, superpowers:writing-plans → `docs/superpowers/plans/<datum>-nexus-m6-images.md`, ausführen mit
superpowers:subagent-driven-development. Zu klären: Decoder-Crates (Downloads vorher abstimmen), Abruf über den
Netz-Lader aus M5, Seitengrößen-Grenzen, SVG ja/nein.

**Bekannte Lücken aus M5 (im Blick behalten, nicht M6):** keine Formulare, kein Seiten-Cache, der Link-Treffertest
läuft pro Mausbewegung über alle Boxen, die Leiste behält getippten Text, wenn ein Ladevorgang bei Fokus endet,
`CursorLeft` ohne Behandlung.

## Danach (Spec §7)

M6 Bilder · M7 Floats, `position` absolute/fixed/sticky, `z-index`, `overflow`, Tabellen · M8 Flexbox ·
M9 Grid · M10 JavaScript (Boa).

**Für M7 vormerken:**
- `position: relative` an Inline-Boxen, auch über Blöcke darin hinweg (steht als bekannte Lücke
  in `corpus/BASELINE.md`, Abschnitt M4).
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
