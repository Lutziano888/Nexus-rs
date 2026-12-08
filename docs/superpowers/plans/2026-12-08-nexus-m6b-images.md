# Nexus M6b: Bilder – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `<img>` (mit `srcset`/`sizes`/`<picture>`, `loading=lazy`, `alt`-Text bei Fehlern) und CSS-Hintergrundbilder
(png, jpeg, gif, webp) erscheinen an der richtigen Stelle in der richtigen Größe, ohne die erste Anzeige zu bremsen
und mit festem Speicherbudget.

**Architecture:** Weg 1 des Designs. Die Seite lädt und erscheint wie heute. `Page` bestimmt danach aus DOM, Stilen
und Layout die nötigen Bilder (`image_requests`); ein `ImageService` mit Arbeits-Threads holt sie, liest zuerst nur
die Abmessungen (`Probed`) und dekodiert auf Wunsch in Zielgröße (`Decoded`). Ein `Probed` kann ein Neusetzen der
Seite auslösen; ein `Decoded` landet im dekodierten Cache des Aufrufers, den der Rasterer über `Bitmaps` liest. Neue
Crate `nexus-image` (Formate, Grenzen, Bitmap, Caches) als Blatt; `nexus-paint` hängt von ihr ab.

**Tech Stack:** Rust 1.95, Edition 2024 · neu: `image` 0.25 (`default-features = false`, Features `png`, `jpeg`,
`gif`, `webp`; zieht `gif` 0.14, `image-webp` 0.2, `quick-error`) · nexus-css, nexus-layout, nexus-paint,
nexus-engine, nexus-net, Apps `nexus` und `nexus-shot`.

**Spec:** `docs/superpowers/specs/2026-12-08-nexus-m6b-images-design.md` (M6b-Design, freigegeben) und
`docs/superpowers/specs/2026-12-04-nexus-engine-design.md` (Grund-Spec). Beide lesen.

## Global Constraints

- Arbeitsort Cloud: Linux ohne Bildschirm. Dort laufen `cargo build`/`cargo test` und `nexus-shot`. Fenster,
  Abnahme, `paint.ps1`, `compare.ps1`, `shoot.ps1`, `fetch.ps1` laufen nur auf dem Windows-PC (Task 14).
- Rust 1.95 stable, Edition 2024. Neue Crates nur die oben genannten (cargo lädt sie in der Cloud selbst). Kein Netz
  in Tests: Netz nur gegen `nexus_net::TestServer`; Testbilder werden im Test mit den Encodern von `image` erzeugt.
- **Commits:** auf dem aktuellen Zweig (Cloud: `main-1z2i58`), danach `git push origin main-1z2i58` und
  `git push origin HEAD:main` (freigegeben). Nur die Dateien des Tasks mit Pfad (`git add <pfade>`), nie
  `git add -A`. Nie stash, reset oder Branch wechseln. Nachrichten enden mit
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Kein rustfmt; Handstil mit höchstens ~120 Spalten. Zeilenenden je Datei beibehalten. **CRLF** sind:
  `nexus-css/src/{cascade,media,values}.rs`, `nexus-css/tests/{cascade,values}.rs`,
  `nexus-layout/src/{block,build,dump,inline,lib,text,tree}.rs`, `nexus-layout/tests/inline.rs`,
  `nexus-engine/Cargo.toml`, `apps/nexus-shot/Cargo.toml`, `corpus/probe/compare.ps1`. Alles andere LF, neue
  Dateien LF. Prüfen mit `file <pfad>` vor dem ersten Edit.
- TDD: erst der fehlschlagende Test, dann der Code (superpowers:test-driven-development).
- Anti-Ziele des Designs (§2) wörtlich: „Kein Dekodieren und kein Skalieren im Fenster-Thread.“ „Die erste Anzeige
  wird nicht langsamer: Die Seite wartet nie auf Bilder (Ausnahme: `nexus-shot`).“ „Kein unbegrenzter Speicher.“
  „Keine Panik, kein Hängen, kein NaN durch kaputte, bösartige oder riesige Bilddateien.“ „Keine neuen Anfragen nach
  dem Verlassen einer Seite; späte Ergebnisse einer alten Seite werden verworfen.“
- Feste Werte: Cache dekodiert **64 MiB** (64 << 20 Bytes, RGBA8 = 4 Bytes/Pixel), Cache gepackt **32 MiB**; Datei
  höchstens **16 MiB** (16 << 20); Bild höchstens **100 000 000 Pixel**, Seite höchstens **32 768 px**; höchstens
  **512 Bild-URLs** pro Seite; höchstens **6** Abrufe gleichzeitig (`nexus_net::MAX_PARALLEL`); Zielgröße eines
  dekodierten Bildes höchstens **16 MiB** (ein Viertel des Budgets); Lazy-Bereich: vom oberen Rand des sichtbaren
  Bereichs bis eine Viewport-Höhe unter seinem unteren Rand.
- Accept für Bilder: `image/webp,image/png,image/jpeg,image/gif,*/*;q=0.5`; nur 2xx-Antworten gelten.
- Fertig heißt für jeden Task (Cloud): `cargo build --workspace` ohne Warnungen, `cargo test --workspace` ohne
  Fehlschläge außer den im Vorlauf notierten Windows-Tests.

## Entscheidungen dieses Plans (Design §8 und Lücken)

- `Ruling:` Neue Crate `crates/nexus-image` (Blatt, nur `image`): Format-Erkennung, Kopf lesen, Grenzen, Dekodieren
  in Zielgröße, `Bitmap`, `DecodedCache`, `PackedCache`. `nexus-paint` hängt von ihr ab (für `Bitmap`).
- `Ruling:` Ein Cache-Eintrag je Bild-URL: die größte gewünschte Zielgröße (Design §6.4 überlässt das). Kleinere
  Verwendungen skaliert der Rasterer beim Malen herunter.
- `Ruling:` Verkleinern im Arbeiter mit `image::imageops::resize` und `FilterType::Triangle` (bilinear über die
  ganze Fläche, flimmert nicht). Der Rasterer tastet bilinear ab; stimmen Bitmap- und Gerätegröße der Kachel
  überein, 1:1 ohne Filter.
- `Ruling:` Ein dekodiertes Bild macht die Fensterfläche ungültig (`Frame::invalidate`), das nächste Bild malt alles
  neu (Design §6.5 überlässt das Wie).
- `Ruling:` Das Fenster bündelt `Probed`-Ereignisse: es merkt sich nur „neu setzen“/„neu malen“ und führt das vor dem
  nächsten Zeichnen einmal aus (höchstens einmal pro Frame).
- `Ruling:` `url()` in **externen** Stylesheets wird nach dem Parsen gegen die URL des Stylesheets aufgelöst
  (`Stylesheet::resolve_urls`). `url()` aus `<style>` und `style=""` bleibt wie geschrieben; die Seite löst jede URL
  beim Sammeln gegen die Dokument-Basis auf (`Url::join` lässt absolute URLs unverändert). So braucht `nexus-css`
  keine `url`-Crate. Bekannte Lücke: `url()` in einem `var()`-Wert eines externen Stylesheets wird gegen die
  Dokument-Basis aufgelöst.
- `Ruling:` `background-position` ist eine Langform mit beiden Achsen; `background-position-x/-y` werden nicht
  unterstützt (Deklaration ungültig). Die Vier-Wert-Form (`right 10px top 5px`) wird mitgenommen: sie ist ein
  `LP` mit `pct = 100`, `px = -10`.
