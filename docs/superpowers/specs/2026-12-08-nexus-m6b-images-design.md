# Nexus M6b – Bilder · Design

Stand: 2026-12-08 · Status: Entwurf, vom Assistenten als Builder gelesen, wartet auf Freigabe
Grundlage: `docs/superpowers/specs/2026-12-04-nexus-engine-design.md` („Spec“), §5.3 (Bilder in Anzeigegröße,
Bild-Cache mit Byte-Budget und LRU), §5.1 (`nexus-paint` mit `image`, nur png/jpeg/gif/webp), §7 (M6: Bilder,
`srcset`, `loading=lazy`, Cache mit Budget).
Vorher: M6a (absolute Positionierung), `docs/superpowers/specs/2026-12-08-nexus-m6a-position-design.md`.
Übergabe: `docs/superpowers/plans/2026-12-07-nexus-naechste-schritte.md`, Schritt 2.

## 1. Absicht und Warum

Nexus zeigt seit M5 echte Seiten, aber ohne ein einziges Bild: `<img>` hält nur eine leere Fläche frei (aus `width`/
`height`, sonst 0 × 0), CSS-Hintergrundbilder fehlen ganz. Auf den Korpus-Seiten fehlen damit Aufmacher-Fotos
(News, 61 `<img>`), Infobox- und Vorschaubilder (Wikipedia), Symbole aus Hintergrundbildern (Wikipedia 38 Stellen)
und der Globus des Portals `www.wikipedia.org`. Die Spec will Seiten, die „erkennbar richtig“ aussehen, bei kleinem
Speicher (RAM-Anzeige ab M0) und kurzer Zeit bis zum ersten Bild (unter 300 ms lokal).

**Erfolg:** Wikipedia-Artikel, Portal und News zeigen ihre Rasterbilder an der richtigen Stelle in der richtigen
Größe; die Seite erscheint so schnell wie vorher, die Bilder kommen nach; Scrollen bleibt flüssig; der Speicher für
Bilder bleibt in einem festen Budget, egal wie viele Bilder eine Seite hat.

## 2. Ziele, Nicht-Ziele, Anti-Ziele

**Ziele (Umfang B, Entscheidung des Nutzers)**
- `<img>` mit Rasterbildern: png, jpeg, gif (nur erstes Bild), webp (verlustbehaftet und verlustfrei, nur erstes
  Bild). Format nach den ersten Bytes, nicht nach `Content-Type` oder Dateiendung.
- `srcset` (mit `x`- und `w`-Angaben), `sizes`, `<picture>` mit `<source srcset type media>`.
- `loading="lazy"`.
- CSS: `background-image: url(…)` (auch mehrere Ebenen), `background-position`, `background-size`,
  `background-repeat`, Kurzform `background` mit diesen Teilen.
- Dekodieren in Anzeigegröße (Gerätepixel), Bild-Cache mit festem Budget und LRU-Verdrängung.
- Kaputte Bilder zeigen ihren `alt`-Text.
- `nexus-shot` wartet auf die Bilder des ersten Bildschirms; der Korpus bekommt seine Bilder lokal.

**Nicht-Ziele (in M6b)**
- SVG (als Datei über `<img>`, als `data:`-URL oder inline `<svg>`): später (Spec §7). Ein SVG-Bild gilt als nicht
  unterstütztes Format (siehe §6.7).
- AVIF, BMP, ICO, TIFF, JPEG XL; Animationen (GIF/WebP spielen nicht ab).
- Verläufe (`linear-gradient` …) und andere Bildfunktionen in `background-image` (`image-set`, `cross-fade`):
  diese Ebene wird übersprungen.
- `background-attachment: fixed` (wie `scroll`), `background-origin`/`background-clip` (immer Padding-Box als
  Ursprung, Rahmen-Box als Malfläche), `background-blend-mode`.
- `border-image`, `list-style-image`, `content: url(…)`, `cursor: url(…)`, Favicons.
- `mask-image` (MDN-Symbole bleiben volle Flächen, wie seit M4).
- Farbprofile (ICC), `image-orientation`/EXIF-Drehung, `image-rendering`.
- Hintergrundbild von `<html>`/`<body>` auf der ganzen Leinwand: Es wird nur auf der Box selbst gemalt
  (die Hintergrundfarbe wandert seit M4 auf die Leinwand, das Bild nicht). Bekannte Lücke.

**Anti-Ziele**
- Kein Dekodieren und kein Skalieren im Fenster-Thread. Ein Bild darf Scrollen nicht ruckeln lassen (Spec: neu
  zeichnen unter 16 ms).
