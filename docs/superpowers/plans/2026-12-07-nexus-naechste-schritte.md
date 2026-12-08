# Nexus: nächste Schritte nach M5 – Übergabe

> **Für einen neuen Chat:** Diese Datei zuerst ganz lesen, dann mit dem ersten offenen Schritt weitermachen.
> Startsatz zum Kopieren: „Lies `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md` und mach mit
> Schritt N weiter.“ Antworte dem Nutzer auf Deutsch.

**Spec:** `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (Meilensteine in §7)
**Letzter Plan:** `docs/superpowers/plans/2026-12-08-nexus-m6a-position.md` (davor `2026-12-07-nexus-m5-net.md`)
**Baseline:** `corpus/BASELINE.md` (Abschnitte M4, M5 und M6a)

## Stand am 2026-12-08

- M0–M4 sind fertig. M5 (Netz, Adressleiste, Links, Zurück/Vor) ist umgesetzt: Commits `92d8f81^..99d3896`
  (erster `92d8f81`) auf `main`, Doku `99d3896..61d04ae`, Fixes der Schlussprüfung `61d04ae..ae2d493` und Doku
  `82c08f8` (danach eine Korrektur der Bereiche); nichts ist gepusht. **Die Abnahme von M5 ist offen** (Schritt 1).
- `cargo test --workspace`: 480 Tests grün, `cargo build --workspace --release` 0 Warnungen,
  `cargo tree -i aws-lc-sys` und `-i aws-lc-rs` finden nichts (kein CMake, kein NASM nötig).
- `corpus/probe/paint.ps1`: 29 von 29. `corpus/probe/compare.ps1`: `within 1px: 52 of 53` (`cb-line`, seit M3).
- Gemessen ohne Netz (`corpus/BASELINE.md`, Abschnitt M5): `nexus.exe` 4 173.5 → 6 452.0 KB. Die Live-Messung
  ist erledigt (Abruf freigegeben am 2026-12-08): Wikipedia live `ram_mb` 32.2 (unter 80 MB), `first_paint_ms`
  Median 267.6 ms mit Netz (5 Läufe), lokal warm im Median 130.6 ms (M4: 176.0); `net_ms` (nur HTML) im Median
  84.8 ms (5 Läufe, `nexus-shot` gibt es seit `ae2d493` aus). Sichtvergleich live gegen lokal im ersten
  Bildschirm ohne Unterschied.
  Die Abnahme durch den Nutzer steht aus.
- M6a (absolute Positionierung) ist umgesetzt: Commits `daf65a2..4e53744` (erster `daf65a2`; Design `dd4a832`,
  Plan `64deb2c`) und die Doku dieses Schritts. `absolute`/`fixed` stehen nach `top`/`right`/`bottom`/`left`
  gegen ihren CB, Screenreader-Texte (≤ 1×1 px mit `overflow`) bleiben unsichtbar. Nachgezogen, weil `news` sonst
  schlechter geworden wäre: `transform` nur mit Verschiebungen (`3e07466`) und ein geschlossenes `<details>`
  zeigt nur sein `summary` (`4e53744`). Nach der Gesamtprüfung (`29bd649`) sind transformierte Elemente CB für
  absolute und fixe Nachkommen. `cargo test --workspace`: 532 Tests grün, `paint.ps1` 29 von 29,
  `compare.ps1` `within 1px: 67 of 68` (15 neue Positionierungs-Proben, nur `cb-line` daneben).
  **Die Abnahme von M6a ist offen** (Schritt 1 d).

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
  29 von 29 (oder mehr, wenn Regionen dazukommen), und bei Layout-Änderungen `compare.ps1` weiter 67 von 68.
- Keine Rekursion über Box-Baum oder Display-Liste in `nexus-paint` (Arbeitsstapel), kaputte Seiten führen
  nie zu Panic, NaN oder unbegrenztem Speicher.

## Schritt 1: M5, M6a und die offene M4-Fensterprüfung abnehmen (macht der Nutzer)

**a) M4-Fensterprüfung (R12):** erledigt, vom Nutzer am 2026-12-08 abgenommen (in `corpus/BASELINE.md`,
Abschnitt M4, eingetragen).

**b) Abnahme für M5.** Die Abrufe von `de.wikipedia.org` und `html.duckduckgo.com` sind freigegeben
(2026-12-08), die Live-Messung ist erledigt und in `corpus/BASELINE.md` (Abschnitt M5) eingetragen. Die Suche
`Borrow Checker` wurde einmal mit `nexus-shot` aufgerufen: Trefferliste, keine Prüfseite. Die Treffer-Links
gehen aber über `//duckduckgo.com/l/?uddg=…` (Weiterleiter auf einem anderen Host); ob „ein Treffer lässt sich
öffnen“ (Punkt 4) klappt, hängt davon ab, ob er per HTTP weiterleitet, und ist ungeprüft. Die Abnahme selbst:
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
   tun dasselbe. Dreimal schnell Zurück (vor dem Eintreffen der Seiten) geht drei Einträge zurück; gehaltenes
   Alt+← oder Enter löst nur einen Schritt bzw. ein Laden aus.