- `Ruling:` `background-image`-Ebenen mit `none`, Verläufen oder anderen Bildfunktionen sind leere Ebenen (`None`);
  die Liste behält ihre Länge, damit `-position`/`-size`/`-repeat` richtig paaren.
- `Ruling:` Leere Listen in `ResetStyle` bedeuten den Anfangswert (keine Ebene; `0% 0%`, `auto`, `repeat`), damit
  `ResetStyle::initial()` nichts anlegt.
- `Ruling:` Hintergrundbilder werden für jede Box mit Ebene und Rahmen-Box, die den Lazy-Bereich schneidet,
  angefragt; Inline-Boxen mit Hintergrundbild zählen mit (`tree.inline_boxes`), ihre Fragmente werden einzeln
  gemalt (wie die Hintergrundfarbe).
- `Ruling:` `<img>` wird geclippt auf die Inhaltsbox mit den inneren Radien (Rahmenradien minus Rahmen und Polster,
  wie Chrome); Hintergründe auf die Rahmen-Box mit den Rahmenradien.
- `Ruling:` `ImageSource` je geladener Seite: Netzseite → `client`; Korpus-Seite → nur `corpus` (deterministisch,
  kein Netz); einfache Datei → `client` und `files`. `data:` geht immer.
- `Ruling:` `nexus-shot` lädt in Runden: anfragen, auf alle Ergebnisse warten, neu setzen; höchstens 3 Runden
  (neu gesetzte Seiten können weitere Bilder in den ersten Bildschirm schieben).
- `Ruling:` `nexus-shot --images` gibt die angefragten Bild-URLs zeilenweise aus (`image <url>`); daraus baut
  `fetch.ps1` die Liste (Task 14).

## Review Focus

1. **Navigation, während Bilder unterwegs sind:** Ergebnisse der alten Seite kommen nach dem Wechsel an. Erwartet:
   werden verworfen, keine Neusetzung, keine neuen Abrufe für die alte Seite. Getestet in Task 11
   (`old_generation_is_dropped`) und Task 13 (`image_event_of_old_page_is_ignored`).
2. **Eine URL an zwei Stellen** (`<img>` 100 px breit und als Hintergrund 400 px): Erwartet: ein Abruf, ein
   Cache-Eintrag in der größeren Größe, beide Stellen gemalt. Getestet in Task 10
   (`same_url_twice_is_one_request_with_the_larger_size`).
3. **Riesige Abmessungen im Kopf** (PNG 40 000 × 1, PNG 20 000 × 20 000, 0 × 0): Erwartet: `Broken` ohne Panik und
   ohne Speicher zu holen. Getestet in Task 4 (`oversized_headers_are_rejected`).
4. **Kaputte `srcset`/`sizes`-Werte** (`srcset=", ,"`, `sizes="garbage"`, doppelte Deskriptoren): Erwartet: kaputte
   Kandidaten fallen weg, `src` bleibt, `sizes` fällt auf `100vw`. Getestet in Task 6 (`garbage_falls_back`).
5. **Bild kommt oberhalb des sichtbaren Bereichs an und ändert die Höhe:** Erwartet: neu gesetzt, Scroll-Stand in
   CSS-px bleibt (nur auf den neuen Bereich begrenzt), kein Sprung an den Anfang. Getestet in Task 13
   (`relayout_keeps_the_scroll_position`).

## Vorlauf (Controller, vor Task 1)

- [ ] `cargo test --workspace 2>&1 | tee <scratchpad>/tests-before.txt`; die fehlschlagenden Tests (erwartet nur
  Windows-gebundene in `nexus-sys`/`nexus-text`) notieren. Sie sind das Maß „keine neuen Fehlschläge“.
- [ ] `cargo build --release -p nexus-shot` und für jede Korpus-Seite `target/release/nexus-shot corpus/<seite>/index.html`
  fünfmal; Median von `first_paint_ms` je Seite notieren (Vergleich in Task 12). Dazu dreimal
  `nexus-shot corpus/news/index.html --bench-scroll`, `median_ms` notieren (Vergleich in Task 9).

---

### Task 1: Gerätefaktor in `Device`

**Files:**
- Modify: `crates/nexus-css/src/media.rs` (CRLF; Feld, `DESKTOP`, Features `resolution`, `-webkit-device-pixel-ratio`)
- Modify: `crates/nexus-engine/src/lib.rs` (`Page::resize` restylt auch bei anderem Faktor)
- Modify: `apps/nexus/src/main.rs` (`page_device`, Tests), `apps/nexus-shot/src/main.rs` (Device aus `--scale`)
- Modify: alle `Device { width, height }`-Literale (`crates/nexus-engine/tests/page.rs`, `crates/nexus-paint/tests/common/mod.rs`)

**Interfaces:**
- Produces: `pub struct Device { pub width: f32, pub height: f32, pub scale: f32 }`;
  `Device::DESKTOP = Device { width: 1280.0, height: 800.0, scale: 1.0 }`;
  `fn page_device(width: u32, height: u32, scale: f32) -> Device` setzt `scale`.

- [ ] **Step 1: Failing tests**
  - `media.rs` (Modul-Tests): `resolution_follows_the_scale`: `(min-resolution: 2dppx)` ist falsch bei
    `scale: 1.0`, wahr bei `2.0`; `(-webkit-min-device-pixel-ratio: 1.5)` wahr bei `2.0`.
  - `crates/nexus-engine/tests/page.rs`: `resize_with_another_scale_restyles`: Seite mit
    `<style>@media (min-resolution:2dppx){p{color:red}}</style><p>x`; `resize` mit gleicher Breite und `scale: 2.0`
    gibt `true`, die Farbe von `p` ist danach rot.
  - `apps/nexus/src/main.rs` Test `page_viewport_lies_below_the_bar` erwartet `scale` im Ergebnis
    (`page_device(1600, 1000, 1.25).scale == 1.25`).
