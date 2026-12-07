# Nexus M5 – Netzwerk, Adressleiste, Links · Design

Stand: 2026-12-07 · Status: vom Nutzer freigegeben (2026-12-07)
Grundlage: `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (im Folgenden „Spec“), §5.2 und §7 (M5).
Übergabe nach M4: `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`, Schritt 4.

## 1. Absicht und Warum

Bis M4 öffnet Nexus nur lokale Dateien und gespeicherte Korpus-Seiten. Mit M5 wird daraus ein Browser, den man
benutzen kann: eine Adresse eintippen, die echte Seite aus dem Netz laden, Links anklicken, zurück und vor gehen.
Das Projektziel aus der Spec lautet „viele Websites laden“. M5 ist der Schritt, ab dem überhaupt eine Website
aus dem Netz geladen wird.

**Die erste Seite, die der Nutzer nach M5 aufrufen will, ist Wikipedia.** Wikipedia ist deshalb das Abnahmeziel:
Ein Artikel lädt live, man springt über Links von Artikel zu Artikel und über das Inhaltsverzeichnis innerhalb
der Seite. Wie Wikipedia danach aussieht, bestimmt M5 nicht. Es sieht aus wie die Korpus-Kopie heute (ohne
Spalten, Infobox, Tabellen und Bilder, die kommen mit M6 und M7). M5 macht Wikipedia erreichbar und bedienbar.

## 2. Ziele, Nicht-Ziele, Anti-Ziele

**Ziele**
- HTTP und HTTPS laden, mit Weiterleitungen, gzip und brotli, Cookies im Speicher.
- Externes CSS aus dem Netz, parallel geladen.
- Eine selbst gezeichnete Leiste oben im Fenster: Zurück, Vor, Adressfeld.
- Links anklicken; Anker-Links (`#…`) scrollen innerhalb der Seite.
- Eingaben, die keine Adresse sind, gehen als Suche an DuckDuckGo (Version ohne JavaScript).
- Das Fenster bleibt beim Laden bedienbar.
- Die live geladene Wikipedia-Seite sieht aus wie ihre Korpus-Kopie.

**Nicht-Ziele (in M5)**
- Bilder (M6), Web-Fonts, Formulare, JavaScript, Tabs, Downloads.
- Cookies auf der Festplatte speichern. Ohne Formulare und JS gibt es noch keine Logins, die das bräuchten.
- Ein Seiten-Cache für Zurück/Vor. Zurück lädt neu, nur die Scrollposition wird wiederhergestellt (RAM-Ziel).
- Eingabemethoden (IME) im Adressfeld. Umlaute über die normale Tastatur gehen.
- Schrittweises Anzeigen während des Ladens (Ansatz C, verworfen).
- Optimierung der Deckkraft-Ebenen bei HiDPI (aus M4 offen, bleibt offen).

**Anti-Ziele.** Ein Fehlschlag, selbst wenn es technisch läuft:
- tokio, reqwest oder eine andere Async-Laufzeit (Spec §5.3).
- Ein Build, der CMake oder NASM braucht, z. B. über `aws-lc-rs` (Spec §3).
- Ein Fenster, das während des Ladens einfriert.
- Tests, die Internet brauchen. Korpus und Probes laufen weiter offline.
- Unbegrenzter Speicher durch Netzantworten (riesige Antworten, endlose Weiterleitungen).

## 3. Rahmenbedingungen

- Alle Arbeitsregeln aus der Übergabe gelten: Commits auf `main` mit expliziten Pfaden, Zeilenenden je Datei
  beibehalten, kein rustfmt, höchstens ~120 Spalten, TDD, kein Panic bei kaputten Seiten.
- **Neue Crates nur nach Rückfrage beim Nutzer.** Vor dem ersten cargo-Befehl, der sie holt, werden die Crates
  genannt (siehe §8).
- Nur stabile Crate-Versionen. Rust 1.95 stable; ureq 3.6 verlangt mindestens 1.85.
- Fertig heißt für jeden Schritt: `cargo test --workspace` grün, `cargo build --workspace` ohne Warnungen,
  `corpus/probe/paint.ps1` weiter 29 von 29, `corpus/probe/compare.ps1` weiter 52 von 53.