6. Mauszeiger: Hand über Links und aktiven Zurück-/Vor-Knöpfen, Textcursor über dem Feld, sonst Pfeil. Die Knöpfe
   sind grau ohne Eintrag, ein Klick darauf tut nichts. Ein Linkklick bei fokussiertem Feld nimmt dem Feld den
   Fokus; die Leiste zeigt danach das Linkziel, sofern die Sitzung den Link annimmt (der getippte Text ist weg,
   wie in Chrome); bei einem abgelehnten Link (`javascript:`, `mailto:`) verliert das Feld den Fokus trotzdem und
   zeigt wieder die aktuelle Adresse. Ein Klick neben einen Link nimmt nur den Fokus, der getippte Text bleibt
   stehen.
7. Klick auf einen http-Link (braucht Netz): lädt die Zielseite.
8. Mit Netz (Freigabe liegt vor): `example.com` lädt, die Titelleiste zeigt `Netz … ms`, der Ladestreifen ist
   sichtbar, die alte Seite lässt sich währenddessen scrollen. Strg+L und Tippen während eines langsamen Ladens:
   Beim Eintreffen der Seite bleiben Text, Cursor und Fokus; die Leiste wird nur bei unfokussiertem Feld
   aktualisiert.

Danach darf der git-ignorierte Arbeitsordner `.superpowers/sdd/2026-12-07-nexus-m5-net/` gelöscht werden. Was
daraus gebraucht wird, steht in dieser Datei und in `BASELINE.md`.

**d) Abnahme für M6a** (Design `docs/superpowers/specs/2026-12-08-nexus-m6a-position-design.md` §7), im Fenster
(Release-Build):
1. `www.wikipedia.org` eintippen → die zehn Sprachen stehen im Kreis um die leere Globus-Fläche, nicht
   übereinander.
2. `de.wikipedia.org/wiki/Rust_(Programmiersprache)` → sieht mindestens so gut aus wie vorher; keine Sprungmarken
   („Zum Inhalt springen“) oder Screenreader-Texte sichtbar, die vorher versteckt waren.
3. Die Korpus-Seiten Blog, News, MDN im Fenster durchblättern: nichts liegt schlimmer übereinander als vorher
   (automatisch verglichen ist nur der erste Bildschirm, siehe `BASELINE.md`, Abschnitt M6a).
- Das Urteil ersetzt in `BASELINE.md` die Zeile „Abnahme durch den Nutzer: ausstehend“ (Abschnitt M6a). Danach
  darf der Arbeitsordner `.superpowers/sdd/2026-12-08-nexus-m6a-position/` gelöscht werden.

## Schritt 2: M6b (Bilder) planen

Spec §7: Bilder (zweiter Teil von M6, M6a war die absolute Positionierung). Ablauf wie bei M2–M5:
superpowers:brainstorming mit dem Nutzer, Entscheidungen in Spec bzw. Plan-Kopf, superpowers:writing-plans →
`docs/superpowers/plans/<datum>-nexus-m6b-images.md`, ausführen mit superpowers:subagent-driven-development. Zu
klären: Decoder-Crates (Downloads vorher abstimmen), Abruf über den Netz-Lader aus M5, Seitengrößen-Grenzen, SVG
ja/nein.