- Die erste Anzeige wird nicht langsamer: Die Seite wartet nie auf Bilder (Ausnahme: `nexus-shot`, §6.9).
- Kein unbegrenzter Speicher: dekodierte Bilder und gepackte Bytes haben je ein festes Budget; Anzahl und Größe der
  Bilder pro Seite sind begrenzt (§6.8).
- Keine Panik, kein Hängen, kein NaN durch kaputte, bösartige oder riesige Bilddateien („Dekompressionsbomben“).
- Keine neuen Anfragen nach dem Verlassen einer Seite; späte Ergebnisse einer alten Seite werden verworfen.
- `paint.ps1` (29 von 29) und `compare.ps1` (67 von 68) bleiben, wie sie sind.

## 3. Rahmenbedingungen

- Rust 1.95, Edition 2024, kein tokio (Spec §5.3: Arbeits-Threads mit Kanälen), Handstil ohne rustfmt (~120
  Spalten), TDD, Commits direkt auf `main` mit expliziten Pfaden, Zeilenenden je Datei.
- Neue Abhängigkeit: `image` 0.25 ohne Standard-Features, nur `png`, `jpeg`, `gif`, `webp`. png/jpeg-Crates liegen im
  Cargo-Cache; neu geladen werden `gif` 0.14, `image-webp` 0.2 und `quick-error`. In der Cloud lädt cargo sie beim
  ersten Build selbst (dem Nutzer bekannt); auf dem Windows-PC einmal mit Netz bauen.
- Arbeitsort: Die Umsetzung läuft auf dem Linux-Cloud-Rechner ohne Bildschirm. Dort laufen `cargo test` (ohne die
  Windows-gebundenen Tests in `nexus-sys`/`nexus-text`) und `nexus-shot`. Fenster, Abnahme, `paint.ps1`,
  `compare.ps1` und `shoot.ps1` laufen nur auf dem Windows-PC und folgen dort am Ende.
- Kein Netz in Tests: Netztests gegen den lokalen Testserver aus M5; Testbilder werden im Test erzeugt (Encoder von
  `image`/`png`) oder als winzige Byte-Konstanten eingebettet.
- Heute: `natural_size` (`nexus-layout/src/atomic.rs`) nimmt für `<img>` nur `width`/`height`-Attribute;
  `replaced_size` setzt die Größe mit Seitenverhältnis. `Page::load` lädt HTML und CSS (`ResourceLoader` mit
  `load`/`prefetch`; `NetLoader` mit Cache, `CorpusLoader` über `resources.txt`). `nexus-net` kennt `Kind::Document`
  und `Kind::Stylesheet`, höchstens 6 parallele Abrufe. Das Fenster lädt Seiten in einem Thread pro Navigation und
  bekommt Ergebnisse als `UserEvent` (mit Generation gegen veraltete Ergebnisse). `nexus-css` kennt vom Hintergrund
  nur `background-color`; `Stylesheet` kennt seine eigene URL nicht.

## 4. Ansätze

- **1 – Eigener Bilddienst neben der Seite (gewählt vom Nutzer).** Die Seite lädt und erscheint wie heute. Danach
  bestimmt die Engine aus Layout und Stilen die nötigen Bilder samt Anzeigegröße; Hintergrund-Threads holen sie
  (Netz oder Datei), lesen erst nur die Abmessungen, dekodieren dann in Anzeigegröße in einen Cache mit Budget. Das
  Fenster bekommt Bescheid, zeichnet neu und setzt die Seite neu, wenn sich eine Größe geändert hat. Gepackte Bytes
  bleiben in einem zweiten, kleineren Budget, damit eine Größenänderung ohne Netz neu dekodiert. Mehr Teile, aber
  kein Ruckeln.
- **2 – Dekodieren beim Zeichnen.** Nur Bytes im Hintergrund, dekodiert beim ersten Zeichnen im Fenster-Thread.
  Weniger Teile, aber ein großes JPEG kostet 20–50 ms: Ruckeln, verletzt die 16 ms der Spec. Verworfen.
- **3 – Alles vor der ersten Anzeige laden.** Am einfachsten, aber die Seite wartet aufs langsamste Bild; widerspricht
  „Seite zuerst“. Verworfen.

## 5. Entscheidungen des Nutzers