- [ ] **Step 2:** `cargo test -p nexus-css resolution_follows -p nexus-engine resize_with -p nexus` → FAIL (Kompilierfehler: kein Feld `scale`).
- [ ] **Step 3: Implement.** Feld anlegen, Media-Features lesen `d.scale` statt `1.0`. `Page::resize`:
  `width_changed || device.scale != self.device.scale` restylt. `nexus-shot` lädt mit
  `Device { scale: args.scale, ..Device::DESKTOP }`. Übrige Literale bekommen `scale: 1.0`.
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(css): device scale for resolution queries`.

---

### Task 2: CSS-Langformen für Hintergründe und `object-fit`

**Files:**
- Modify: `crates/nexus-css/src/properties.rs` (LF; Langformen, Parser), `crates/nexus-css/src/computed.rs` (LF),
  `crates/nexus-css/src/cascade.rs` (CRLF; Zuweisen und `inherit`/`initial`-Kopie), `crates/nexus-css/src/lib.rs`
- Test: `crates/nexus-css/tests/properties.rs`, `crates/nexus-css/tests/cascade.rs` (CRLF)

**Interfaces:**
- Produces (computed, öffentlich, in `ResetStyle`):
  ```rust
  /// One `background-size` value; `None` sides are `auto`.
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
  pub enum BgSizeC { Cover, Contain, Explicit(Option<LP>, Option<LP>) }
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
  pub enum ObjectFit { Fill, Contain, Cover, None, ScaleDown }
  pub background_image: Arc<[Option<Arc<str>>]>,   // URL as written (Task 3 resolves external sheets)
  pub background_position: Arc<[[LP; 2]]>,
  pub background_size: Arc<[BgSizeC]>,
  pub background_repeat: Arc<[[bool; 2]]>,          // (x, y) repeats
  pub object_fit: ObjectFit,                         // initial Fill
  pub object_position: [LP; 2],                      // initial 50% 50%
  ```
  Leere Listen = Anfangswert (siehe Rulings). Langformen `background-image`, `background-position`,
  `background-size`, `background-repeat`, `object-fit`, `object-position`; Specified-Typen dem Builder überlassen
  (Längen werden wie `padding` zur Berechnungszeit zu `LP`).
- Produces: `pub fn bg_layer<T: Copy>(list: &[T], i: usize, initial: T) -> T` in `computed.rs` (Paarung: `list[i % len]`,
  leer → `initial`).

- [ ] **Step 1: Failing tests** (`tests/properties.rs` über `parse_declaration_block`, `tests/cascade.rs` über `compute_styles`):
  - `background_image_layers`: `url(a.png), linear-gradient(red,blue), none, url("b c.png")` →
    `[Some("a.png"), None, None, Some("b c.png")]`; `url(a.png) red` ist ungültig.
  - `background_position_forms`: `center` → `[50%, 50%]`; `right bottom` → `[100%, 100%]`; `top` → `[50%, 0%]`;
    `10px 20%` → `[10px, 20%]`; `right 10px top 5px` → `[LP{px:-10,pct:100}, LP{px:5,pct:0}]`; `1em 0` mit
    `font-size:20px` → `[20px, 0]`; `left right` ungültig.
  - `background_size_forms`: `cover`, `contain`, `auto` → `Explicit(None,None)`, `50%` → `Explicit(Some(50%), None)`,
    `10px auto`, `-1px` ungültig.
  - `background_repeat_forms`: `repeat-x` → `[true,false]`, `no-repeat` → `[false,false]`,
    `space round` → `[true,true]`, `repeat no-repeat` → `[true,false]`.
  - `object_fit_and_position`: `object-fit: cover`, `object-position: left top` → `[0%, 0%]`.
  - `background_lists_are_not_inherited`: Kind mit `background-image: inherit` übernimmt die Liste der Eltern.
- [ ] **Step 2:** `cargo test -p nexus-css` → FAIL.
- [ ] **Step 3: Implement** die Langformen im `longhands!`-Makro, Zuweisung in `cascade.rs` neben
  `BackgroundColor`, Kopie für `inherit`/`initial`, `bg_layer`. Hash/Eq der `ResetStyle` bleiben abgeleitet.
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(css): background image, position, size, repeat and object-fit longhands`.

---

### Task 3: Kurzform `background` und Auflösen von `url()`

**Files:**
- Modify: `crates/nexus-css/src/properties.rs` (`parse_background`, `ShorthandId::Background::longhands`),
  `crates/nexus-css/src/stylesheet.rs` (`resolve_urls`)
- Modify: `crates/nexus-engine/src/lib.rs` (`add_sheet` ruft `resolve_urls` für Stylesheets mit URL)
- Test: `crates/nexus-css/tests/properties.rs`, `crates/nexus-css/tests/stylesheet.rs`, `crates/nexus-engine/tests/page.rs`

**Interfaces:**
- Consumes: Langformen aus Task 2.
- Produces: `impl Stylesheet { pub fn resolve_urls(&mut self, resolve: &dyn Fn(&str) -> Option<Arc<str>>) }`:
  ersetzt jede `url` in `background-image`-Deklarationen aller Regeln (auch in `@media`); `None` macht die Ebene leer.
  Blöcke sind `Arc<DeclarationBlock>`: `Arc::make_mut`.
- `background` setzt jetzt `background-color`, `-image`, `-position`, `-size`, `-repeat` (fehlende Teile auf den
  Anfangswert); `-attachment`, `-origin`, `-clip` werden geprüft und verworfen. Die Prüfung auf ungültige Werte
  (Hack `red\9`) bleibt wie heute.

- [ ] **Step 1: Failing tests**
  - `background_shorthand_layers`: `url(a.png) no-repeat right 4px top / 10px 20px, #fff url(b.png)` ist ungültig
    (Farbe nicht in der letzten Ebene); `url(a.png) no-repeat center / cover, url(b.png) red` →
    Bilder `[a, b]`, Repeat `[[false,false],[true,true]]`, Größe `[Cover, Explicit(None,None)]`, Farbe rot.
  - `background_shorthand_resets`: `background-image:url(x); background: red` → Bildliste leer, Farbe rot.
  - `background_keeps_rejecting_hacks`: `background: red\9` lässt die vorige Deklaration stehen (wie heute).
  - `resolve_urls_rewrites_nested_rules` (stylesheet.rs): `@media all{a{background:url(i.png)}}` mit
    `|u| Some(format!("https://x/{u}").into())` → `Some("https://x/i.png")`.
  - `stylesheet_urls_resolve_against_the_sheet` (engine page.rs, `MapLoader`): Seite `https://h/p/index.html` linkt
    `../css/s.css` mit `div{background-image:url(../img/a.png)}` → berechneter Wert `https://h/img/a.png`;
    `<style>` mit `url(b.png)` bleibt `b.png`.