## 4. Ansätze

| Ansatz | Bewertung |
|---|---|
| **A) Lade-Thread mit Vorab-Holen** | **Gewählt vom Nutzer.** Ein Thread pro Navigation lädt HTML und CSS und erzeugt die gestylte Seite; der UI-Thread macht Layout und Zeichnen wie heute. `ResourceLoader` bekommt einen Schritt „diese URLs vorab holen“, damit Stylesheets parallel kommen. Die Engine ändert sich kaum; Korpus, `nexus-shot` und Tests bleiben. |
| B) Engine in Phasen | Verworfen. Sauberere Trennung (die Engine sieht nie einen Loader), aber Umbau der Lade-Schnittstelle, von `nexus-shot` und den Engine-Tests; `@import`-Runden machen die Schleife verwickelt. Für M5 mehr Umbau als Nutzen. |
| C) Schrittweise anzeigen | Verworfen. Erst ungestylt, dann gestylt, mehrere Layouts, mehr Zustand. Lohnt bei drei Stylesheets wie auf Wikipedia nicht. |

## 5. Entscheidungen des Nutzers

- Die Adressleiste wird **selbst gezeichnet** (mit `nexus-paint` und der Systemschrift), kein natives
  Windows-Eingabefeld und keine Titelleisten-Lösung.
- **Wikipedia** ist das Abnahmeziel.
- Eingaben, die keine Adresse sind, gehen an **DuckDuckGo**.
- Laden über **Ansatz A** (Lade-Thread mit Vorab-Holen).

Alles in §6 ohne diesen Vermerk ist eine Entscheidung des Designers und kann korrigiert werden.

## 6. Design

### 6.1 `nexus-net` (neues Crate)

**TLS ohne CMake und NASM.** Laut dem `Cargo.toml` von ureq 3.6.0 auf docs.rs nimmt das Standard-Feature `rustls`
den Unterbau `aws-lc-rs`, der unter Windows CMake bzw. NASM braucht. In ureq 3.5.2 nahm dasselbe Feature noch
`ring`. Der Builder prüft das `Cargo.toml` der gewählten Version: Nutzt dort `rustls` den Unterbau `ring`, reichen
`default-features = false` und die Features `rustls`, `gzip`, `brotli`, `cookies`, und die direkte
rustls-Abhängigkeit unten entfällt. Sonst:
- ureq mit `default-features = false` und den Features `rustls-no-provider`, `rustls-webpki-roots`, `gzip`,
  `brotli`, `cookies`.
- rustls 0.23 direkt als Abhängigkeit mit `default-features = false` und dem Feature `ring` (plus was rustls für
  `std`/`tls12` braucht). Der ring-Provider wird ureq über dessen TLS-Konfiguration mitgegeben (der Builder prüft
  den genauen Methodennamen in den ureq-3.6-Quellen, nicht aus dem Gedächtnis).
- Zertifikate aus `webpki-roots` (Mozilla-Wurzeln, mitgeliefert). Nicht der Windows-Speicher.
- Prüfung: `cargo tree -i aws-lc-sys` findet nichts. ring braucht nur den C-Compiler, der mit der
  MSVC-Toolchain ohnehin da ist.
- flate2 mit seinem Standard-Backend (miniz_oxide, reines Rust).

**Ein Agent pro Prozess**, geteilt zwischen allen Lade-Threads:
- Cookies im Speicher (ureq-Cookie-Store), gelten für die ganze Sitzung, gehen beim Beenden verloren.
- User-Agent `Mozilla/5.0 (Windows NT 10.0; Win64; x64) Nexus/0.1`. Wikimedia blockt Anfragen ohne erkennbaren
  Absender; persönliche Daten kommen nicht hinein.
