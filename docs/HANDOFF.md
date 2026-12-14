# Übergabe: Arbeitsregeln für Nexus (für jedes KI-Werkzeug)

Nexus ist ein eigener Browser in Rust (Repo `Lutziano888/Nexus-rs`, Branch `main`). Antworten an den Nutzer: **Deutsch, kurz**.
Der Nutzer hat ein knappes Wochenlimit: wenig Text, keine unnötigen großen Ausgaben, nach jedem Schritt committen.

## Stand
M1–M10 fertig (Layout, Floats, position, overflow, z-index, Tabellen, Flexbox, Grid, JavaScript über Boa 0.22).
Danach: `mask-image`, SVG (resvg), Inline-SVG, Shadow DOM (flach), `box-shadow`, `text-shadow`, Verläufe,
`width: min/max/fit-content`, Checkbox/Label/details-Klicks, nachgeladene Skripte, große JS-Kompatibilitätsschicht.
**Plan:** `docs/superpowers/specs/2026-12-11-nexus-plan-m11-m20.md`. **Lücken genau:** `docs/superpowers/specs/2026-12-11-nexus-audit.md`.
**M13.1 bis M13.3 sind fertig:** Tippen, Textcursor (`caret-color` wirksam), Select-Liste; Auswahl mit Maus/Shift,
Zwischenablage, Tab-Fokus, Absenden (`GET`/`POST`); `keydown`/`keypress`/`keyup`, `focus`/`blur`/`focusin`/`focusout`,
`selectionStart/End` (`setSelectionRange`, `select`), `required`. Proben `corpus/probe/forms-send.html` und
`forms-events.html`.
**M15.2b ist fertig** (2026-12-13): `@keyframes` (`from`/`to`/Prozent, mehrere Offsets je Block) und `animation` (Kurzform, Einzelwerte, mehrere Animationen, Dauer, Verzögerung, `iteration-count` mit `infinite`, `direction`, `fill-mode`, Zeitfunktion je Intervall) für dieselben Eigenschaften wie `transition`; `rotate()` bleibt als Winkel (`TransformOpC::Rotate`), damit volle Drehungen laufen. Eine Animation der geladenen Seite beginnt mit dem ersten Bild. Probe `animation.html`. Grenzen: `animation-play-state` wird gelesen, aber nicht beachtet; Keyframes mit `var()`; Animationen laufen auf einer Dauerseite mit jedem Bild einen Repaint (Last).
**M15.2a ist fertig** (2026-12-13): `transition` (Kurzform und Einzelwerte, `cubic-bezier`, `steps`, Verzögerung) für `opacity`, `color`, `background-color`, `width`, `height`, `transform` (Funktion für Funktion, Drehung über die Zerlegung der Matrix); `crates/nexus-engine/src/anim.rs`, `Page::tick_animations`, Fenster ruft es je Bild. Probe `transition.html` (wechselt per Skript). **Wichtig:** `:hover` und `:active` passen noch nie (`NEVER_PSEUDO_CLASSES` in `selectors.rs`), darum gibt es keine Hover-Menüs; ein Hover-Restyle ginge auf großen Seiten (~115 ms Stil) zu langsam, ohne inkrementelles Restyle. Offen in M15.2: `@keyframes`/`animation`, weitere Eigenschaften (Ränder, `margin`, `top`/`left`, `max-height`).
**M15.1 ist fertig** (2026-12-13): `transform` mit `scale`, `rotate`, `skew`, `matrix`, `transform-origin` (Probe `transform.html`): Gruppe wird ungedreht gemalt und über die Matrix aufgelegt (`Item::PushTransform`, bilinear), Treffertest rechnet zurück. Reine `translate`-Listen laufen weiter über das Layout. Grenzen: kein 3D (`rotateX/Y`, `perspective` ohne Wirkung), `fixed`-Kinder in gedrehten Boxen, `getBoundingClientRect` ohne Matrix, Inhalt links von x = 0 oder sehr große Gruppen (> 16384 px) fehlen. **Nächster Schritt:** M15.2 (`transition`, `animation`).
**M14 ist fertig** (2026-12-13): `@font-face` mit TTF/OTF/WOFF/WOFF2 und `unicode-range` (Probe `font-face.html`);
`tab-size`, `word-break`, `overflow-wrap` samt Alias `word-wrap`, `quotes`, `line-clamp`, `text-wrap`
(`balance`, `nowrap`), `text-decoration` in allen Teilen, `text-underline-offset`, `hyphens: manual/none`,
`columns`/`column-count`/`column-width`, `counter-reset`/`-increment`/`-set` mit `content: counter()`,
`font-variant-caps`/`-ligatures`/`-numeric` und `font-feature-settings` (Proben `tabs.html`, `wrap.html`,
`quotes.html`, `clamp.html`, `balance.html`, `deco.html`, `hyphens.html`, `columns.html`, `counters.html`,
`features.html`). **Nächster Schritt:** M15.
**M12 ist fertig:** Formularelemente malen (`input`, `textarea`, `button`, `select`, Checkbox, Radio, `progress`,
`meter`), Platzhalter, `disabled`, Fokusring per Klick; `appearance`/`accent-color`/`::placeholder`;
`::selection`/`caret-color`/`color-scheme` berechnet; `value`/`checked` folgen Skript und Klick; Proben
`corpus/probe/forms.html` und `forms-script.html`. **M11 ist fertig:** `outline`/`outline-offset`, `aspect-ratio`,
`cursor`, `pointer-events`, `user-select`, `box-shadow: inset`; Probe `corpus/probe/effects.html`.
Grenzen (M11–M14): `hyphens: auto` ohne Wörterbuch, Spalten ohne `column-rule`/`column-span`, Blockkinder in
Spalten bleiben ganz, `counter()` ohne `counters()`; `outline` nur an Block-Boxen, `aspect-ratio` nicht an Flex-/Grid-Items, `user-select` ohne Wirkung,
Textauswahl nur in Formularfeldern (keine auf der Seite); `color-scheme: dark` färbt Formularfelder dunkel, die Seite
bleibt hell; `border-image` fehlt; unbestimmter `progress` steht still; `tabindex>0` sortiert nicht vor; der
`submit`-Event der Seite fehlt; `required` zeigt keine Meldung, sondern setzt nur den Fokus; `selectionStart/End`
zählen Bytes, nicht UTF-16-Einheiten.
Beide Windows-Programme reservieren 64 MB für den Stapel des Haupt-Threads (`apps/nexus/build.rs`, `apps/nexus-shot/build.rs`):
Boa braucht im Debug-Build mehr als die 1 MB, die Windows dem ersten Thread gibt. Vorher stürzte jede Seite mit Skript ab
(`thread 'main' has overflowed its stack`), auch im Fenster.
Messwerte und Abnahmen stehen in `corpus/BASELINE.md`.