- [ ] **Step 2:** `cargo test -p nexus-css -p nexus-engine` → FAIL.
- [ ] **Step 3: Implement.** `add_sheet` ruft nach `parse_stylesheet` für `sheet_url = Some(u)`
  `sheet.resolve_urls(&|s| u.join(s).ok().map(|j| Arc::from(j.as_str())))`.
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(css): background shorthand with images, urls resolved per stylesheet`.

---

### Task 4: Crate `nexus-image`: Formate, Kopf, Dekodieren

**Files:**
- Create: `crates/nexus-image/Cargo.toml`, `crates/nexus-image/src/lib.rs`, `crates/nexus-image/src/decode.rs`
- Modify: `Cargo.toml` (Workspace: `image = { version = "0.25", default-features = false, features = ["png", "jpeg", "gif", "webp"] }`,
  `nexus-image = { path = "crates/nexus-image" }`)
- Test: `crates/nexus-image/tests/decode.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub enum Format { Png, Jpeg, Gif, Webp }
  /// Premultiplied RGBA8, row-major, `width * height * 4` bytes.
  #[derive(Clone, Debug, PartialEq)]
  pub struct Bitmap { width: u32, height: u32, data: Arc<[u8]> }
  impl Bitmap { pub fn new(width: u32, height: u32, data: Arc<[u8]>) -> Option<Bitmap>; pub fn width(&self) -> u32;
                pub fn height(&self) -> u32; pub fn data(&self) -> &[u8]; pub fn bytes(&self) -> usize }
  pub const MAX_FILE: usize = 16 << 20;
  pub const MAX_PIXELS: u64 = 100_000_000;
  pub const MAX_SIDE: u32 = 32_768;
  pub const MAX_BITMAP: usize = 16 << 20;
  pub fn sniff(bytes: &[u8]) -> Option<Format>;                       // magic bytes only
  pub fn probe(bytes: &[u8]) -> Option<(Format, u32, u32)>;           // header only, limits checked
  pub fn decode(bytes: &[u8], width: u32, height: u32) -> Option<Bitmap>;
  ```
  `decode` dekodiert das erste Bild, verkleinert auf `min(width, natürlich) × min(height, natürlich)` (nie größer),
  danach so weit, dass `w*h*4 ≤ MAX_BITMAP` (Seitenverhältnis bleibt, mindestens 1 × 1), premultipliziert. Alles
  in `std::panic::catch_unwind`; Fehler, Grenzen, 0 × 0 → `None`. `image::Limits` setzt `max_alloc` auf
  `MAX_PIXELS * 4`.

- [ ] **Step 1: Failing tests** (Bilder im Test mit `image`-Encodern erzeugen: PNG, JPEG, GIF, WebP verlustfrei;
  `image` als dev-dependency mit denselben Features):
  - `sniffs_by_magic_bytes`: alle vier Formate erkannt; `<svg`, `GIF8` allein, leere Bytes → `None`;
    ein PNG mit Endung/Typ egal (es gibt keine).
  - `probe_reads_sizes`: 3 × 2 je Format → `(fmt, 3, 2)`.
  - `decode_keeps_pixels`: 2 × 1 PNG, Pixel rot und halbtransparent blau (a = 128) → Daten
    `[255,0,0,255, 0,0,128,128]` (premultipliziert).
  - `decode_shrinks_but_never_grows`: 100 × 50 PNG, Ziel 10 × 5 → 10 × 5; Ziel 400 × 200 → 100 × 50.
  - `decode_caps_the_bitmap`: 4000 × 2000 PNG (einfarbig), Ziel 4000 × 2000 → `bytes() <= MAX_BITMAP`, Verhältnis 2:1 ± 1 px.
  - `oversized_headers_are_rejected`: PNG-Kopf 40 000 × 1 (von Hand: IHDR mit gültiger CRC, ohne Daten),
    20 000 × 20 000, 0 × 0 → `probe` und `decode` `None`.
  - `garbage_is_none`: abgeschnittenes PNG (halbe Datei), Zufallsbytes, JPEG-Kopf ohne Daten → `decode` `None`, keine Panik.
  - `gif_and_webp_take_the_first_frame`: animiertes GIF mit 2 Bildern (rot, dann grün) → rot.
- [ ] **Step 2:** `cargo test -p nexus-image` → FAIL.
- [ ] **Step 3: Implement** mit `image::ImageReader::with_format`, `into_dimensions` für `probe`, `resize` mit
  `FilterType::Triangle`.
- [ ] **Step 4:** `cargo test -p nexus-image` → PASS; `cargo build --workspace` ohne Warnungen.
- [ ] **Step 5: Commit** `feat(image): nexus-image crate: sniff, probe and decode png/jpeg/gif/webp` (Cargo.lock mit).

---

### Task 5: Caches mit Budget

**Files:**
- Create: `crates/nexus-image/src/cache.rs`
- Test: `crates/nexus-image/tests/cache.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const DECODED_BUDGET: usize = 64 << 20;
  pub const PACKED_BUDGET: usize = 32 << 20;
  /// Decoded bitmaps by key (URL without fragment), least recently used out first. Owned by one thread.
  pub struct DecodedCache { .. }
  impl DecodedCache {
      pub fn new(budget: usize) -> DecodedCache;
      pub fn insert(&mut self, key: Arc<str>, bitmap: Bitmap);   // replaces; evicts LRU until bytes <= budget
      pub fn get(&self, key: &str) -> Option<&Bitmap>;            // marks used (Cell stamp)
      pub fn size_of(&self, key: &str) -> Option<(u32, u32)>;     // does not mark
      pub fn bytes(&self) -> usize;
  }
  pub struct PackedCache { .. }  // same shape for Arc<[u8]>, budget PACKED_BUDGET, Send (lives behind a Mutex)
  impl PackedCache { pub fn new(budget: usize) -> PackedCache; pub fn insert(&mut self, key: Arc<str>, bytes: Arc<[u8]>);
                     pub fn get(&mut self, key: &str) -> Option<Arc<[u8]>>; pub fn bytes(&self) -> usize }
  ```
  Ein Eintrag größer als das Budget wird nicht aufgenommen.

- [ ] **Step 1: Failing tests:** `decoded_cache_holds_its_budget` (Budget 1000, Bitmaps à 400 Bytes, drei
  einfügen → zwei bleiben, `bytes() <= 1000`); `lru_keeps_the_recently_used` (a, b einfügen, `get(a)`, c einfügen →
  b verdrängt); `replace_counts_once`; `too_big_is_not_kept`; dasselbe für `PackedCache`.
- [ ] **Step 2:** `cargo test -p nexus-image` → FAIL.
- [ ] **Step 3: Implement** (Datenstruktur dem Builder überlassen; Zeitstempel als `Cell<u64>`).
- [ ] **Step 4:** `cargo test -p nexus-image` → PASS.
- [ ] **Step 5: Commit** `feat(image): decoded and packed caches with byte budgets and LRU`.

---

### Task 6: `srcset`, `sizes`, `<picture>`

**Files:**
- Create: `crates/nexus-engine/src/srcset.rs` (LF; `mod srcset;` in `lib.rs`)
- Test: `crates/nexus-engine/tests/srcset.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, Copy, Debug, PartialEq)]
  pub enum Descriptor { X(f32), W(u32) }
  #[derive(Clone, Debug, PartialEq)]
  pub struct Candidate { pub url: String, pub descriptor: Descriptor }
  pub fn parse_srcset(s: &str) -> Vec<Candidate>;                     // HTML §4.8.4.2.5
  pub fn source_size(sizes: Option<&str>, device: &Device) -> f32;    // px; fallback 100vw
  /// The chosen source of `<img>` `img`: URL as written and its density.
  pub fn select_image(doc: &Document, img: NodeId, device: &Device) -> Option<(String, f32)>;
  ```
  Regeln aus Design §6.2: `<source>` nur als Kind von `<picture>` vor dem `<img>`, `type` fehlt oder ist
  `image/png|jpeg|gif|webp` (ohne Parameter, Groß/klein egal), `media` passt (`parse_media_query_list`). `src` ist
  Kandidat `1x`, wenn kein Kandidat mit Dichte 1 existiert. Wahl: kleinste Dichte ≥ `device.scale`, sonst größte.
  `sizes`-Längen über `nexus_css::parse_length`, `Context { font_size: 16, root_font_size: 16, viewport_w, viewport_h }`;
  Prozent ungültig; `auto` = `100vw`.

- [ ] **Step 1: Failing tests:**
  - `x_descriptors`: `srcset="a.png 1x, b.png 2x"`, `src="c.png"` → bei Faktor 1 `("a.png",1.0)`, bei 2 `("b.png",2.0)`,
    bei 3 `("b.png",2.0)`.
  - `w_descriptors_with_sizes`: `srcset="s.png 400w, l.png 1200w" sizes="(max-width: 600px) 100vw, 600px"`,
    Viewport 1280 → Quellgröße 600, Dichten 0.667/2 → Faktor 1 `l.png` mit Dichte 2.0; Viewport 500, Faktor 1 →
    Quellgröße 500, Dichten 0.8/2.4 → `l.png`, 2.4.
  - `w_without_sizes_is_100vw`; `src_only`; `no_src_no_srcset_is_none`.
  - `picture_sources`: erste `<source type="image/avif">` übersprungen, zweite mit `media="(max-width: 100px)"`
    übersprungen, dritte gewählt; ohne passende `<source>` das `<img>`.
  - `garbage_falls_back`: `srcset=", ,"` und `src="a.png"` → `a.png`; `srcset="a.png 1x 2x"` (doppelt) verworfen;
    `sizes="garbage"` → 100vw; `srcset="a.png 0x"` verworfen.
  - `urls_with_commas`: `srcset="data:image/png;base64,AAA= 1x"` bleibt eine URL.
- [ ] **Step 2:** `cargo test -p nexus-engine --test srcset` → FAIL.
- [ ] **Step 3: Implement** nach dem HTML-Algorithmus (Komma-Trennung, Klammern in Deskriptoren).
- [ ] **Step 4:** PASS.
- [ ] **Step 5: Commit** `feat(engine): srcset, sizes and picture source selection`.

---

### Task 7: Layout mit Bildzuständen und `alt`-Text

**Files:**
- Modify: `crates/nexus-layout/src/tree.rs` (CRLF; `ImageState`, Feld `image` in `BoxKind::Replaced`),
  `crates/nexus-layout/src/build.rs` (CRLF; `build_box_tree_with`), `crates/nexus-layout/src/atomic.rs` (LF;
  `natural_size`), `crates/nexus-layout/src/lib.rs` (CRLF; Exporte), übrige `BoxKind::Replaced`-Muster (`..`)
- Test: `crates/nexus-layout/tests/atomic.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, Debug, PartialEq)]
  pub enum ImageState { Pending, Ready { key: Arc<str>, width: u32, height: u32, density: f32 }, Broken }
  pub type ImageStates = HashMap<NodeId, ImageState>;
  pub fn build_box_tree_with(doc: &Document, styles: &StyleMap, fonts: &mut Fonts, images: &ImageStates) -> BoxTree;
  // build_box_tree(doc, styles, fonts) = build_box_tree_with(.., &ImageStates::new())
  BoxKind::Replaced { natural_w: f32, natural_h: f32, ratio: Option<f32>, image: Option<Arc<str>> }
  ```
- Regeln: `img` mit `Ready` → natürliche Größe `width/density × height/density` (geklemmt), Verhältnis
  `width/height`, `image: Some(key)`. Sonst (0, 0), Verhältnis aus den `width`/`height`-Attributen, wenn beide
  positive Ganzzahlen sind. `Broken` mit nicht leerem `alt` (nach Trimmen) → kein ersetztes Element: haben
  `width` **und** `height` (berechnet) nicht `auto`, entsteht eine atomare Box (wie `inline-block`) mit dem
  `alt`-Text als Inhalt; sonst eine Inline-Box mit dem Text (über `Next::Text`, wie bei Pseudo-Elementen).

- [ ] **Step 1: Failing tests** (`tests/atomic.rs`, Hilfsfunktion `lay_images(html, &[(id, ImageState)])`):
  - `ready_image_has_its_natural_size`: `<img id=i>` Ready 200 × 100, Dichte 2 → Inhaltsbox 100 × 50.
  - `width_attribute_keeps_the_ratio`: `<img id=i width=50>` Ready 200 × 100 → 50 × 25.
  - `pending_image_takes_the_ratio_from_attributes`: `<img id=i width=400 height=200 style="width:100px;height:auto">`
    Pending → 100 × 50 (ohne `height:auto` gilt die Attribut-Höhe 200, wie in Chrome); nur `width=400` mit
    `style="width:100px"` → 100 × 0.
  - `css_size_wins`: `style="width:10px;height:10px"` Ready 200 × 100 → 10 × 10.
  - `broken_with_alt_flows_as_text`: `<p id=p>a<img alt="Bild">b` Broken → Zeilentext `"aBildb"`.
  - `broken_with_alt_and_size_is_a_box`: `<img id=i alt="Bild" width=80 height=40>` Broken → Box 80 × 40 mit
    einer Zeile `"Bild"`.
  - `broken_without_alt_stays_empty`: `alt=""` Broken, `width=80 height=40` → ersetzte Box 80 × 40 ohne Text.
- [ ] **Step 2:** `cargo test -p nexus-layout --test atomic` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(layout): natural image sizes from image states, alt text for broken images`.