- `Accept-Encoding: gzip, br`; `Accept-Language: de,en;q=0.8`.
- Höchstens 10 Weiterleitungen. Zeitlimits: Verbindung 10 s, ganze Antwort 30 s.
- Obergrenzen für die Antwortgröße: HTML 16 MiB, ein Stylesheet 4 MiB (nach dem Entpacken gezählt). Darüber wird
  abgeschnitten bzw. das Stylesheet verworfen, nie unbegrenzt gelesen.

**Schnittstelle** (Namen sind Vorschläge):
- `fetch(&Url) -> Result<Response, NetError>`; `Response` hat die endgültige URL nach Weiterleitungen, den
  Status, `Content-Type` und den Rumpf.
- `fetch_many(&[Url])`: holt bis zu 6 URLs gleichzeitig über `std::thread::scope`, Ergebnis in Eingabereihenfolge.
- Nur `http` und `https`. Andere Schemata sind ein `NetError`.
- 4xx/5xx mit HTML-Rumpf sind **kein** Fehler: Die Seite des Servers wird angezeigt (z. B. die 404-Seite von
  Wikipedia), wie in jedem Browser.

### 6.2 Engine

**Vorab-Holen.** `ResourceLoader` bekommt eine Methode `prefetch(&self, urls: &[Url])` mit leerer
Standard-Umsetzung (`NoLoader`, `MapLoader`, `CorpusLoader` bleiben unverändert). `collect_stylesheets` sammelt
zuerst alle `<link rel=stylesheet>`-URLs, die laut `media` zählen, ruft `prefetch` mit allen auf und arbeitet
dann wie heute die Elemente in Dokumentreihenfolge ab. `add_sheet` ruft vor dem Folgen der `@import`s eines
Stylesheets `prefetch` mit dessen Import-URLs auf. Die Kaskadenreihenfolge ändert sich dadurch nicht.

**Netz-Loader.** Ein `NetLoader` (in `nexus-net` oder `nexus-engine`, Builder entscheidet) setzt `prefetch` mit
`fetch_many` um und legt die Rümpfe in einem Zwischenspeicher für diese eine Seite ab; `load` liest daraus und
holt nur, was noch fehlt. Der Speicher lebt nur bis die Seite geladen ist.

**Gemeinsamer Einstieg für Datei, Korpus und URL.** Die Engine bekommt eine Funktion, die ein Ziel lädt:
- `Target::File(PathBuf)`: wie heute `open_file` (Korpus-Erkennung über `url.txt`/`resources.txt` bleibt).
- `Target::Url(Url)`: HTML über `nexus-net`, `Content-Type` aus der Antwort an den Parser (Zeichensatz), Basis-URL
  ist die endgültige URL nach Weiterleitungen, Stylesheets über den `NetLoader`. Eine `file:`-URL wird zu
  `Target::File`.
- Ergebnis: die gestylte `Page` (noch ohne Layout) plus die endgültige URL, oder ein Ladefehler.

**Welche URL eine Seite hat** (Entscheidung des Designers, aus dem Builder-Check). Jede geladene Seite hat zwei:
- die **Lade-URL**: woher sie kam. Bei `Target::Url` die endgültige URL nach Weiterleitungen, bei
  `Target::File` die `file:`-URL der Datei. Sie steht in der Leiste und im Verlauf; Zurück/Vor lädt über sie,
  eine Korpus-Seite also wieder aus der Datei, nicht live.
- die **Dokument-URL**: wogegen Links aufgelöst werden. Bei `Target::Url` dieselbe wie die Lade-URL, bei einer
  Korpus-Seite die aus `url.txt`, bei einer einfachen Datei ihre `file:`-URL. `<base href>` wirkt nur auf das
  Auflösen, nicht auf den Vergleich unten.
Ob ein Link nur das Fragment ändert (§6.5), wird gegen die Dokument-URL geprüft. So scrollen Inhaltsverzeichnis
und Fußnoten auch in der Offline-Kopie von Wikipedia, statt die Seite live zu laden; alle anderen Links einer
Korpus-Seite führen ins Netz. Als „aus dem Netz“ für die `file:`-Sperre (§6.6) gilt eine Seite, deren Lade-URL
`http` oder `https` ist.
Fenster und `nexus-shot` benutzen beide diesen Einstieg. `nexus-engine` hängt dafür von `nexus-net` ab (Spec §5.2:
die Engine verbindet alles).