## Regeln
- **Git:** direkt auf `main`, `git add` nur mit expliziten Pfaden (nie `-A`), kein Stash/Reset/Branchwechsel, nach jedem Commit
  `git push origin HEAD:main` (Hinweis auf umgezogenes Repo ignorieren). Kein PR. Kleine Commits, ein Thema je Commit.
- **Test zuerst (TDD).** `cargo test --workspace --no-fail-fast`. Unter Linux schlägt `nexus` bin
  `tests::existing_relative_path_on_the_command_line_opens_the_file` schon vorher fehl (bekannt, ignorieren).
- **Stil:** kein `rustfmt`, etwa 120 Spalten. **Zeilenenden je Datei beibehalten**: CRLF u. a. in
  `nexus-layout/src/{block,build,dump,inline,lib,text,tree}.rs`, `nexus-css/src/cascade.rs`, `nexus-dom/src/{arena,lib}.rs`,
  `nexus-engine/src/lib.rs`-Teile, `apps/nexus/src/main.rs` (per Python lesen, `\r\n`→`\n`, ändern, zurückschreiben; `file <datei>` prüft).
- **Datenschutz:** keine Nutzerdaten (E-Mail, Name) an externe Dienste.
- **Windows-Abnahme macht der Nutzer** (Fenster, `corpus/probe/*.ps1`). Bilder für den Korpus nur nach Rückfrage.
- **Release-Builds** (Boa, resvg, LTO) dauern 3–4 Minuten: im Hintergrund starten, nicht blockieren.
- Auf der Cloud-Maschine sind echte Seiten **gesperrt**; getestet wird mit `corpus/<seite>/index.html`, Testseiten in einem
  Scratch-Ordner und `target/debug/nexus-shot <datei> --png out.png --layout --images` (Pixel mit Python/PIL lesen).

## Bauen und starten (Windows)
```
git pull
cargo build --release -p nexus
target\release\nexus.exe https://de.wikipedia.org/wiki/Rust_(Programmiersprache)
```
PowerShell-Hilfen: `$env:NEXUS_JS_CONSOLE = "1"` gibt Skript-Konsole und Fehler mit Quelltext aus; `$env:NEXUS_JS_EVAL = "<js>"`
und dann **F9** im Fenster führt den Ausdruck auf der Seite aus.

## Aufbau (Crates)
`nexus-dom` (Arena-DOM, Parser, Fragmente, Shadow-DOM-Flachung) · `nexus-css` (Parser, Cascade, `computed.rs`, `gradient.rs`) ·
`nexus-layout` (Boxen, Inline, Flex, Grid, Tabellen) · `nexus-paint` (Anzeigeliste `list.rs`, `build.rs`, Raster `raster.rs`) ·
`nexus-text` · `nexus-image` (Dekodierer inkl. SVG) · `nexus-net` · `nexus-engine` (Seite, Bilder, Skripte) ·
`nexus-js` (Boa-Brücke, `compat.js`, `net.js`, `prelude_dom.js`) · `apps/nexus` (Fenster) · `apps/nexus-shot` (Bild/Messung).