- Umfang B: `<img>` und CSS-Hintergrundbilder, beides Rasterbilder; SVG später (2026-12-08).
- Verhalten wie vorgeschlagen (2026-12-08, „Passt so“): Seite zuerst, Bilder danach, Nachsetzen bei unbekannter
  Größe; `loading=lazy` bis einen Bildschirm unter dem sichtbaren Bereich; höchstens 6 Abrufe gleichzeitig;
  `srcset`/`<picture>` nach Anzeigebreite × Gerätefaktor; gif/webp nur erstes Bild; Cache-Budget 64 MB für
  dekodierte Bilder mit LRU; kaputtes Bild zeigt `alt`-Text, sonst leer; Grenzen 16 MiB pro Datei und 100 Megapixel
  pro Bild; Hintergründe mit `-position`, `-size` (`cover`, `contain`, Längen, Prozent), `-repeat`, Kurzform und
  mehreren Ebenen, ohne Verläufe und `fixed`; `nexus-shot` wartet auf die Bilder des ersten Bildschirms; die Bilder
  der sechs Korpus-Seiten werden heruntergeladen, nach Rückfrage mit Liste und Größe.
- Weg 1 (eigener Bilddienst), 2026-12-08.

## 6. Design

### 6.1 Welche Bilder es gibt

- **`<img>`:** Quelle ist der gewählte Kandidat (§6.2), ohne gültigen Kandidaten kein Bild (Fläche wie heute aus
  Attributen/CSS). Ein `<img>` ohne `src`/`srcset` erzeugt keine Anfrage.
- **Hintergrund:** jede `url(…)`-Ebene von `background-image` einer Box mit Hintergrund. `url()` in Stylesheets
  wird gegen die URL des Stylesheets aufgelöst (bei `<style>` und `style=""` gegen die Dokument-Basis), beim
  Parsen zu einer absoluten URL – dafür bekommt der CSS-Parser die Basis-URL mit (Entscheidung des Assistenten:
  Werte tragen absolute URLs, die Kaskade bleibt URL-frei).
- **Erlaubte Schemata:** `http`, `https`, `data:` (nur `image/png|jpeg|gif|webp`, base64 oder Prozent-kodiert) und
  `file:` nur auf einer `file:`-Seite (Regel wie bei Links seit M5). Alles andere: kein Bild.
- Abrufe bekommen `Kind::Image` mit `Accept: image/webp,image/png,image/jpeg,image/gif,*/*;q=0.5`; nur 2xx-Antworten
  gelten. Gleiche URL (ohne Fragment) auf einer Seite = ein Abruf.

### 6.2 `srcset`, `sizes`, `<picture>`

- **`<picture>`:** Die erste `<source>` (Kind von `<picture>`, vor dem `<img>`), deren `type` fehlt oder eines der
  vier Formate nennt und deren `media` passt (vorhandene Media-Query-Auswertung aus `nexus-css`), liefert `srcset`
  und `sizes`; sonst die des `<img>`.
- **Kandidaten:** `srcset` wird nach HTML §4.8.4.2 zerlegt; `src` ist ein weiterer Kandidat mit `1x`.
  - `x`-Angaben: Dichte direkt.
  - `w`-Angaben: Dichte = Breite ÷ Quellgröße; Quellgröße aus `sizes` (Liste aus `(Media-Bedingung) Länge`, letzte
    ohne Bedingung; Längen in `px`, `em`, `vw`, `calc()` soweit vorhanden), ohne `sizes` oder bei `sizes="auto"`
    `100vw`.
- **Gerätefaktor:** `nexus-css::Device` bekommt ein Feld `scale: f32` (Standard 1; Entscheidung des Assistenten).
  Das Fenster setzt es aus `sane_scale(scale_factor())`, `nexus-shot` aus `--scale`. `srcset`-Wahl, `sizes` und
  `<source media>` lesen es von dort. Die Media-Features `resolution` und `-webkit-device-pixel-ratio`, heute fest 1,
  nehmen ebenfalls `scale` (so wie Chrome; bei Faktor 1 ändert sich nichts, `paint.ps1`/`compare.ps1` laufen mit 1).
- **Wahl:** der Kandidat mit der kleinsten Dichte ≥ Gerätefaktor, sonst der mit der größten Dichte. Die gewählte Dichte bestimmt die natürliche Größe
  (Pixelbreite ÷ Dichte).
- Gewählt wird einmal beim ersten Layout mit Bildern und neu bei Breitenänderung des Fensters (wie `@media`).

### 6.3 Größe und Layout