**Bekannte Lücken aus M5 (im Blick behalten, nicht M6b):** keine Formulare, kein Seiten-Cache, der Link-Treffertest
läuft pro Mausbewegung über alle Boxen, die Leiste behält getippten Text, wenn ein Ladevorgang bei Fokus endet,
`CursorLeft` ohne Behandlung. Die kleinen Reste stehen unten unter „Liegengebliebenes aus M5“.

## Danach (Spec §7)

M6b Bilder · M7 Floats, `position: sticky` und klebendes `fixed`, `overflow`, Tabellen · M8 Flexbox · M9 Grid ·
M10 JavaScript (Boa). `position: absolute/fixed` ist mit M6a vorgezogen, `z-index` gibt es seit M4.

**Für M7 vormerken:**
- `position: relative` an Inline-Boxen, auch über Blöcke darin hinweg (steht als bekannte Lücke
  in `corpus/BASELINE.md`, Abschnitt M4).
- Floats werden seit M3 wie Inline-Blöcke oben in der Zeile gesetzt (`inline.rs`), auch `float:right`
  landet dadurch links im Fluss.
- Lücken aus M6a (`corpus/BASELINE.md`, Abschnitt M6a): `fixed` scrollt mit, Inline-Elemente sind kein CB,
  gestreckte absolute Boxen setzen ihre Kinder nicht neu, kein senkrechtes Zentrieren mit `margin: auto`,
  `clip`/`clip-path` nicht geparst, `overflow` schneidet nicht ab, `transform` nur mit Verschiebungen und ohne
  eigenen Stapelkontext, unbekannte `transform`-Funktionen gelten als gültig, `left:-1e39px` fällt auf 0.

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

## Liegengebliebenes aus M5 (klein, bei Gelegenheit)

Aus dem M5-Arbeitsordner und der Schlussprüfung übernommen, damit er gelöscht werden kann:
- Plan gegen Spec: §6.9 verlangt im Fenstertitel „Netz (HTML), Netz (CSS)“, der Plan nur HTML; der Titel zeigt
  nur `Netz … ms` für das HTML (die CSS-Netzzeit steckt in `css_ms`).
- Navigation: Ein getippter Fragment-Wechsel der gezeigten Seite lädt neu statt zu scrollen (Widerspruch zu §6.5).
- Navigation: `mailto:a@b.de` und `user@host.com` gelten wegen Userinfo als Adresse (sollten Suche sein).
- Navigation: `rust.` (Punkt am Ende) gilt als Adresse; IPv6 und großgeschriebenes Schema sind ungetestet.
- Navigation: Lädt Zurück/Vor einen nie gezeigten Eintrag, wird dessen Fragment ignoriert (`ScrollTo(0)`).
- Navigation: Dasselbe Ziel noch einmal öffnen legt einen doppelten Verlaufseintrag an.
- Navigation: Ein Link ohne gezeigte Seite gibt still nichts zurück; `tests/nav.rs` hat ein leeres `map` in
  `input_is_interpreted`.
- Fehlerseite: zeigt bei Dateien den rohen Pfad, die Leiste die `file:`-URL.
- Fehlerseite: Test `error_page_escapes` prüft Anführungszeichen und Gestaltung nicht; XHTML-Test nur `is_ok`.
- Netz: ureq liest in der Standard-Einstellung die Proxy-Umgebungsvariablen (keine Entscheidung dazu getroffen).
- Netz: Lesefehler im Antwortrumpf erscheinen als Verbindungsfehler; die End-URL hat kein Fragment.
- Netz-Tests: `fetch_many` prüft die Grenze von 6 parallelen Abrufen nicht; `TestServer::url` verdeckt falsche
  Pfade; freigegebene Ports können in Tests wieder vergeben sein; `flate2` steht als Dev-Abhängigkeit außerhalb
  der Workspace-Tabelle.