## Fallen
- **Boa** (JS) hat Lücken (RegExp `s`-Flag, `\p{…}`, Module) und Abstürze („binding must exist“); Abstürze werden abgefangen.
- Neue CSS-Eigenschaft: `properties.rs` (Longhand + Parser) → `computed.rs` (Feld + Anfangswert) → `cascade.rs` (zwei Stellen:
  `P::…` und `L::…`) → `nexus-paint` (Item in `list.rs`, `build.rs`, `raster.rs`) → Tests (`crates/*/tests`).
- Neue Anzeigelisten-Elemente (`Item::…`) brauchen Arme in `list.rs` (Normalisierung + Dump) und `build.rs::content_extent`.
- Bilder in `fixed`/`sticky`-Boxen liegen in `display.overlays` (nicht in `display.items`).

## M17 Hover/Active + Teil-Restyle
- `:hover`/`:active` greifen (Element unter der Maus + Vorfahren). `Page::set_hover/set_active` → `Update`:
  nur betroffene Elemente werden neu berechnet (`state_changed_nodes` + `recompute_styles`, Zaehler-Seiten: voller Restyle);
  nur Farb-/Opacity-/Transform-Unterschiede → `Repaint` (Boxen gepatcht, `copy_paint`), sonst `Relayout`. Transitions starten.
- Fenster: `track_hover` (Mausbewegung, Scroll, CursorLeft), `track_active` (Maustaste). Probe `corpus/probe/hover.html`.
- Offen: `::before/::after` mit `:hover` werden bei `Repaint` nicht in die Boxen uebernommen; RuleIndex wird pro Wechsel neu gebaut (messen).

## M16.1 Beobachter + matchMedia (`crates/nexus-js/src/observers.js`)
- `matchMedia` echt (min/max-width/height, orientation, prefers-*, hover, and/not/Komma; `change` bei `set_layout`/resize).
- `MutationObserver` ueber umhuellte DOM-Methoden (appendChild, insertBefore, removeChild, remove, setAttribute, removeAttribute;
  Mikrotask-Auslieferung). **Nicht erfasst:** `innerHTML`, `textContent`, `classList`, `style`, `characterData`.
- `ResizeObserver`/`IntersectionObserver` aus den Layout-Boxen; Pruefung bei `set_layout` (ruft `__layoutChanged`), scroll, resize.
- `getBoundingClientRect` liefert jetzt Viewport-Koordinaten (minus `scrollY`). Offen: Transform-Matrizen, `root`/`rootMargin` in %.

## M16.2 history + customElements (`observers.js`)
- `history`: eigene Eintragsliste der Seite (`pushState`/`replaceState` setzen `location`, `back/forward/go` laufen als Task und feuern `popstate`
  mit `state`). Die Adressleiste folgt `pushState` noch nicht, echte Navigation (andere Seite) bleibt Sache der Session.
- `customElements.define/get/whenDefined/upgrade`: autonome Elemente, `new Ctor()`, `connectedCallback`, `disconnectedCallback`,
  `attributeChangedCallback` (`observedAttributes`); Upgrade bei `define`, `createElement`, `appendChild`/`insertBefore`/`append`/`prepend`/
  `innerHTML`/`insertAdjacentHTML`. Offen: `extends`-Elemente (customized built-ins), Shadow-DOM-Verhalten, `adoptedCallback`, Upgrade bei `outerHTML`/`cloneNode`.

## M15.3 filter / backdrop-filter / mix-blend-mode / clip-path (`nexus-paint/src/effects.rs`)
- CSS: `filter` (blur, brightness, contrast, grayscale, hue-rotate, invert, opacity, saturate, sepia, drop-shadow), `backdrop-filter`
  (gleiche Funktionen), `mix-blend-mode` (alle 11 trennbaren Modi), `clip-path` (inset/circle/ellipse/polygon); `-webkit-`-Namen.
- Paint: Elemente damit sind Stapelkontexte und Gruppen (`Item::PushTransform` traegt `fx: Option<Arc<Effects>>`); die Gruppe wird
  in eine Ebene gemalt, gefiltert (Farbmatrix, 3-Box-Blur), mit `clip-path` maskiert (2x2-Samples) und mit dem Mischmodus auf die Seite
  gelegt. `backdrop-filter` bearbeitet vor dem Auflegen das schon Gemalte hinter der Border-Box (Rand wird mitgelesen).
- Offen: Trefferpruefung ignoriert `clip-path`; `backdrop-filter` ignoriert `border-radius`; keine Transitions fuer `filter`;
  `clip-path: url()`/`<geometry-box>`, `mask-*` Kanten; nicht-trennbare Modi (hue, saturation, color, luminosity) fehlen.
  Probe: `corpus/probe/effects.html`.