**Antworten, die kein HTML sind** (Bilder, PDF, …; erkannt am `Content-Type`, ohne Typ wie bei Dateien über
`looks_binary`): Ladefehler „kann nicht angezeigt werden“. Kein Download.

**`Page` muss `Send` sein**, weil sie im Lade-Thread entsteht und an den UI-Thread geht. Der Builder prüft das
früh mit einem Kompiliertest; ist ein Teil nicht `Send`, wird das behoben, nicht umgangen.

### 6.3 Threads im Fenster

- Der UI-Thread besitzt Fenster, `Fonts`, `GlyphCache` und die angezeigte Seite. Layout und Display-Liste laufen
  dort wie heute (die Schriften werden nicht geteilt).
- Jede Navigation startet einen `std::thread`, der das Ziel lädt (Netz, Parsen, CSS, Styling) und das Ergebnis
  über einen `EventLoopProxy` als Benutzer-Ereignis an den UI-Thread schickt.
- Jede Navigation bekommt eine laufende Nummer. Ein Ergebnis mit veralteter Nummer wird verworfen. Ein alter
  Lade-Thread wird nicht abgebrochen (ureq ist synchron); die Zeitlimits begrenzen, wie lange er weiterläuft.
- Während des Ladens bleibt die alte Seite sichtbar und scrollbar. Die Leiste zeigt, dass geladen wird
  (Gestaltung: Builder).
- Aus M4 übergeben (Entscheidung R16): `ScaleFactorChanged` läuft heute über den `Resized`-Handler, wodurch ein
  Relayout pro Bild möglich ist. Das wird beim Umbau der App behoben: Relayout nur, wenn sich die Breite in
  CSS-Pixeln wirklich ändert.

### 6.4 Die Leiste

```
┌───────────────────────────────────────────────────────────────┐
│ [←] [→]  │ https://de.wikipedia.org/wiki/Rust_(Programmier… │ │
├───────────────────────────────────────────────────────────────┤
│   Seite                                                       │
└───────────────────────────────────────────────────────────────┘
  Titelleiste: Seitentitel · RAM · Bildzeit · erstes Bild
```

- Feste Höhe (Vorschlag 40 CSS-Pixel), skaliert mit HiDPI, scrollt nicht mit. Die Seite bekommt als Viewport die
  Fensterhöhe minus Leiste; Layout, `Scroll` und Treffertest rechnen in Seitenkoordinaten.
- Gezeichnet mit `nexus-paint`-Bausteinen (Rechtecke, Rahmen, Text) und der Systemschrift (sans-serif). Ob die
  Leiste in einen eigenen kleinen `Frame` oder in denselben gerendert wird, entscheidet der Builder; Scrollen der
  Seite darf das Zeichnen der Leiste nicht teuer machen.
- **Zurück/Vor:** Knöpfe, ausgegraut ohne Verlauf in diese Richtung. Außerdem Alt+←/→ und die Maustasten
  „Zurück“/„Vor“.
- **Adressfeld ohne Fokus** zeigt die Lade-URL der angezeigten Seite (§6.2; nach Weiterleitungen, bei einer
  Datei ihre `file:`-URL), zu lang abgeschnitten.
- **Fokus** per Klick ins Feld oder Strg+L (markiert alles). Esc stellt die URL wieder her und gibt den Fokus ab,
  Enter navigiert. Solange das Feld den Fokus hat, scrollen Tasten die Seite nicht.
- **Bearbeiten:** Zeichen tippen (winit liefert den Text, Umlaute inklusive), Rücktaste, Entf, ←/→, Pos1/Ende,
  Umschalt+Pfeile/Pos1/Ende markieren, Strg+A, Strg+C/X/V über die Windows-Zwischenablage (`windows-sys`, in
  `nexus-sys`), Klick setzt den Cursor. Ziehen zum Markieren ist nicht nötig. Ist der Text breiter als das Feld,
  scrollt er so, dass der Cursor sichtbar bleibt. Der Cursor blinkt nicht (kein Timer nötig).