- Das Layout bekommt eine Bild-Tabelle der Seite: je Bild-URL der Zustand `ausstehend`, `bereit (Pixelbreite,
  Pixelhöhe)` oder `kaputt`. `natural_size` nimmt für `<img>` mit Zustand `bereit` die natürliche Größe des Bildes
  (Pixel ÷ Dichte, §6.2); die Attribute `width`/`height` und CSS gehen wie bisher vor (`replaced_size` unverändert).
  Seitenverhältnis: aus dem Bild, sonst aus `width`/`height`-Attributen (HTML-Abbildung auf `aspect-ratio`), sonst
  keins.
- `ausstehend` ohne Attribute: 0 × 0 wie heute. Wird ein Bild `bereit` oder `kaputt` und ändert das die Größe eines
  `<img>` (also nicht alle Maße fest), wird die Seite neu gesetzt; sonst nur neu gemalt. Mehrere Ankünfte kurz
  hintereinander werden zu einem Neusetzen gebündelt (höchstens eins pro gezeichnetem Fensterbild, also pro Frame).
- Beim Neusetzen bleibt der Scroll-Stand (wie bei Größenänderung seit M4); ein Anker-Sprung bleibt nicht am Anker
  kleben (bekannte Lücke, wie in einfachen Browsern).
- `object-fit` und `object-position` werden mitgenommen (Entscheidung des Assistenten; billig, weil die Rechnung
  dieselbe wie bei `background-size: cover/contain` und `background-position` ist, und Vorschaubilder der
  News-Seite nutzen `object-fit: cover`). Standard `fill` (verzerrt auf die Inhaltsbox, wie Chrome).

### 6.4 Bilddienst, Dekodieren, Cache

- **Ablauf je Bild:** Abruf (Netz-Arbeiter, höchstens 6 gleichzeitig, gemeinsame Grenze mit dem Rest der Seite) →
  Abmessungen aus dem Kopf lesen (ohne Pixel) → `bereit`/`kaputt` an das Fenster → Dekodieren in Zielgröße auf
  Dekodier-Arbeitern (Anzahl dem Builder überlassen, höchstens Kerne − 1) → Ablage im Cache → Fenster zeichnet neu.
- **Zielgröße:** die Größe, in der das Bild gemalt wird, in Gerätepixeln (Inhaltsbox bzw. eine Kachel des
  Hintergrunds × Gerätefaktor), nie größer als das Bild selbst. Wird ein Bild an mehreren Stellen in verschiedenen
  Größen gezeigt, gibt es je Zielgröße einen Eintrag (Grenze: dem Builder überlassen, z. B. die größte Größe für
  alle). Verkleinert wird mit einem Filter, der nicht flimmert (mindestens bilinear über Mittelwerte).
- **Cache dekodiert:** Budget **64 MB** (Entscheidung des Nutzers), Schlüssel (URL, Zielgröße), Verdrängung nach
  zuletzt gemalt. Ein verdrängtes Bild, das wieder ins Bild kommt, wird aus den gepackten Bytes neu dekodiert.
- **Cache gepackt:** Budget **32 MB** (Entscheidung des Assistenten), LRU; fehlt ein Bild dort, wird es neu
  abgerufen. Beide Caches gehören zum Fenster und gelten über Navigationen hinweg (Zurück zeigt Bilder sofort);
  eine neue Seite verdrängt die alten nach LRU.
- **Generation:** Jede Anfrage trägt die Generation der Seite (wie seit M5); Ergebnisse alter Generationen werden
  verworfen, ihre ausstehenden Abrufe nicht mehr gestartet.
- Dekodier-Fehler, Panik im Decoder (abgefangen) oder Überschreiten der Grenzen → `kaputt`.

### 6.5 Malen

- Die Display-Liste bekommt einen Eintrag „Bild“: Ziel-Rechteck (Dokument-Pixel), Bild-Schlüssel, Ausschnitt
  (Clip-Rechteck) und für Hintergründe Kachel-Größe, -Ursprung und Wiederholung. Er steht in der Malreihenfolge an
  der Stelle des Hintergrunds (Hintergrundbilder über der Hintergrundfarbe, unterste Ebene zuletzt gelistete zuerst)
  bzw. des Inhalts (`<img>`).
- Der Rasterer holt das Bild aus dem Cache; fehlt es (noch), malt er nichts. Bild-Einträge zählen nicht zum
  Scrollbereich über ihr Rechteck hinaus (das Rechteck ist die Box, die schon zählt).