- DuckDuckGo: Treffer-Links gehen über `duckduckgo.com/l/?uddg=…`; ob das per HTTP weiterleitet, ist ungeprüft.
- Stylesheets: `NetLoader` hält und klont die Rümpfe bis zum Seitenaufbau (`take` hieße Neuabruf bei doppelt
  verlinkten Blättern); doppelte Importe werden zweimal geparst; das HTML wird zweimal dekodiert.
- Stylesheets: Der Reihenfolge-Test `imports_are_prefetched_per_sheet` stützt sich auf Regelzahlen statt Inhalt.
- Engine: Die `file:`-URL wird in `open_file` (lib.rs) und `load_file` (load.rs) doppelt berechnet;
  `open_file` liefert still `None`.
- DOM: `Node` wuchs von 48 auf 56 Byte (Grenze in `node_is_compact` ohne Kommentar gelockert); Textknoten liegen
  immer auf dem Heap.
- Treffertest: `hit_test` rechnet pro Aufruf alles neu (O(Boxen)); Kosten pro Mausbewegung und das Formen der
  Leiste pro Bild auf der 10k-Knoten-Seite sind nicht gegen 16 ms gemessen.
- Treffertest: keine Tests für Malreihenfolge-Sonderfälle (verschachtelt aufgeschoben, `z-index`, atomar über
  Text, Listenmarker, Block in durchscheinendem Inline); `anchor_top` ohne Ersatz, wenn das Ziel keine Box hat.
- Treffertest: Trefferfläche eines ausgesonderten Inline-Fragments (`hit.rs`) unkommentiert; in `tests/hit.rs`
  steht eine schließende Klammer auf der Assert-Zeile.
- Zwischenablage: `EmptyClipboard` vor `GlobalAlloc` leert sie bei Allokationsfehler; Doku „None wenn leer“ vs.
  `Some("")`; NUL im Text verlustbehaftet; nur ein ignorierter Test, `OpenClipboard(null)` einmal von Hand geprüft.
- Adressfeld: wenige Mehrbyte-Tests (Entf/→/Pos1/Ende, Auswahl, umgekehrter Anker, Ersetzen an der Grenze);
  `TextField` ohne `Default`/`Debug`; Strg+Alt+Buchstabe fügt den Buchstaben ein (AltGr-Regel).
- Leiste: kein Test für das Zurückscrollen des Feldtexts; `caret_at` O(n²) (bis 8192 Zeichen); `x_offset` in
  `build_text` ignoriert; leeres Textelement und Auswahlrechteck der Breite 0 werden angelegt; Zeilen über
  120 Spalten in `bar.rs`, Tupel-Parameter, kein `Default`, `.filter().next()`.
- Fenster: Die Display-Liste der Leiste wird jedes Bild neu gebaut; `requested_url` doppelt `Session::target_text`;
  `App::loaded` und die Klick-/Maustasten-Verdrahtung sind ohne Test; Start mit 0×0 lässt `Device::DESKTOP`.
- Fenster: Endet ein Laden zwischen Skalenwechsel und nächstem Bild, wird einmal mit alter Größe gesetzt.
- Fenster: nach Anker-Scrollen (`follow()`) und Skalenwechsel kein `update_cursor`; `CursorLeft` ohne Behandlung.
- Stylesheets: Inline-`<style>`-Blätter zählen zum Budget von 256; eine Seite mit ≥ 256 `<style>` vor ihren
  `<link>`s verliert die späteren verlinkten Blätter (nur pathologische Seiten).
- Stylesheets: Kein Test belegt, dass der Zähler `loads` im Budget nötig ist (dieselbe fehlende URL vielfach
  verlinkt/importiert).
- Prüfpunkt c.6: „die Leiste zeigt danach das Linkziel“ gilt nur für angenommene Links; bei einem abgelehnten Link
  (z. B. `javascript:`, `mailto:`) verliert das Feld trotzdem den Fokus und zeigt wieder die aktuelle Adresse.
- Laden: Veraltete Lade-Threads werden nie abgebrochen, ihr Ergebnis wird erst beim Eintreffen verworfen; schnelle
  Zurück/Vor-Klicks starten daher mehrere überlappende Ladevorgänge.