- **Was eingegeben wurde, wird so gedeutet** (reine Funktion, mit Tests):
  1. Mit Schema (`http:`, `https:`, `file:`) → diese URL.
  2. Windows-Pfad (`D:\…`, `\\server\…`) → Datei.
  3. Kein Leerzeichen und ein Punkt, `localhost` oder ein Port (`host:8080`) → `https://` davor.
  4. Sonst → `https://html.duckduckgo.com/html/?q=<Eingabe, URL-kodiert>`.
  Leere Eingabe tut nichts. Zeigt DuckDuckGo einer unbekannten Engine eine Prüfseite statt Treffern, wird nur die
  Such-URL angepasst, nicht der Ablauf.

### 6.5 Verlauf und Anker

- Verlauf: eine Liste von Einträgen (Lade-URL nach §6.2, Scrollposition) und ein Index. Eine neue Navigation
  verwirft die Einträge hinter dem Index (die „Vor“-Einträge). Beim Verlassen einer Seite wird ihre Scrollposition
  im Eintrag gemerkt; Zurück/Vor
  lädt neu und stellt sie nach dem Layout wieder her.
- Der Verlauf ist auf 100 Einträge begrenzt (die ältesten fallen weg).
- **Anker:** Unterscheidet sich das Ziel von der Dokument-URL der angezeigten Seite (§6.2) nur im Fragment (`#…`),
  wird nicht geladen:
  Nexus scrollt zum Element mit dieser `id` (sonst zum ersten `<a name>` mit dem Namen; Fragment
  prozent-dekodiert), legt einen Verlaufseintrag an und aktualisiert die Leiste. Leeres Fragment oder `#top` ohne
  passendes Element → nach oben. Nicht gefunden → Scrollposition bleibt.
- Eine geladene Seite mit Fragment scrollt nach dem ersten Layout zum Ziel.
- Die Position eines Elements: oberer Rand seiner Box; bei einem Inline-Element der obere Rand seines ersten
  Fragments; ohne eigene Box (z. B. `display:none`) gilt es als nicht gefunden.

### 6.6 Links

- **Treffertest:** Punkt in Seitenkoordinaten → das Element, das dort gemalt ist. Berücksichtigt werden
  Block-Boxen, atomare Inlines und Inline-Fragmente (Text und Inline-Boxen, über die Quelle der innersten
  Inline-Box). Bei Überlappung gewinnt, was zuletzt gemalt wird (positionierte und durchscheinende Boxen nach dem
  Fluss, wie in `nexus-paint`). Ohne Rekursion über den Box-Baum. Wo er liegt (`nexus-layout` oder
  `nexus-paint`), entscheidet der Builder.
- Vom getroffenen Element aufwärts im DOM das erste `<a>` oder `<area>` mit `href` suchen. `href` gegen die
  Dokument-Basis auflösen (`<base href>` gilt, wie beim CSS).
- **Linksklick** navigiert im selben Fenster, auch bei `target=_blank` (keine Tabs). Ignoriert werden
  `javascript:`, `mailto:`, `tel:` und andere Schemata außer `http`, `https` und `file`. Eine Webseite darf nicht
  auf `file:` verlinken: solche Links werden ignoriert, wenn die angezeigte Seite selbst aus dem Netz kommt.
- **Mauszeiger** wird über einem Link zur Hand. Eine Anzeige des Link-Ziels (wie unten links in Chrome) ist
  optional.

### 6.7 Fehlerseite

Ladefehler (DNS, Verbindung, TLS, Zeitlimit, zu viele Weiterleitungen, Typ nicht anzeigbar, Datei fehlt) erzeugen
eine kleine eigene HTML-Seite, die Nexus selbst rendert: Überschrift, Meldung in einfachen Worten, die URL. Die
Leiste zeigt die versuchte URL, und der Versuch steht im Verlauf (Zurück funktioniert).