- **Hintergrund:** Ursprung ist die Padding-Box, Malfläche die Rahmen-Box (Standardwerte von `background-origin`
  und `-clip`).
  - Natürliche Größe eines Hintergrundbildes: Pixel = CSS-Pixel (Dichte 1, kein `srcset`).
  - `background-size`: `auto` (natürliche Größe; mit nur einer Längenangabe das Seitenverhältnis halten), `cover`,
    `contain`, eine oder zwei Längen/Prozente (Prozent der Padding-Box).
  - `background-position`: Schlüsselwörter (`left`, `center`, `right`, `top`, `bottom`), Längen, Prozente (Prozent
    = Anteil von Box minus Bild, wie CSS), Zwei-Wert-Form; Vier-Wert-Form (`right 10px top 5px`) dem Builder
    überlassen.
  - `background-repeat`: `repeat`, `no-repeat`, `repeat-x`, `repeat-y`; `space` und `round` wie `repeat`;
    Zwei-Wert-Form.
  - Mehrere Ebenen: Listen von `-image`, `-position`, `-size`, `-repeat` werden wie in CSS gepaart (kürzere Listen
    wiederholt).
- `<img>`: das Bild in der Inhaltsbox nach `object-fit`/`object-position`, geclippt auf die Inhaltsbox.
- Rundungen (`border-radius`) clippen Bilder wie Hintergrundfarben seit M4 (Entscheidung des Assistenten). Der
  Rasterer kann heute nur eine Farbe in eine Form füllen (`Scratch::fill_shape`, Abdeckung je Pixel); für Bilder
  braucht er eine **Maske**: die Abdeckung der gerundeten Form je Pixel (dieselbe Flächenrechnung) wird mit dem
  Alpha der Bildpixel multipliziert. Ohne Rundung reicht ein Rechteck-Clip ohne Maske. Kanten des Bildes selbst
  werden auf Gerätepixel gerundet (keine halbtransparenten Bildränder).
- Der Fenster-Rahmen (Teilneuzeichnen beim Scrollen seit M4) muss ein neu angekommenes Bild im sichtbaren Bereich
  zeigen: Ankunft markiert den sichtbaren Bereich als ungültig (Wie: dem Builder überlassen).

### 6.6 Lazy und Reihenfolge

- Sofort angefragt werden alle Bilder ohne `loading="lazy"`, in Dokumentreihenfolge, sichtbare zuerst.
- `loading="lazy"`: nur wenn die Box den Bereich vom oberen Rand des sichtbaren Bereichs bis einen Bildschirm unter
  seinem unteren Rand schneidet; beim Scrollen und nach Neusetzen wird nachgeprüft. Hintergrundbilder werden wie
  Lazy-Bilder behandelt (Chrome lädt sie nur für gerenderte Boxen; Entscheidung des Assistenten), Boxen mit
  `display: none` haben keine.
- Eine `lazy`-Box mit 0 × 0 Größe (ausstehend, ohne Attribute) gilt als an ihrer Stelle liegend und wird angefragt,
  wenn diese Stelle im Bereich liegt.

### 6.7 Kaputte und nicht unterstützte Bilder

- `kaputt` sind: Abruf-Fehler, Nicht-2xx, unbekanntes oder nicht unterstütztes Format (auch SVG), Dekodier-Fehler,
  Grenzen überschritten.
- Ein `<img>` mit Zustand `kaputt` und nicht leerem `alt` zeigt den `alt`-Text in seinem Stil: ohne festgelegte
  Größe als Text in der Zeile (wie ein Inline-Element mit diesem Text), mit festgelegter Größe in der Fläche oben
  links (läuft über, solange `overflow` nicht schneidet, M7). Leerer oder fehlender `alt`: nichts (Fläche wie
  heute). Kein Platzhalter-Symbol.
- Ein kaputtes Hintergrundbild: diese Ebene fehlt.

### 6.8 Grenzen

- Gepackte Datei höchstens **16 MiB** (darüber abgebrochen, `kaputt`), Bild höchstens **100 Megapixel** (aus dem
  Kopf, vor dem Dekodieren geprüft), Seitenlänge höchstens 32 768 px (Entscheidung des Assistenten).
- Höchstens **512 Bild-URLs** pro Seite (Entscheidung des Assistenten; die News-Seite braucht 61 `<img>` plus
  Hintergründe); weitere Bilder bleiben aus, gezählt in der Statistik.