---

### Task 8: Display-Liste: Bild-Einträge

**Files:**
- Modify: `crates/nexus-paint/src/list.rs` (`Item::Image`, `push`), `crates/nexus-paint/src/build.rs`
  (`build_display_list_with`, Hintergrund-Ebenen, `<img>`), `crates/nexus-paint/src/lib.rs`,
  `crates/nexus-paint/Cargo.toml` (`nexus-image`)
- Create: `crates/nexus-paint/src/image.rs` (Geometrie: Kacheln, `object-fit`)
- Test: `crates/nexus-paint/tests/display.rs`

**Interfaces:**
- Produces:
  ```rust
  /// An image: tile `tile` (document px; its size is one copy of the image), repeated per `repeat` (x, y) over
  /// `clip`, painted only inside `clip` rounded by `radii`.
  Item::Image { key: Arc<str>, tile: Rect, repeat: [bool; 2], clip: Rect, radii: Radii }
  pub trait ImageLookup {
      /// Key and pixel size of the background image `url` as written in the style; `None`: not (yet) known.
      fn background(&self, url: &str) -> Option<(Arc<str>, u32, u32)>;
  }
  pub struct NoImages;   // implements ImageLookup (and Bitmaps, Task 9): nothing
  pub fn build_display_list_with(doc: &Document, tree: &BoxTree, fonts: &Fonts, images: &dyn ImageLookup) -> DisplayList;
  // build_display_list = build_display_list_with(.., &NoImages)
  ```
  `push`: Bounds = `clip`; leer bei `clip` ohne Fläche oder Kachel ohne Fläche; Koordinaten geklemmt.
- Hintergrund (Design §6.5): je Ebene von hinten (letzte zuerst) nach der Hintergrundfarbe, vor dem Rahmen, auch bei
  der Box, die ihre Farbe an die Leinwand gibt; Ursprung Padding-Box, `clip` Rahmen-Box mit Rahmenradien;
  natürliche Größe = Pixelgröße. Kachelgröße nach `background-size`: `auto`/`auto` natürlich; eine Seite gegeben →
  andere über das Verhältnis; `cover`/`contain` an der Padding-Box; Prozent gegen die Padding-Box. Lage:
  `x = origin.x + pos_x.resolve(padding_w - tile_w)` (ebenso y). Inline-Boxen: je Fragment wie `inline_box`.
- `<img>` (ersetzte Box mit `image: Some(key)`, `visibility: visible`): `clip` = Inhaltsbox mit inneren Radien;
  Kachel nach `object-fit` (`fill`: Inhaltsbox; `contain`/`cover`: skaliert auf die Box; `none`: natürliche Größe;
  `scale-down`: kleiner aus `none` und `contain`), Lage nach `object-position` wie oben; `repeat` `[false,false]`.
  Natürliche Größe = `natural_w × natural_h` der Box.