### 6.8 `nexus-shot`

Nimmt statt einer Datei auch eine `http(s)`-URL und lädt sie über denselben Einstieg wie das Fenster. Damit lässt
sich die live geladene Wikipedia-Seite neben die Korpus-Kopie stellen. Die Korpus-Skripte bleiben bei Dateien.

### 6.9 Budgets

- RAM nach dem Laden einer live geladenen Wikipedia-Seite: wie Spec §6, Ziel unter 80 MB, Obergrenze 120 MB.
- Ladezeit: keine harte Grenze (hängt am Netz). Gemessen und in der Titelleiste angezeigt: Netz (HTML), Netz
  (CSS), Rest wie heute.
- Neu zeichnen beim Scrollen: weiter unter 16 ms pro Bild, Leiste eingeschlossen.

### 6.10 Tests (alle offline)

- `nexus-net`: ein kleiner HTTP-Server im Test (`std::net::TcpListener` in einem Thread, nur HTTP, kein TLS):
  Weiterleitungen samt Grenze, gzip und brotli (feste, vorab erzeugte Bytes als Testdaten, kein Encoder-Crate),
  Cookies über zwei Anfragen, Größengrenze, Zeitlimit, 404 mit Rumpf, `fetch_many` in Eingabereihenfolge.
- Engine: `prefetch` bekommt alle passenden Link-URLs vor dem ersten `load` (zählender Test-Loader);
  Kaskadenreihenfolge unverändert; Import-Runden.
- Treffertest: Text in einem Link, Block in einem Link, Überlappung durch positionierte Box, Punkt außerhalb.
- Reine Logik mit Einheitentests: Deutung der Eingabe, Bearbeiten im Adressfeld, Verlauf, Anker-Ziel.
- TLS und echte Server werden nur in der Abnahme geprüft.

## 7. Abnahme

Durch den Nutzer, im Fenster (Release-Build):
1. `de.wikipedia.org/wiki/Rust_(Programmiersprache)` eintippen → die Seite lädt und sieht aus wie die
   Korpus-Kopie (`nexus-shot` von URL und Korpus-Datei nebeneinander, nach Augenmaß; der Artikel kann sich seit
   dem Speichern geändert haben).
2. Drei Links nacheinander anklicken, dann dreimal Zurück und dreimal Vor; die Scrollpositionen stimmen.
3. Einen Eintrag im Inhaltsverzeichnis und eine Fußnote anklicken → die Seite scrollt dorthin.
4. `Borrow Checker` eintippen → DuckDuckGo-Treffer erscheinen, ein Treffer lässt sich öffnen.
5. Eine nicht existierende Domain → Nexus-Fehlerseite. Ein nicht existierender Artikel → die 404-Seite von
   Wikipedia.
6. Während eine Seite lädt, lässt sich die alte scrollen.
7. RAM nach dem Laden des Artikels laut Titelleiste unter 80 MB (Obergrenze 120 MB).

Automatisch: die Fertig-Bedingungen aus §3, und `cargo tree -i aws-lc-sys` findet nichts.

## 8. Neue Crates (Download nur nach Freigabe)

ureq 3.6 (Features siehe §6.1), rustls 0.23 mit ring, ring, webpki-roots, flate2, brotli-decompressor,
cookie_store, dazu ihre Abhängigkeiten. Die genaue Liste aus `Cargo.lock` wird dem Nutzer vor dem ersten
`cargo build` mit `nexus-net` genannt.

## 9. Dem Builder überlassen

- Genaue Crate-Versionen (stabil) und Feature-Flags innerhalb von §6.1.
- Aussehen der Leiste im Detail: Maße, Farben, Schriftgröße, Ladeanzeige; ebenso die Fehlerseite.
- Zahl der parallelen Abrufe (bis 6), die genauen Grenzwerte, solange sie Speicher und Zeit begrenzen.
- Wo Treffertest, `NetLoader` und Eingabe-Logik liegen; Namen der Typen und Funktionen.
- Ob die Leiste einen eigenen `Frame` bekommt.