- Zielgröße eines einzelnen dekodierten Bildes höchstens ein Viertel des Cache-Budgets; größere werden kleiner
  dekodiert und beim Malen hochskaliert (Entscheidung des Assistenten, verhindert, dass ein Bild den Cache leert).

### 6.9 `nexus-shot`, Statistik, Korpus

- `nexus-shot` lädt die Bilder synchron: erst die Seite, dann alle Bilder, die im ersten Bildschirm (Viewport-Höhe)
  liegen oder nicht `lazy` sind, dann Neusetzen, dann die PNG. Statistikzeile neu: `images=<angefragt>/<bereit>/
  <kaputt> image_ms=<Abruf+Dekodieren> image_kb=<dekodiert>`; `first_paint_ms` misst weiter ohne Bilder.
- Der `CorpusLoader` liefert Bilder wie Stylesheets aus `resources.txt`. `corpus/fetch.ps1` lädt zusätzlich die
  Bilder, die Nexus für 1280 × 800 und Faktor 1 anfragt (Liste von `nexus-shot`, Weg dem Builder überlassen), und
  `shoot.ps1` lässt Chrome dieselben lokalen Dateien nutzen. **Der Abruf wird vorher mit Liste und Gesamtgröße beim
  Nutzer angefragt.**

### 6.10 Tests

- Bildformate: je Format ein winziges Bild (im Test erzeugt bzw. eingebettet) → Abmessungen und Pixel richtig;
  kaputte Bytes, abgeschnittene Datei, 0 × 0, riesige Abmessungen im Kopf (> 100 MP) → `kaputt` ohne Panik.
- `srcset`/`sizes`/`<picture>`: Wahl bei Faktor 1 und 2, `w` mit und ohne `sizes`, `type`- und `media`-Filter.
- Layout: natürliche Größe aus dem Bild, Seitenverhältnis bei nur `width`, Attribute gehen vor, `kaputt` mit
  `alt`-Text.
- Malen: Display-Einträge für `<img>`, `object-fit`, Hintergrund mit jeder `size`/`position`/`repeat`-Art und
  mehreren Ebenen; Raster-Pixeltests (Bild erscheint, Kacheln, Clip auf Box und Rundung).
- Dienst: Generation verwirft alte Ergebnisse; Budget hält (Cache wächst nicht über 64 MB); Lazy-Auswahl; Bündeln
  der Neusetzungen; Netz über den Testserver (Nicht-2xx, Abbruch über 16 MiB).
- CSS: Parsen der Hintergrund-Eigenschaften und `url()`-Auflösung gegen die Stylesheet-URL.
- Korpus: `paint.ps1`, `compare.ps1` unverändert; Augenvergleich mit `shoot.ps1` vor/nach; `first_paint_ms` nicht
  schlechter als M6a (Median aus 5 Läufen).

## 7. Abnahme

Durch den Nutzer, im Fenster (Release-Build):
1. `de.wikipedia.org/wiki/Rust_(Programmiersprache)`: Logo-Bild (PNG), Infobox- und Vorschaubilder erscheinen an
   der richtigen Stelle; der Text erscheint so schnell wie vorher, die Bilder danach.
2. `www.wikipedia.org`: der Globus erscheint (die Schriftzüge sind SVG und fehlen weiter).
3. Korpus-Seite News: die Aufmacher- und Vorschaubilder erscheinen; beim Herunterscrollen kommen die Lazy-Bilder
   nach, ohne Ruckeln; die RAM-Anzeige bleibt im Rahmen (Budget 64 + 32 MB plus Seite).
4. Ein Bild mit kaputter Adresse und `alt`-Text (Testseite) zeigt den Text.

Automatisch: `cargo test --workspace`, `paint.ps1` 29 von 29, `compare.ps1` 67 von 68, Augenvergleich und
Messwerte in `corpus/BASELINE.md`, Abschnitt M6b.

## 8. Dem Builder überlassen

- Anzahl der Dekodier-Arbeiter, Datenstrukturen von Bild-Tabelle und Caches, wie das Fenster vom Bilddienst
  erfährt (eigener `UserEvent` je Ankunft oder gebündelt).
- Verkleinerungsfilter (Qualität gegen Zeit; muss die 16 ms beim Scrollen nicht berühren, weil er im Arbeiter
  läuft) und ob ein Bild in mehreren Größen einen oder mehrere Cache-Einträge hat.
- Vier-Wert-Form von `background-position`.
- Wie `fetch.ps1` die Bildliste bekommt und wie `shoot.ps1` Chrome auf die lokalen Bilder lenkt.
- Aufteilung in Tasks.