- [ ] **Step 1: Failing tests** (`tests/display.rs`; `TestImages` = `HashMap<&str,(u32,u32)>` als `ImageLookup`):
  - `img_fills_its_content_box`: `<img>` Ready 20 × 10 in `width:40px;height:40px;padding:5px` → Kachel und clip
    = Inhaltsbox (40 × 40 an Polster-Ecke).
  - `object_fit_contain_and_cover`: 40 × 40-Box, Bild 20 × 10: `contain` → Kachel 40 × 20, y-Versatz 10; `cover` →
    Kachel 80 × 40, x-Versatz −20; `none` → 20 × 10 zentriert.
  - `background_layers_in_order`: `background: url(a) no-repeat, url(b)`; Liste: Rect (Farbe), Image b, Image a,
    Border.
  - `background_size_and_position`: Box Padding-Box 100 × 50, Bild 10 × 10: `right 10px top 5px / 20px auto` →
    Kachel (70, 5, 20, 20); `cover` → 100 × 100; `contain` → 50 × 50; `50%` → 50 × 50.
  - `unknown_background_paints_nothing`: Lookup liefert `None` → kein Image-Eintrag.
  - `background_clip_is_the_border_box_with_radii`: `border:2px solid;border-radius:6px` → `clip` = Rahmen-Box,
    Radien 6.
  - `hidden_image_is_not_listed`: `visibility:hidden` → kein Image-Eintrag.
- [ ] **Step 2:** `cargo test -p nexus-paint --test display` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(paint): image items for backgrounds and img with object-fit`.

---

### Task 9: Rasterer malt Bilder, Maske für Rundungen

**Files:**
- Modify: `crates/nexus-paint/src/raster.rs` (`render_with`, Bild malen), `crates/nexus-paint/src/path.rs`
  (`Scratch::fill_shape_by`), `crates/nexus-paint/src/frame.rs` (`Frame::render_with`)
- Test: `crates/nexus-paint/tests/raster.rs`, `crates/nexus-paint/tests/frame.rs`

**Interfaces:**
- Consumes: `nexus_image::Bitmap`, `Item::Image` (Task 8).
- Produces:
  ```rust
  pub trait Bitmaps { fn bitmap(&self, key: &str) -> Option<&Bitmap>; }
  impl Bitmaps for nexus_image::DecodedCache  // via get()
  impl Bitmaps for NoImages
  pub fn render_with(list: &DisplayList, target: &mut PixmapMut<'_>, top: i32, scale: f32, fonts: &Fonts,
                     glyphs: &mut GlyphCache, images: &dyn Bitmaps) -> RenderStats;   // render = .., &NoImages
  impl Frame { pub fn render_with(&mut self, list: &DisplayList, scroll: f32, fonts: &Fonts, glyphs: &mut GlyphCache,
                                  images: &dyn Bitmaps) -> FrameStats; }               // render = .., &NoImages
  impl Scratch { pub fn fill_shape_by(&mut self, pm: &mut PixmapMut<'_>, shade: &mut dyn FnMut(i64, i64) -> [u8; 4]); }
  ```
  `fill_shape_by`: dieselbe Flächenabdeckung wie `fill_shape`, die Farbe je Gerätepixel (x, y in Zielkoordinaten)
  kommt premultipliziert aus `shade` und wird mit der Abdeckung multipliziert (die Maske).
- Malen: Kachel- und Clip-Kanten auf Gerätepixel runden (`snap`); je Zielpixel im Clip den Pixelmittelpunkt in
  Kachelkoordinaten umrechnen, bei `repeat` modulo Kachelgröße, sonst außerhalb der Kachel nichts; Bitmap bilinear
  abtasten (Kachel und Bitmap gleich groß in Gerätepixeln → 1:1); mit `sf.mul` (Gruppen-Alpha) multiplizieren;
  source-over. Ohne Radien Rechteck-Schleife, mit Radien `fill_shape_by` über `rounded_rect`. Fehlt das Bitmap: nichts.

- [ ] **Step 1: Failing tests** (`tests/raster.rs`; `TestBitmaps` = `HashMap<String, Bitmap>`):
  - `image_is_painted_1_to_1`: 2 × 2-Bitmap (rot, grün / blau, weiß), Kachel (1,1,2,2), Faktor 1 → genau diese
    vier Pixel, Rand weiß.
  - `image_scales_with_the_device`: dieselbe Kachel bei Faktor 2 → Pixel (2,2) rot, (5,5) weiß-nah.
  - `image_repeats_and_clips`: 2 × 2 rot/grün-Bitmap, Kachel 2 × 2 bei (0,0), `repeat [true,false]`, Clip (0,0,7,4)
    → Zeile 0 wiederholt sich bis x = 6, Zeilen 2–3 weiß, Spalte 7 weiß.
  - `missing_bitmap_paints_nothing`.
  - `transparent_pixels_blend`: Bitmap halbtransparent schwarz premultipliziert `[0,0,0,128]` über weiß → `[127..128]`.
  - `rounded_clip_masks_the_corner`: Bitmap rot 20 × 20, Kachel = Clip (0,0,20,20), Radien 10 → Pixel (0,0) weiß,
    (10,10) rot, Kantenpixel (3,3) zwischen beiden.
  - `opacity_group_fades_images`: in `PushOpacity 0.5` → rot wird `[255,128,128]` ± 1.
  - `frame.rs`: `render_with_images_after_invalidate_repaints` (erstes Bild ohne Bitmap, dann mit, nach
    `invalidate` sichtbar).
- [ ] **Step 2:** `cargo test -p nexus-paint` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge; `cargo build --release -p nexus-shot` und
  `target/release/nexus-shot corpus/news/index.html --bench-scroll` dreimal; `median_ms` in den Bericht (der
  Controller vergleicht mit dem Vorlauf, Grenze + 10 %).
- [ ] **Step 5: Commit** `feat(paint): raster images with bilinear sampling and a rounded-corner mask`.

---

### Task 10: Bilder einer Seite (`Page`)

**Files:**
- Create: `crates/nexus-engine/src/images.rs` (LF; `PageImages`)
- Modify: `crates/nexus-engine/src/lib.rs` (Feld in `Page`, `layout`/`paint`/`resize` nutzen es, Exporte),
  `crates/nexus-engine/Cargo.toml` (CRLF; `nexus-image`)
- Test: `crates/nexus-engine/tests/images.rs`

**Interfaces:**
- Consumes: `select_image` (Task 6), `ImageStates`/`build_box_tree_with` (Task 7), `ImageLookup`/
  `build_display_list_with`/`Item::Image` (Task 8).
- Produces:
  ```rust
  #[derive(Clone, Debug, PartialEq)]
  pub struct ImageRequest { pub url: Url, pub key: Arc<str> }     // key = url without fragment, as string
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub enum Probe { Ready { width: u32, height: u32 }, Broken }
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub enum Update { None, Repaint, Relayout }
  #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
  pub struct ImageStats { pub requested: u32, pub ready: u32, pub broken: u32, pub skipped: u32 }
  impl Page {
      /// Images due now and not asked for yet, visible ones first, then document order; at most 512 keys per page.
      pub fn image_requests(&mut self, scroll_y: f32) -> Vec<ImageRequest>;
      /// Records the header result of `key`; what the page must do so it shows.
      pub fn image_probed(&mut self, key: &str, probe: Probe) -> Update;
      /// Device size each key is painted at (largest use; never above its pixel size; capped to MAX_BITMAP).
      pub fn wanted_sizes(&self, scale: f32) -> Vec<(Arc<str>, u32, u32)>;
      pub fn image_stats(&self) -> ImageStats;
  }
  ```
- Regeln: Auswahl (`select_image`) für jedes `<img>` beim Laden und bei `resize` mit anderer Breite oder anderem
  Faktor; Auflösen gegen `Page::base` (ohne Basis: nur absolute URLs); erlaubt `http`, `https`, `data:`, `file:` nur
  wenn die Seiten-URL `file:` ist. Hintergründe: jede nicht leere Ebene von Boxen und Inline-Boxen mit Rahmen-Box im
  Lazy-Bereich. `<img>` ohne `loading=lazy` immer fällig, mit `lazy` nur im Lazy-Bereich (Box 0 × 0 zählt an ihrer
  Stelle). `display:none` hat keine Box und wird nie fällig. `image_probed`: Ready eines `<img>`, dessen
  Inhaltsbreite und -höhe beide nicht `auto` sind → `Repaint`, sonst `Relayout`; Hintergrund → `Repaint`; Broken
  eines `<img>` mit `alt` → `Relayout`. `Repaint` heißt: Aufrufer ruft `paint`, `Relayout`: `layout` und `paint`.
  `Page` implementiert `ImageLookup` (Hintergründe: nur `Ready`).

- [ ] **Step 1: Failing tests** (`tests/images.rs`, Seiten über `Page::load` mit `NoLoader`, Basis `https://h/`):
  - `requests_resolve_and_filter`: `<img src=a.png><img src="javascript:x"><img src=file:///c:/x.png>
    <div style="background:url(b.png)">x</div>` → Schlüssel `["https://h/a.png", "https://h/b.png"]`.
  - `lazy_images_wait_for_the_viewport`: Viewport 800 × 600, `<div style="height:2000px"></div>
    <img loading=lazy src=l.png width=10 height=10>` → bei `scroll_y = 0` keine Anfrage, bei `scroll_y = 900` eine
    (Bereich bis 900 + 600 + 600); zweiter Aufruf liefert sie nicht noch einmal.
  - `hidden_images_are_never_requested`: `display:none`-Elternteil.
  - `same_url_twice_is_one_request_with_the_larger_size`: `<img src=a.png width=100 height=100>` und
    `<div style="width:400px;height:400px;background:url(a.png) 0 0/400px 400px">` → eine Anfrage; nach
    `image_probed(Ready 800 × 800)` und `paint` liefert `wanted_sizes(1.0)` `[(a, 400, 400)]`, bei Faktor 2 `(800, 800)`,
    nie über 800.
  - `probe_updates`: `<img src=a.png>` → `Relayout` und danach Box 30 × 20 bei Ready 30 × 20; `<img src=b.png
    width=5 height=5>` → `Repaint`; Hintergrund → `Repaint`.
  - `at_most_512_urls`: 600 verschiedene `<img>` → 512 Anfragen, `skipped == 88`.
  - `srcset_follows_the_scale`: `srcset="a.png 1x, b.png 2x"`; `resize` auf Faktor 2 → neue Anfrage für `b.png`.
- [ ] **Step 2:** `cargo test -p nexus-engine --test images` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(engine): page image table: requests, lazy range, probes and wanted sizes`.

---

### Task 11: Bilddienst (Threads, Abruf, Dekodieren)

**Files:**
- Create: `crates/nexus-engine/src/image_service.rs` (LF)
- Modify: `crates/nexus-net/src/lib.rs` (`Kind::Image`, `Limits::image_bytes`), `crates/nexus-engine/src/load.rs`
  (`Loaded::images`), `crates/nexus-engine/src/lib.rs` (Exporte, `CorpusLoader` in `Arc` teilbar)
- Test: `crates/nexus-net/tests/fetch.rs`, `crates/nexus-engine/tests/image_service.rs`

**Interfaces:**
- Produces (nexus-net): `Kind::Image` mit dem Accept aus den Global Constraints; `Limits { image_bytes: 16 << 20, .. }`;
  größer → `NetErrorKind::TooLarge`.
- Produces (engine):
  ```rust
  #[derive(Clone, Default)]
  pub struct ImageSource { pub client: Option<Client>, pub corpus: Option<Arc<CorpusLoader>>, pub files: bool }
  pub struct Loaded { .., pub images: ImageSource }
  pub enum ImageEvent {
      Probed { generation: u64, key: Arc<str>, probe: Probe },
      Decoded { generation: u64, key: Arc<str>, bitmap: Bitmap },
  }
  pub struct ImageService { .. }
  impl ImageService {
      pub fn new(notify: Box<dyn Fn(ImageEvent) + Send + Sync>) -> ImageService;
      /// From now on only `generation` counts: queued jobs of older ones are dropped, their results not sent.
      pub fn start_page(&self, generation: u64, source: ImageSource);
      pub fn request(&self, generation: u64, requests: Vec<ImageRequest>);
      pub fn decode(&self, generation: u64, key: Arc<str>, width: u32, height: u32);
  }
  pub fn data_url(url: &str) -> Option<Vec<u8>>;   // image/png|jpeg|gif|webp, base64 or percent-encoded
  ```
- Ablauf: Abruf-Arbeiter (6) holen Bytes (`data:` direkt; `file:` nur mit `files`; `http(s)`: `corpus` falls
  gesetzt, sonst `client` mit `Kind::Image`), legen sie in den `PackedCache` (Mutex), `probe` → `Probed`.
  `decode` nimmt die Bytes aus dem `PackedCache`, sonst neu holen; Dekodier-Arbeiter `clamp(cores - 1, 1, 4)`
  → `Decoded`. Bytes über `MAX_FILE` → `Broken`. Ein Panic im Arbeiter wird gefangen (`Broken`), der Arbeiter lebt
  weiter. Threads enden, wenn der Dienst gedroppt wird.

- [ ] **Step 1: Failing tests:**
  - `fetch.rs`: `image_kind_sends_accept_and_limits` (TestServer prüft `accept`; Antwort 16 MiB + 1 Byte → `TooLarge`).
  - `image_service.rs` (Ereignisse über `mpsc`-Kanal, Wartezeit höchstens 5 s je Ereignis):
    `probes_then_decodes` (TestServer liefert PNG 30 × 20 → `Probed Ready 30 × 20`; `decode(.., 15, 10)` →
    `Decoded` 15 × 10); `non_2xx_is_broken`; `data_urls_need_no_source`; `file_urls_only_with_files`;
    `corpus_source_serves_local_files` (temporäres Verzeichnis mit `url.txt`, `resources.txt`, PNG);
    `old_generation_is_dropped` (Anfrage mit Generation 1, sofort `start_page(2, ..)` → kein Ereignis mit
    Generation 1 nach dem Wechsel; der TestServer zählt höchstens die schon laufenden Abrufe);
    `decode_refetches_when_packed_was_evicted`; `garbage_bytes_are_broken`.
- [ ] **Step 2:** `cargo test -p nexus-net -p nexus-engine --test image_service` → FAIL.
- [ ] **Step 3: Implement.** `load_url` setzt `images.client`, `load_file` `corpus` (Korpus-Seite) bzw.
  `client` und `files` (einfache Datei); `error_page`-Seiten bekommen `ImageSource::default()`.
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge.
- [ ] **Step 5: Commit** `feat(engine): image service with fetch and decode workers`.

---

### Task 12: `nexus-shot` wartet auf Bilder

**Files:**
- Modify: `apps/nexus-shot/src/main.rs`, `apps/nexus-shot/Cargo.toml` (CRLF; `nexus-image`)
- Test: `apps/nexus-shot/tests/cli.rs`

**Interfaces:**
- Consumes: `ImageService`, `Page::image_requests`/`image_probed`/`wanted_sizes`/`image_stats`, `DecodedCache`,
  `Frame::render_with`.
- Ablauf: nach `layout`/`paint` in Runden (höchstens 3): `image_requests(args.scroll)` (bei `scroll = 0` reicht der
  Lazy-Bereich bis 1600 px), auf alle `Probed` warten, `Relayout`/`Repaint` anwenden, `wanted_sizes(scale)` →
  `decode`, auf alle `Decoded` warten, in `DecodedCache` legen. Warten je Ereignis höchstens 30 s, danach zählt das
  Bild als kaputt. `first_paint_ms` misst weiter vor den Bildern (das erste `render` bleibt, wo es ist; das PNG
  wird nach den Bildern neu gerendert).
- Statistik ergänzt am Ende der Zeile: `images=<angefragt>/<bereit>/<kaputt> image_ms=<Abruf+Dekodieren>
  image_kb=<DecodedCache::bytes()/1024>`. Neue Option `--images`: gibt je angefragtem Bild `image <url>` aus.

- [ ] **Step 1: Failing tests** (`cli.rs`, TestServer liefert HTML mit `<img src=/a.png>` und PNG 40 × 30):
  `png_shows_the_image` (Pixel in der Bildfläche hat die Bildfarbe); `stats_count_images` (`images=1/1/0`);
  `broken_image_is_counted` (404 → `images=1/0/1`, `alt`-Text erscheint in `--layout`); `images_option_lists_urls`.
- [ ] **Step 2:** `cargo test -p nexus-shot` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge. `cargo build --release -p nexus-shot`;
  je Korpus-Seite fünf Läufe: Median von `first_paint_ms` nicht schlechter als im Vorlauf (+ 5 % Rauschen).
  (Korpus-Seiten haben noch keine lokalen Bilder; sie zählen als kaputt, das ist hier richtig.)
- [ ] **Step 5: Commit** `feat(shot): wait for first-screen images, image stats and --images`.

---

### Task 13: Fenster

**Files:**
- Modify: `apps/nexus/src/main.rs`, `apps/nexus/Cargo.toml` (`nexus-image`)

**Interfaces:**
- Consumes: alles aus Task 9–11.
- `UserEvent::Image(ImageEvent)`; `App` bekommt `images: ImageService` (notify = `proxy.send_event`),
  `bitmaps: DecodedCache::new(DECODED_BUDGET)`, `pending: Update` (gebündelt, `Relayout` schlägt `Repaint`).
- Ablauf: `loaded` → `start_page(generation, loaded.images)`, `request(page.image_requests(scroll))`. `Probed` der
  aktuellen Generation → `pending` hochstufen, `request_redraw`. `redraw` (vor dem Rendern, nach `sync_size`):
  `pending` anwenden (Scroll in CSS-px behalten, `set_extent`), dann `wanted_sizes(scale)` mit
  `bitmaps.size_of` vergleichen und fehlende/zu kleine `decode`n, `image_requests` für neue Fälle. `Decoded` →
  `bitmaps.insert`, `frame.invalidate()`, `request_redraw`. Scrollen und Größenänderung → `image_requests`. Gerendert
  wird mit `render_with(.., &self.bitmaps)`. Ereignisse fremder Generationen werden ignoriert.
- Damit testbar ist, was ohne Fenster geht, kommt die Logik in eine Funktion
  `fn apply_image_event(shown: &mut Shown, generation: u64, event: ImageEvent, bitmaps: &mut DecodedCache,
  pending: &mut Update) -> bool` (true = neu zeichnen) und `fn apply_pending(shown: &mut Shown, pending: &mut Update,
  device: Device, fonts: &mut Fonts)`.

- [ ] **Step 1: Failing tests** (Modul-Tests in `main.rs`, ohne Fenster):
  `image_event_of_old_page_is_ignored`; `probed_marks_relayout_and_decoded_fills_the_cache`;
  `relayout_keeps_the_scroll_position` (Seite 3000 px hoch, Scroll 1000, `<img>` oben wird 400 px hoch →
  `scroll.y() == 1000`); `pending_relayout_runs_once` (drei `Probed` → ein `layout_count`-Schritt).
- [ ] **Step 2:** `cargo test -p nexus` → FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test --workspace` → keine neuen Fehlschläge; `cargo build --release -p nexus` ohne Warnungen.
  Das Fenster selbst prüft der Nutzer in Task 14.
- [ ] **Step 5: Commit** `feat(app): images in the window: service, cache, bundled relayout`.

---

### Task 14: Korpus und Abnahme (Windows-PC)

Der Cloud-Teil (Step 1–3) läuft in der Cloud, der Rest auf dem Windows-PC.

**Files:**
- Modify: `corpus/fetch.ps1` (Bilder laden), `corpus/compare/shoot.ps1` (Chrome nutzt lokale Bilder),
  `corpus/<seite>/resources.txt` und Bilddateien, `corpus/BASELINE.md` (Abschnitt M6b)
- Test: `crates/nexus-engine/tests/page.rs` (Cloud)

- [ ] **Step 1 (Cloud): Failing test** `corpus_images_load_from_resources`: temporäres Korpus-Verzeichnis mit
  `url.txt` `https://h/`, `resources.txt` `https://h/i/a.png<TAB>img/a.png`, `index.html` `<img src=i/a.png>` →
  `open_file` + `ImageService` mit `loaded.images` → `Probed Ready`.
- [ ] **Step 2 (Cloud):** Test grün machen, falls nötig (`CorpusLoader` liefert Bilder bereits wie Stylesheets).
  Commit `test(engine): corpus pages serve their images`.
- [ ] **Step 3 (Cloud):** `nexus-shot --images corpus/<seite>/index.html` für alle sechs Seiten; Größen per
  HEAD-Anfrage (`Content-Length`) ermitteln, falls das Netz der Cloud die Hosts erlaubt, sonst auf dem Windows-PC.
  Liste der URLs je Seite **mit Gesamtgröße** dem Nutzer vorlegen. **Kein Download ohne seine Zustimmung**
  (Design §6.9).
- [ ] **Step 4 (Windows):** nach Zustimmung `fetch.ps1` um die Bildliste erweitern (Weg: `nexus-shot --images`),
  Bilder laden, `resources.txt` ergänzen; Gesamtgröße notieren. `shoot.ps1`: Chrome lädt die lokalen Dateien (Weg dem
  Builder überlassen, z. B. `--host-resolver-rules` auf einen lokalen Server oder Umschreiben der URLs in einer Kopie).
- [ ] **Step 5 (Windows):** `cargo test --workspace` (jetzt mit den Windows-Tests) grün;
  `powershell -File corpus/probe/paint.ps1` → „regions within tolerance: 29 of 29“;
  `powershell -File corpus/probe/compare.ps1` → „within 1px: 67 of 68“; `shoot.ps1` vor/nach mit Augenvergleich;
  `first_paint_ms` (Median aus 5) nicht schlechter als M6a. Alles in `corpus/BASELINE.md`, Abschnitt M6b.
  Commit `docs(corpus): M6b baseline with images`.
- [ ] **Step 6 (Windows, Nutzer):** Abnahme nach Design §7 im Release-Fenster: Rust-Artikel, Portal-Globus,
  News mit Lazy-Bildern beim Scrollen und RAM im Rahmen, Testseite mit kaputtem Bild und `alt`-Text.
